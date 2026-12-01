//! Compress blocks that are already in the block cache. We copy them to a new
//! table while the chain is in use and have a trigger log which blocks change in
//! the meantime. At the end, we apply these changes and swap the tables.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use anyhow::anyhow;
use diesel::sql_query;
use diesel::sql_types::{Array, BigInt, Bool, Bytea, Jsonb, Nullable, Text};
use diesel_async::{AsyncConnection as _, RunQueryDsl as _, SimpleAsyncConnection as _};
use graph::prelude::{Error, StoreError, serde_json as json};

use crate::block_compression::{BlockCompression, decompress, is_placeholder};
use crate::vid_batcher::AdaptiveBatchSize;
use crate::{AsyncPgConnection, advisory_lock, catalog, copy};

/// Blocks can be large, and we hold a whole batch in memory
const MAX_BATCH_SIZE: i64 = 100;
const INITIAL_BATCH_SIZE: i64 = 10;
/// How long we want one batch to take
const BATCH_DURATION: Duration = Duration::from_secs(1);

/// While we wait for a lock on the blocks table, queries that need a conflicting
/// lock have to wait, too. Give up quickly, and try again after a while
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
const LOCK_RETRY_INTERVAL: Duration = Duration::from_secs(5);
const MAX_ATTEMPTS: usize = 60;

/// Do not swap tables if there are more changes than this left to apply since
/// nobody can use the blocks table while we do that
const MAX_CHANGES_FOR_SWAP: i64 = 50;

pub struct CompressBlocksRequest {
    pub compression: BlockCompression,
    /// How many bytes of compressed blocks to write per second at most
    pub max_bytes_per_second: u64,
    /// Whether to start using the compressed blocks once all have been copied
    pub swap: bool,
}

/// How far compressing blocks has gotten
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompressBlocksProgress {
    /// All blocks with a smaller number have been copied
    pub next_block: i64,
    /// The last block that needs to be copied
    pub last_block: i64,
    /// The number of blocks that have been copied since we started
    pub blocks: usize,
    /// How much was written for these blocks
    pub bytes: u64,
}

/// What is known about compressing the blocks of a chain
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompressBlocksStatus {
    NotStarted,
    Running(CompressBlocksProgress),
    /// The table that was replaced still exists
    Finished,
}

pub trait CompressBlocksReporter: Send {
    fn message(&mut self, msg: &str);
    fn copied(&mut self, progress: &CompressBlocksProgress);
    /// We applied this many changes that happened after we started
    fn applied(&mut self, changes: usize);
}

#[derive(QueryableByName)]
struct BlockRow {
    #[diesel(sql_type = Bytea)]
    hash: Vec<u8>,
    #[diesel(sql_type = BigInt)]
    number: i64,
    #[diesel(sql_type = Bytea)]
    parent_hash: Vec<u8>,
    #[diesel(sql_type = Jsonb)]
    data: json::Value,
    #[diesel(sql_type = Nullable<Bytea>)]
    data_zstd: Option<Vec<u8>>,
}

impl BlockRow {
    /// Compress the block unless it already is. If that fails, the block is left
    /// uncompressed
    fn compress(&mut self, compression: BlockCompression) -> Result<(), Error> {
        if is_placeholder(&self.data) {
            return Ok(());
        }
        self.data_zstd = None;
        let Some((data, data_zstd)) = compression.encode(&self.data)? else {
            return Ok(());
        };
        anyhow::ensure!(
            decompress::<json::Value>(&data_zstd)? == self.data,
            "uncompressing the block produces different data"
        );
        self.data = data;
        self.data_zstd = Some(data_zstd);
        Ok(())
    }

    fn bytes(&self) -> u64 {
        match &self.data_zstd {
            Some(data_zstd) => data_zstd.len() as u64,
            None => self.data.to_string().len() as u64,
        }
    }
}

#[derive(QueryableByName)]
struct StateRow {
    #[diesel(sql_type = BigInt)]
    next_block: i64,
    #[diesel(sql_type = BigInt)]
    last_block: i64,
}

#[derive(QueryableByName)]
struct Number {
    #[diesel(sql_type = Nullable<BigInt>)]
    number: Option<i64>,
}

async fn is_true(conn: &mut AsyncPgConnection, query: String) -> Result<bool, StoreError> {
    #[derive(QueryableByName)]
    struct Res {
        #[diesel(sql_type = Bool)]
        res: bool,
    }

    Ok(sql_query(query).get_result::<Res>(conn).await?.res)
}

async fn number(conn: &mut AsyncPgConnection, query: String) -> Result<Option<i64>, StoreError> {
    Ok(sql_query(query).get_result::<Number>(conn).await?.number)
}

fn is_lock_timeout(e: &StoreError) -> bool {
    e.to_string().contains("lock timeout")
}

/// How much to do at once, and how long to pause after that
struct Pace {
    batch_size: AdaptiveBatchSize,
    max_bytes_per_second: u64,
}

impl Pace {
    fn new(req: &CompressBlocksRequest) -> Self {
        let mut batch_size = AdaptiveBatchSize::with_size(INITIAL_BATCH_SIZE);
        batch_size.target = BATCH_DURATION;
        Pace {
            batch_size,
            max_bytes_per_second: req.max_bytes_per_second.max(1),
        }
    }

    fn batch_size(&self) -> i64 {
        self.batch_size.size
    }

    /// How long to pause after a batch that wrote `bytes` and took `elapsed`
    fn adapt(&mut self, elapsed: Duration, bytes: u64) -> Duration {
        self.batch_size.adapt(elapsed);
        self.batch_size.size = self.batch_size.size.clamp(1, MAX_BATCH_SIZE);
        Duration::from_secs_f64(bytes as f64 / self.max_bytes_per_second as f64)
            .saturating_sub(elapsed)
    }
}

/// What we wrote for a batch of blocks
struct Written {
    blocks: usize,
    bytes: u64,
    /// Why some blocks were not compressed
    problems: Vec<String>,
}

impl Written {
    fn report_problems(&self, reporter: &mut dyn CompressBlocksReporter) {
        for problem in &self.problems {
            reporter.message(problem);
        }
    }
}

/// Something that needs a lock that conflicts with using the blocks table
enum Step {
    Execute(String),
    Swap,
}

enum Outcome {
    Done,
    LockTimeout,
    TooManyChanges,
}

/// Compress the blocks in the table `{nsp}.blocks`
pub(crate) struct BlocksCompressor {
    nsp: String,
    /// The table with the blocks
    blocks: String,
    /// The table to which we copy blocks
    new: String,
    /// The hashes of blocks that changed after we started copying
    log: String,
    /// How far we got copying blocks
    state: String,
    /// The table that was replaced
    old: String,
}

impl BlocksCompressor {
    pub(crate) fn new(nsp: &str) -> Self {
        BlocksCompressor {
            nsp: nsp.to_string(),
            blocks: format!("{nsp}.blocks"),
            new: format!("{nsp}.blocks_new"),
            log: format!("{nsp}.blocks_new_log"),
            state: format!("{nsp}.blocks_new_state"),
            old: format!("{nsp}.blocks_old"),
        }
    }

    /// The number in the name of the namespace, which is unique in a database
    fn lock_id(&self) -> Result<i32, StoreError> {
        self.nsp
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .parse()
            .map_err(|_| anyhow!("unexpected name for a namespace: {}", self.nsp).into())
    }

    async fn exists(&self, conn: &mut AsyncPgConnection, table: &str) -> Result<bool, StoreError> {
        is_true(
            conn,
            format!("select to_regclass('{table}') is not null as res"),
        )
        .await
    }

    /// Make sure that nobody else compresses these blocks
    async fn lock(&self, conn: &mut AsyncPgConnection) -> Result<(), StoreError> {
        if advisory_lock::try_lock_compressing(conn, self.lock_id()?).await? {
            Ok(())
        } else {
            Err(anyhow!("another process is compressing {}", self.blocks).into())
        }
    }

    /// Release the lock from `lock` and return `res`
    async fn unlock<R>(
        &self,
        conn: &mut AsyncPgConnection,
        res: Result<R, StoreError>,
    ) -> Result<R, StoreError> {
        let unlocked = advisory_lock::unlock_compressing(conn, self.lock_id()?).await;
        match (res, unlocked) {
            (Ok(res), Ok(())) => Ok(res),
            (Ok(_), Err(e)) | (Err(e), Ok(())) => Err(e),
            (Err(e), Err(unlock)) => {
                Err(anyhow!("{e:#}; releasing the lock failed, too: {unlock:#}").into())
            }
        }
    }

    /// Run `step` in a transaction that gives up quickly if it can't get a lock
    async fn try_step(
        &self,
        conn: &mut AsyncPgConnection,
        step: &Step,
    ) -> Result<Outcome, StoreError> {
        let res = conn
            .transaction::<_, StoreError, _>(async |conn| {
                conn.batch_execute(&format!(
                    "set local lock_timeout = {}",
                    LOCK_TIMEOUT.as_millis()
                ))
                .await?;
                match step {
                    Step::Execute(sql) => {
                        conn.batch_execute(sql).await?;
                        Ok(Outcome::Done)
                    }
                    Step::Swap => self.try_swap(conn).await,
                }
            })
            .await;
        match res {
            Err(e) if is_lock_timeout(&e) => Ok(Outcome::LockTimeout),
            res => res,
        }
    }

    /// Return `true` if a step that has been tried `attempts` times is done. If
    /// it is not, wait for a while or fail if we tried too often
    async fn is_done(
        &self,
        reporter: &mut dyn CompressBlocksReporter,
        outcome: Outcome,
        attempts: usize,
    ) -> Result<bool, StoreError> {
        let problem = match outcome {
            Outcome::Done => return Ok(true),
            Outcome::LockTimeout => format!("could not lock {}", self.blocks),
            Outcome::TooManyChanges => format!("too many blocks in {} changed", self.blocks),
        };
        if attempts >= MAX_ATTEMPTS {
            return Err(anyhow!("{problem}; giving up after {attempts} attempts").into());
        }
        reporter.message(&format!(
            "{problem}; trying again in {}s",
            LOCK_RETRY_INTERVAL.as_secs()
        ));
        tokio::time::sleep(LOCK_RETRY_INTERVAL).await;
        Ok(false)
    }

    /// Run the statements in `sql`, and try that several times
    async fn execute(
        &self,
        conn: &mut AsyncPgConnection,
        reporter: &mut dyn CompressBlocksReporter,
        sql: String,
    ) -> Result<(), StoreError> {
        let step = Step::Execute(sql);
        let mut attempts = 0;
        loop {
            let outcome = self.try_step(conn, &step).await?;
            attempts += 1;
            if self.is_done(reporter, outcome, attempts).await? {
                return Ok(());
            }
        }
    }

    pub(crate) async fn status(
        &self,
        conn: &mut AsyncPgConnection,
    ) -> Result<CompressBlocksStatus, StoreError> {
        if self.exists(conn, &self.state).await? {
            let state = self.load_state(conn).await?;
            Ok(CompressBlocksStatus::Running(state))
        } else if self.exists(conn, &self.old).await? {
            Ok(CompressBlocksStatus::Finished)
        } else {
            Ok(CompressBlocksStatus::NotStarted)
        }
    }

    /// Compress all blocks. If an earlier run did not finish, continue it
    pub(crate) async fn run(
        &self,
        conn: &mut AsyncPgConnection,
        req: &CompressBlocksRequest,
        reporter: &mut dyn CompressBlocksReporter,
    ) -> Result<(), StoreError> {
        if req.compression == BlockCompression::None {
            return Err(anyhow!("can not compress blocks without compression").into());
        }
        self.lock(conn).await?;
        let res = self.run_locked(conn, req, reporter).await;
        self.unlock(conn, res).await
    }

    async fn run_locked(
        &self,
        conn: &mut AsyncPgConnection,
        req: &CompressBlocksRequest,
        reporter: &mut dyn CompressBlocksReporter,
    ) -> Result<(), StoreError> {
        match self.status(conn).await? {
            CompressBlocksStatus::NotStarted => {
                self.check(conn).await?;
                let ddl = self.setup(conn).await?;
                self.execute(conn, reporter, ddl).await?;
                self.check_new(conn).await?;
            }
            CompressBlocksStatus::Running(_) => {
                self.check_new(conn).await?;
                reporter.message("continuing an earlier run");
            }
            CompressBlocksStatus::Finished => {
                return Err(anyhow!(
                    "{} was already compressed; drop {} before compressing it again",
                    self.blocks,
                    self.old
                )
                .into());
            }
        }
        self.copy(conn, req, reporter).await?;
        if !req.swap {
            return Ok(());
        }

        reporter.message("creating index");
        conn.batch_execute(&format!(
            "create index if not exists blocks_new_number on {new} using btree(number);
             analyze {new}",
            new = self.new
        ))
        .await?;

        reporter.message("swapping tables");
        self.swap(conn, req, reporter).await
    }

    /// Remove everything that an unfinished run created
    pub(crate) async fn abort(
        &self,
        conn: &mut AsyncPgConnection,
        reporter: &mut dyn CompressBlocksReporter,
    ) -> Result<(), StoreError> {
        let sql = format!(
            "{} drop table if exists {}, {}, {}",
            self.drop_triggers(),
            self.new,
            self.log,
            self.state
        );
        self.lock(conn).await?;
        let res = self.execute(conn, reporter, sql).await;
        self.unlock(conn, res).await
    }

    /// Remove the table that was replaced. Return `false` if there is no such table
    pub(crate) async fn drop_old(
        &self,
        conn: &mut AsyncPgConnection,
        reporter: &mut dyn CompressBlocksReporter,
    ) -> Result<bool, StoreError> {
        if !self.exists(conn, &self.old).await? {
            return Ok(false);
        }
        let sql = format!("drop table {}", self.old);
        self.lock(conn).await?;
        let res = self.execute(conn, reporter, sql).await;
        self.unlock(conn, res).await?;
        Ok(true)
    }

    /// Check that replacing the table does not break anything
    async fn check(&self, conn: &mut AsyncPgConnection) -> Result<(), StoreError> {
        let query = format!(
            "with t as (select * from pg_class where oid = '{blocks}'::regclass)
             select 'it is not a regular table' as problem
               from t where relkind <> 'r' or relispartition or relhassubclass
             union all
             select 'it uses row level security' from t where relrowsecurity
             union all
             select 'it is unlogged' from t where relpersistence <> 'p'
             union all
             select 'it has a replica identity' from t where relreplident <> 'd'
             union all
             select 'it has the trigger ' || tgname
               from pg_trigger, t
              where tgrelid = t.oid and not tgisinternal
                and tgname not in ('log_block_change', 'reject_truncate')
             union all
             select 'it has the rule ' || rulename
               from pg_rewrite, t where ev_class = t.oid
             union all
             select 'it is used by ' || r.ev_class::regclass
               from pg_depend d, pg_rewrite r, t
              where d.refclassid = 'pg_class'::regclass and d.refobjid = t.oid
                and d.classid = 'pg_rewrite'::regclass
                and r.oid = d.objid and r.ev_class <> t.oid
             union all
             select distinct 'it has the foreign key ' || conname
               from pg_depend d, pg_constraint c, t
              where d.refclassid = 'pg_class'::regclass and d.refobjid = t.oid
                and d.classid = 'pg_constraint'::regclass
                and c.oid = d.objid and c.contype = 'f'
             union all
             select 'it has the additional index ' || c.relname
               from pg_index i, pg_class c, t
              where i.indrelid = t.oid and c.oid = i.indexrelid
                and c.relname not in ('blocks_pkey', 'blocks_number')
             union all
             select 'it does not have the index ' || name
               from unnest(array['blocks_pkey', 'blocks_number']) as name
              where to_regclass('{nsp}.' || name) is null
             union all
             select 'it has privileges for the column ' || attname
               from pg_attribute, t where attrelid = t.oid and attacl is not null
             union all
             select 'it is the target of a subscription'
               from pg_subscription_rel, t where srrelid = t.oid
             union all
             select 'it is part of the publication ' || pubname
               from pg_publication_tables
              where schemaname = '{nsp}' and tablename = 'blocks'",
            blocks = self.blocks,
            nsp = self.nsp
        );
        self.fail_on_problems(conn, query).await
    }

    /// Check that the new table can still replace the one with the blocks
    async fn check_new(&self, conn: &mut AsyncPgConnection) -> Result<(), StoreError> {
        self.check(conn).await?;
        let query = format!(
            "with t as (select * from pg_class
                         where oid in ('{blocks}'::regclass, '{new}'::regclass)),
                  props as (
                    select oid, 'its owner' as name, relowner::text as value from t
                    union
                    select t.oid, 'the column ' || attname,
                           format_type(atttypid, atttypmod) || ' ' || attnotnull
                      from t, pg_attribute
                     where attrelid = t.oid and attnum > 0 and not attisdropped
                    union
                    select t.oid, 'the privileges of ' || a.grantee::regrole,
                           a.privilege_type || ' ' || bool_or(a.is_grantable)
                      from t, aclexplode(t.relacl) a
                     where a.grantee <> t.relowner
                     group by t.oid, a.grantee, a.privilege_type)
             select distinct name || ' changed' as problem
               from props group by name, value having count(*) <> 2",
            blocks = self.blocks,
            new = self.new
        );
        self.fail_on_problems(conn, query).await
    }

    async fn fail_on_problems(
        &self,
        conn: &mut AsyncPgConnection,
        query: String,
    ) -> Result<(), StoreError> {
        #[derive(QueryableByName)]
        struct Problem {
            #[diesel(sql_type = Text)]
            problem: String,
        }

        let problems: Vec<_> = sql_query(query)
            .load::<Problem>(conn)
            .await?
            .into_iter()
            .map(|p| p.problem)
            .collect();
        if problems.is_empty() {
            Ok(())
        } else {
            Err(anyhow!("can not compress {}: {}", self.blocks, problems.join(", ")).into())
        }
    }

    /// Return the SQL that creates the tables we need and starts logging changes
    async fn setup(&self, conn: &mut AsyncPgConnection) -> Result<String, StoreError> {
        let Self {
            nsp,
            blocks,
            new,
            log,
            state,
            ..
        } = self;

        let add_column = if catalog::table_has_column(conn, nsp, "blocks", "data_zstd").await? {
            String::new()
        } else {
            format!(
                "alter table {blocks}
                   add column if not exists data_zstd bytea,
                   alter column data_zstd set storage external;"
            )
        };

        // The `like` clause leaves out the owner, privileges, storage
        // parameters, and statistics targets
        let ddl = format!(
            "
            {add_column}
            select set_config('default_tablespace',
                              coalesce((select t.spcname
                                          from pg_class c, pg_tablespace t
                                         where c.oid = '{blocks}'::regclass
                                           and t.oid = c.reltablespace), ''), true);
            create table {new} (like {blocks} including all excluding indexes);
            alter table {new} add constraint blocks_new_pkey primary key (hash);
            create table {log} (
              id   bigint generated always as identity primary key,
              hash bytea not null
            );
            create table {state} (
              next_block int8 not null,
              last_block int8 not null
            );
            do $$
            declare
              src constant regclass := '{blocks}';
              opts text;
              rec record;
            begin
              select string_agg(prefix || split_part(opt, '=', 1) || ' = '
                                || quote_literal(substr(opt, strpos(opt, '=') + 1)), ', ')
                into opts
                from (select '' as prefix, unnest(reloptions) as opt
                        from pg_class where oid = src
                      union all
                      select 'toast.', unnest(t.reloptions)
                        from pg_class c, pg_class t
                       where c.oid = src and t.oid = c.reltoastrelid) o;
              if opts is not null then
                execute 'alter table {new} set (' || opts || ')';
              end if;
              for rec in select attname, attstattarget
                           from pg_attribute
                          where attrelid = src and attnum > 0 and not attisdropped
                            and attstattarget >= 0 loop
                execute format('alter table {new} alter column %I set statistics %s',
                               rec.attname, rec.attstattarget);
              end loop;
              for rec in select pg_get_userbyid(relowner) as owner
                           from pg_class
                          where oid = src and pg_get_userbyid(relowner) <> current_user loop
                execute format('alter table {new} owner to %I', rec.owner);
              end loop;
              for rec in select distinct case when a.grantee = 0 then 'public'
                                              else quote_ident(pg_get_userbyid(a.grantee)) end
                                           as grantee
                           from pg_class c, aclexplode(c.relacl) a
                          where c.oid = '{new}'::regclass and a.grantee <> c.relowner loop
                execute format('revoke all on {new} from %s', rec.grantee);
              end loop;
              for rec in select a.privilege_type, a.is_grantable,
                                case when a.grantee = 0 then 'public'
                                     else quote_ident(pg_get_userbyid(a.grantee)) end as grantee
                           from pg_class c, aclexplode(c.relacl) a
                          where c.oid = src and a.grantee <> c.relowner loop
                execute format('grant %s on {new} to %s %s', rec.privilege_type, rec.grantee,
                               case when rec.is_grantable then 'with grant option' else '' end);
              end loop;
            end $$;

            create function {nsp}.log_block_change() returns trigger
              language plpgsql security definer set search_path = pg_catalog as $$
            begin
              if tg_op in ('INSERT', 'UPDATE') then
                insert into {log}(hash) values (new.hash);
              end if;
              if tg_op = 'DELETE' or (tg_op = 'UPDATE' and old.hash <> new.hash) then
                insert into {log}(hash) values (old.hash);
              end if;
              return null;
            end $$;
            create function {nsp}.reject_truncate() returns trigger
              language plpgsql as $$
            begin
              raise exception 'can not truncate {blocks} while its blocks are being compressed';
            end $$;
            create trigger log_block_change
             after insert or update or delete on {blocks}
               for each row execute function {nsp}.log_block_change();
            create trigger reject_truncate
            before truncate on {blocks}
               for each statement execute function {nsp}.reject_truncate();
            alter table {blocks}
              enable always trigger log_block_change,
              enable always trigger reject_truncate;

            insert into {state}(next_block, last_block)
            select coalesce(min(number), 0), coalesce(max(number), -1) from {blocks};
            "
        );
        Ok(ddl)
    }

    fn drop_triggers(&self) -> String {
        format!(
            "drop trigger if exists log_block_change on {blocks};
             drop trigger if exists reject_truncate on {blocks};
             drop function if exists {nsp}.log_block_change();
             drop function if exists {nsp}.reject_truncate();",
            blocks = self.blocks,
            nsp = self.nsp
        )
    }

    async fn load_state(
        &self,
        conn: &mut AsyncPgConnection,
    ) -> Result<CompressBlocksProgress, StoreError> {
        let StateRow {
            next_block,
            last_block,
        } = sql_query(format!("select next_block, last_block from {}", self.state))
            .get_result(conn)
            .await?;
        Ok(CompressBlocksProgress {
            next_block,
            last_block,
            ..Default::default()
        })
    }

    async fn set_next_block(
        &self,
        conn: &mut AsyncPgConnection,
        next_block: i64,
    ) -> Result<(), StoreError> {
        sql_query(format!("update {} set next_block = $1", self.state))
            .bind::<BigInt, _>(next_block)
            .execute(conn)
            .await?;
        Ok(())
    }

    /// Copy all blocks that existed when we started
    async fn copy(
        &self,
        conn: &mut AsyncPgConnection,
        req: &CompressBlocksRequest,
        reporter: &mut dyn CompressBlocksReporter,
    ) -> Result<(), StoreError> {
        let mut progress = self.load_state(conn).await?;
        let mut pace = Pace::new(req);

        while progress.next_block <= progress.last_block {
            self.wait_for_replicas(conn, reporter).await?;

            // Skip over gaps in the block numbers
            let first = number(
                conn,
                format!(
                    "select min(number) as number from {} where number >= {}",
                    self.blocks, progress.next_block
                ),
            )
            .await?;
            let Some(first) = first.filter(|first| *first <= progress.last_block) else {
                break;
            };
            let last = (first + pace.batch_size() - 1).min(progress.last_block);

            let start = Instant::now();
            let written = conn
                .transaction::<_, StoreError, _>(async |conn| {
                    let rows = sql_query(format!(
                        "select hash, number, parent_hash, data, data_zstd \
                           from {} where number between $1 and $2",
                        self.blocks
                    ))
                    .bind::<BigInt, _>(first)
                    .bind::<BigInt, _>(last)
                    .load::<BlockRow>(conn)
                    .await?;
                    let res = self.insert_compressed(conn, req.compression, rows).await?;
                    self.set_next_block(conn, last + 1).await?;
                    Ok(res)
                })
                .await?;
            let elapsed = start.elapsed();

            written.report_problems(reporter);
            progress.next_block = last + 1;
            progress.blocks += written.blocks;
            progress.bytes += written.bytes;
            reporter.copied(&progress);

            tokio::time::sleep(pace.adapt(elapsed, written.bytes)).await;
        }

        // The last blocks might have been deleted while we were copying
        if progress.next_block <= progress.last_block {
            progress.next_block = progress.last_block + 1;
            self.set_next_block(conn, progress.next_block).await?;
            reporter.copied(&progress);
        }
        Ok(())
    }

    async fn wait_for_replicas(
        &self,
        conn: &mut AsyncPgConnection,
        reporter: &mut dyn CompressBlocksReporter,
    ) -> Result<(), StoreError> {
        let mut lag = catalog::replication_lag(conn).await?;
        if lag > copy::MAX_REPLICATION_LAG {
            while lag > copy::ACCEPTABLE_REPLICATION_LAG {
                reporter.message(&format!(
                    "replicas are lagging by {}s; pausing to let them catch up",
                    lag.as_secs()
                ));
                tokio::time::sleep(copy::REPLICATION_SLEEP).await;
                lag = catalog::replication_lag(conn).await?;
            }
        }
        Ok(())
    }

    /// Compress `rows` and insert them into the new table
    async fn insert_compressed(
        &self,
        conn: &mut AsyncPgConnection,
        compression: BlockCompression,
        mut rows: Vec<BlockRow>,
    ) -> Result<Written, StoreError> {
        let (rows, problems) = graph::spawn_blocking_allow_panic(move || {
            let mut problems = Vec::new();
            for row in &mut rows {
                if let Err(e) = row.compress(compression) {
                    problems.push(format!("left block {} uncompressed: {e:#}", row.number));
                }
            }
            (rows, problems)
        })
        .await
        .map_err(|e| anyhow!("compressing blocks panicked: {e}"))?;

        let count = rows.len();
        let bytes = rows.iter().map(BlockRow::bytes).sum();
        let mut hashes = Vec::with_capacity(count);
        let mut numbers = Vec::with_capacity(count);
        let mut parent_hashes = Vec::with_capacity(count);
        let mut datas = Vec::with_capacity(count);
        let mut data_zstds = Vec::with_capacity(count);
        for row in rows {
            hashes.push(row.hash);
            numbers.push(row.number);
            parent_hashes.push(row.parent_hash);
            datas.push(row.data);
            data_zstds.push(row.data_zstd);
        }

        sql_query(format!(
            "insert into {}(hash, number, parent_hash, data, data_zstd) \
             select * from unnest($1, $2, $3, $4, $5) \
                 on conflict (hash) do nothing",
            self.new
        ))
        .bind::<Array<Bytea>, _>(hashes)
        .bind::<Array<BigInt>, _>(numbers)
        .bind::<Array<Bytea>, _>(parent_hashes)
        .bind::<Array<Jsonb>, _>(datas)
        .bind::<Array<Nullable<Bytea>>, _>(data_zstds)
        .execute(conn)
        .await?;
        Ok(Written {
            blocks: count,
            bytes,
            problems,
        })
    }

    /// Apply the first `limit` logged changes to the new table and return how many
    /// there were. Must not run before all blocks have been copied
    async fn apply_changes(
        &self,
        conn: &mut AsyncPgConnection,
        compression: BlockCompression,
        limit: i64,
    ) -> Result<(usize, Written), StoreError> {
        #[derive(QueryableByName)]
        struct Change {
            #[diesel(sql_type = BigInt)]
            id: i64,
            #[diesel(sql_type = Bytea)]
            hash: Vec<u8>,
        }

        conn.transaction::<_, StoreError, _>(async |conn| {
            let changes = sql_query(format!(
                "select id, hash from {} order by id limit {limit}",
                self.log
            ))
            .load::<Change>(conn)
            .await?;
            let count = changes.len();

            // Reading the blocks after the log makes sure that we see all the
            // changes we are about to remove from the log
            let ids: Vec<_> = changes.iter().map(|change| change.id).collect();
            let hashes: HashSet<_> = changes.into_iter().map(|change| change.hash).collect();
            let hashes: Vec<_> = hashes.into_iter().collect();
            let rows = sql_query(format!(
                "select hash, number, parent_hash, data, data_zstd \
                   from {} where hash = any($1)",
                self.blocks
            ))
            .bind::<Array<Bytea>, _>(&hashes)
            .load::<BlockRow>(conn)
            .await?;

            sql_query(format!("delete from {} where hash = any($1)", self.new))
                .bind::<Array<Bytea>, _>(&hashes)
                .execute(conn)
                .await?;
            let written = self.insert_compressed(conn, compression, rows).await?;
            sql_query(format!("delete from {} where id = any($1)", self.log))
                .bind::<Array<BigInt>, _>(ids)
                .execute(conn)
                .await?;
            Ok((count, written))
        })
        .await
    }

    /// How many changes still need to be applied, up to `limit`
    async fn count_changes(
        &self,
        conn: &mut AsyncPgConnection,
        limit: i64,
    ) -> Result<i64, StoreError> {
        let query = format!(
            "select count(*) as number from (select 1 from {} limit {limit}) changes",
            self.log
        );
        Ok(number(conn, query).await?.unwrap_or(0))
    }

    /// Apply the changes that have been logged so far
    async fn catch_up(
        &self,
        conn: &mut AsyncPgConnection,
        req: &CompressBlocksRequest,
        reporter: &mut dyn CompressBlocksReporter,
    ) -> Result<(), StoreError> {
        let mut pace = Pace::new(req);
        let mut applied = 0;
        loop {
            self.wait_for_replicas(conn, reporter).await?;

            let start = Instant::now();
            let limit = pace.batch_size();
            let (count, written) = self.apply_changes(conn, req.compression, limit).await?;
            let elapsed = start.elapsed();

            written.report_problems(reporter);
            if count > 0 {
                applied += count;
                reporter.applied(applied);
            }
            if (count as i64) < limit {
                return Ok(());
            }
            tokio::time::sleep(pace.adapt(elapsed, written.bytes)).await;
        }
    }

    /// Apply the remaining changes and replace the blocks table with the new one
    async fn swap(
        &self,
        conn: &mut AsyncPgConnection,
        req: &CompressBlocksRequest,
        reporter: &mut dyn CompressBlocksReporter,
    ) -> Result<(), StoreError> {
        let mut attempts = 0;
        loop {
            // Finding problems now avoids locking the table for nothing
            self.check_new(conn).await?;
            self.catch_up(conn, req, reporter).await?;
            let outcome = self.try_step(conn, &Step::Swap).await?;
            attempts += 1;
            if self.is_done(reporter, outcome, attempts).await? {
                return Ok(());
            }
        }
    }

    /// Replace the blocks table unless too much has changed. Must be run in a
    /// transaction
    async fn try_swap(&self, conn: &mut AsyncPgConnection) -> Result<Outcome, StoreError> {
        conn.batch_execute(&format!(
            "lock table {} in access exclusive mode",
            self.blocks
        ))
        .await?;
        let changes = self.count_changes(conn, MAX_CHANGES_FOR_SWAP + 1).await?;
        if changes > MAX_CHANGES_FOR_SWAP {
            return Ok(Outcome::TooManyChanges);
        }
        self.check_new(conn).await?;

        // Compressing blocks would take too long here. Postgres thinks that arrays
        // are small and will use an index, no matter what it knows about the log
        conn.batch_execute(&format!(
            "delete from {new} where hash = any(array(select hash from {log}));
             insert into {new}(hash, number, parent_hash, data, data_zstd)
             select hash, number, parent_hash, data, data_zstd
               from {blocks} where hash = any(array(select hash from {log}));
             {drop_triggers}
             drop table {log}, {state};
             alter table {blocks} rename to blocks_old;
             alter index {nsp}.blocks_pkey rename to blocks_old_pkey;
             alter index {nsp}.blocks_number rename to blocks_old_number;
             alter table {new} rename to blocks;
             alter index {nsp}.blocks_new_pkey rename to blocks_pkey;
             alter index {nsp}.blocks_new_number rename to blocks_number;",
            drop_triggers = self.drop_triggers(),
            log = self.log,
            state = self.state,
            blocks = self.blocks,
            new = self.new,
            nsp = self.nsp
        ))
        .await?;
        Ok(Outcome::Done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use json::json;

    fn row(data: json::Value, data_zstd: Option<Vec<u8>>) -> BlockRow {
        BlockRow {
            hash: vec![1],
            number: 1,
            parent_hash: vec![0],
            data,
            data_zstd,
        }
    }

    #[test]
    fn compress_row() {
        let compression = BlockCompression::Zstd(1);
        let block = json!({ "block": { "timestamp": "0x1" }, "transaction_receipts": [] });

        // Outdated compressed data is replaced
        let mut act = row(block.clone(), Some(vec![1, 2, 3]));
        act.compress(compression).unwrap();
        assert!(is_placeholder(&act.data));
        let data_zstd = act.data_zstd.as_ref().unwrap();
        assert_eq!(block, decompress::<json::Value>(data_zstd).unwrap());

        // Compressing it again does not change anything
        let (data, data_zstd) = (act.data.clone(), act.data_zstd.clone());
        act.compress(BlockCompression::Zstd(9)).unwrap();
        assert_eq!((data, data_zstd), (act.data, act.data_zstd));

        // Without a timestamp, the block is left alone
        let block = json!({ "block": { "number": "0x1" } });
        let mut act = row(block.clone(), Some(vec![1, 2, 3]));
        act.compress(compression).unwrap();
        assert_eq!((block, None), (act.data, act.data_zstd));
    }

    #[test]
    fn lock_id_is_number_of_chain() {
        assert_eq!(17, BlocksCompressor::new("chain17").lock_id().unwrap());
        BlocksCompressor::new("public").lock_id().unwrap_err();
    }
}
