use std::{collections::BTreeSet, sync::Arc};

use diesel::{Connection, RunQueryDsl, debug_query, pg::Pg, sql_query, sql_types::Text};
use graph::{
    components::store::write::{EntityModification, RowGroup},
    data::store::{Id, IdList},
    data_source::CausalityRegion,
    entity,
    prelude::{BlockNumber, DeploymentHash, EntityFilter, r, serde_json as json},
    schema::InputSchema,
};

use crate::{
    block_range::BoundSide,
    layout_for_tests::{Namespace, make_dummy_site},
    relational::{Catalog, ColumnType, Layout},
    relational_queries::{ClampRangeQuery, FindRangeQuery, FromColumnValue, InsertQuery},
};

use crate::relational_queries::Filter;

#[test]
fn gql_value_from_bytes() {
    const EXP: &str = "0xdeadbeef";

    let exp = r::Value::String(EXP.to_string());
    for s in ["deadbeef", "\\xdeadbeef", "0xdeadbeef"] {
        let act =
            r::Value::from_column_value(&ColumnType::Bytes, json::Value::String(s.to_string()))
                .unwrap();

        assert_eq!(exp, act);
    }
}

fn test_layout(gql: &str) -> Layout {
    let subgraph = DeploymentHash::new("subgraph").unwrap();
    let schema = InputSchema::parse_latest(gql, subgraph.clone()).expect("Test schema invalid");
    let namespace = Namespace::new("sgd0815".to_owned()).unwrap();
    let site = Arc::new(make_dummy_site(subgraph, namespace, "anet".to_string()));
    let catalog =
        Catalog::for_tests(site.clone(), BTreeSet::new()).expect("Can not create catalog");
    Layout::new(site, &schema, catalog).expect("Failed to construct Layout")
}

#[track_caller]
fn filter_contains(filter: EntityFilter, sql: &str) {
    const SCHEMA: &str = "
    type Thing @entity {
        id: Bytes!,
        address: Bytes!,
        name: String
    }";
    let layout = test_layout(SCHEMA);
    let table = layout
        .table_for_entity(&layout.input_schema.entity_type("Thing").unwrap())
        .unwrap()
        .dsl_table();
    let filter = Filter::main(&layout, table, &filter, Default::default()).unwrap();
    let query = debug_query::<Pg, _>(&filter);
    assert!(
        query.to_string().contains(sql),
        "Expected query /{}/ to contain /{}/",
        query,
        sql
    );
}

#[test]
fn prefix() {
    // String prefixes
    let filter = EntityFilter::Equal("name".to_string(), "Bibi".into());
    filter_contains(
        filter,
        r#"left(c."name", 256) = left($1, 256) -- binds: ["Bibi"]"#,
    );

    let filter = EntityFilter::In("name".to_string(), vec!["Bibi".into(), "Julian".into()]);
    filter_contains(
        filter,
        r#"left(c."name", 256) in ($1, $2) -- binds: ["Bibi", "Julian"]"#,
    );

    // Bytes prefixes
    let filter = EntityFilter::Equal("address".to_string(), "0xbeef".into());
    filter_contains(
        filter,
        r#"substring(c."address", 1, 64) = substring($1, 1, 64)"#,
    );

    let filter = EntityFilter::In("address".to_string(), vec!["0xbeef".into()]);
    filter_contains(filter, r#"substring(c."address", 1, 64) in ($1)"#);
}

#[test]
fn find_range_query_id_type_casting() {
    let string_schema = "
    type StringEntity @entity {
        id: String!,
        name: String
    }";

    let bytes_schema = "
    type BytesEntity @entity {
        id: Bytes!,
        address: Bytes
    }";

    let int8_schema = "
    type Int8Entity @entity {
        id: Int8!,
        value: Int8
    }";

    let string_layout = test_layout(string_schema);
    let bytes_layout = test_layout(bytes_schema);
    let int8_layout = test_layout(int8_schema);

    let string_table = string_layout
        .table_for_entity(
            &string_layout
                .input_schema
                .entity_type("StringEntity")
                .unwrap(),
        )
        .unwrap();
    let bytes_table = bytes_layout
        .table_for_entity(
            &bytes_layout
                .input_schema
                .entity_type("BytesEntity")
                .unwrap(),
        )
        .unwrap();
    let int8_table = int8_layout
        .table_for_entity(&int8_layout.input_schema.entity_type("Int8Entity").unwrap())
        .unwrap();

    let causality_region = CausalityRegion::ONCHAIN;
    let bound_side = BoundSide::Lower;
    let block_range = 100..200;

    test_id_type_casting(
        string_table.as_ref(),
        "id::bytea",
        "String ID should be cast to bytea",
    );
    test_id_type_casting(bytes_table.as_ref(), "id", "Bytes ID should remain as id");
    test_id_type_casting(
        int8_table.as_ref(),
        "id::text::bytea",
        "Int8 ID should be cast to text then bytea",
    );

    let tables = vec![
        string_table.as_ref(),
        bytes_table.as_ref(),
        int8_table.as_ref(),
    ];
    let query = FindRangeQuery::new(&tables, causality_region, bound_side, block_range);
    let sql = debug_query::<Pg, _>(&query).to_string();

    assert!(
        sql.contains("id::bytea"),
        "String entity ID casting should be present in UNION query"
    );
    assert!(
        sql.contains("id as id"),
        "Bytes entity ID should be present in UNION query"
    );
    assert!(
        sql.contains("id::text::bytea"),
        "Int8 entity ID casting should be present in UNION query"
    );

    assert!(
        sql.contains("union all"),
        "Multiple tables should generate UNION ALL queries"
    );
    assert!(
        sql.contains("order by block_number, entity, id"),
        "Query should end with proper ordering"
    );
}

fn test_id_type_casting(table: &crate::relational::Table, expected_cast: &str, test_name: &str) {
    let causality_region = CausalityRegion::ONCHAIN;
    let bound_side = BoundSide::Lower;
    let block_range = 100..200;

    let tables = vec![table];
    let query = FindRangeQuery::new(&tables, causality_region, bound_side, block_range);
    let sql = debug_query::<Pg, _>(&query).to_string();

    assert!(
        sql.contains(expected_cast),
        "{}: Expected '{}' in SQL, got: {}",
        test_name,
        expected_cast,
        sql
    );
}

fn insert_sql_for_schema(gql: &str, entity_type_name: &str) -> String {
    use graph::components::store::write::EntityModification;

    let layout = test_layout(gql);
    let schema = &layout.input_schema;
    let et = schema.entity_type(entity_type_name).unwrap();
    let table = layout.table_for_entity(&et).unwrap();

    let mut entity = entity! { schema => id: "test1" };
    entity.set_vid(1).unwrap();
    let key = et.key(graph::data::store::Id::String("test1".into()));
    let emod = EntityModification::Insert {
        key,
        data: Arc::new(entity),
        block: 1,
        end: None,
    };

    let mut group = RowGroup::new(et);
    group.push(emod, 1).unwrap();

    let chunks: Vec<_> = group.write_chunks(100).collect();
    let chunk = &chunks[0];
    let query = InsertQuery::new(table.as_ref(), chunk).unwrap();
    debug_query::<Pg, _>(&query).to_string()
}

#[test]
fn skip_duplicates_insert_generates_on_conflict() {
    let schema = "
    type Thing @entity(immutable: true, skipDuplicates: true) {
        id: String!
    }";
    let sql = insert_sql_for_schema(schema, "Thing");
    assert!(
        sql.contains("ON CONFLICT"),
        "Expected ON CONFLICT in SQL for skip_duplicates immutable table, got: {}",
        sql
    );
    assert!(
        sql.contains("DO NOTHING"),
        "Expected DO NOTHING in SQL for skip_duplicates immutable table, got: {}",
        sql
    );
}

#[test]
fn default_immutable_insert_has_no_on_conflict_skip_duplicates() {
    let schema = "
    type Thing @entity(immutable: true) {
        id: String!
    }";
    let sql = insert_sql_for_schema(schema, "Thing");
    assert!(
        !sql.contains("ON CONFLICT"),
        "Default immutable table should NOT have ON CONFLICT, got: {}",
        sql
    );
}

/// The exclusive end block each id would receive from the old per-block
/// `ClampRangeQuery::new` path, using the same chunk size and the same
/// order `clamps_by_block` yields.
fn per_block_clamp_ends(group: &RowGroup, chunk_size: usize) -> Vec<(String, BlockNumber)> {
    let mut ends = Vec::new();
    for (block, rows) in group.clamps_by_block() {
        for chunk in rows.chunks(chunk_size) {
            for row in chunk {
                ends.push((row.id().to_string(), block));
            }
        }
    }
    ends
}

/// The exclusive end block each id receives from the batched path: consecutive
/// clamp runs share a chunk of `chunk_size`, and a chunk that spans more than
/// one block still assigns each id the block of its own run.
fn batched_clamp_ends(group: &RowGroup, chunk_size: usize) -> Vec<(String, BlockNumber)> {
    let clamps: Vec<_> = group
        .clamps_by_block()
        .flat_map(|(block, rows)| rows.iter().map(move |row| (block, row.id().to_string())))
        .collect();
    clamps
        .chunks(chunk_size)
        .flat_map(|chunk| chunk.iter().map(|(block, id)| (id.clone(), *block)))
        .collect()
}

fn remove_group(entity_type: &graph::schema::EntityType, rows: &[(i64, BlockNumber)]) -> RowGroup {
    let mut group = RowGroup::new(entity_type.clone());
    for (id, block) in rows {
        let key = entity_type.key(Id::Int8(*id));
        group
            .push(EntityModification::remove(key, *block), *block)
            .unwrap();
    }
    group
}

#[test]
fn batched_clamp_chunks_match_per_block_ranges() {
    const CHUNK: usize = 3;
    let layout = test_layout("type Thing @entity(immutable: false) { id: Int8! }");
    let entity_type = layout.input_schema.entity_type("Thing").unwrap();
    let table = layout.table_for_entity(&entity_type).unwrap();

    // Three blocks, with a run that splits across the chunk boundary and a
    // later run that shares a chunk with the previous block.
    let group = remove_group(
        &entity_type,
        &[
            (1, 10),
            (2, 10),
            (3, 10),
            (4, 10),
            (5, 20),
            (6, 20),
            (7, 30),
            (8, 30),
            (9, 30),
        ],
    );

    let old = per_block_clamp_ends(&group, CHUNK);
    let new = batched_clamp_ends(&group, CHUNK);
    assert_eq!(old, new);

    let clamps: Vec<_> = group
        .clamps_by_block()
        .flat_map(|(block, rows)| rows.iter().map(move |row| (block, row.id().to_owned())))
        .collect();

    let mut single_block_sql = None;
    let mut multi_block_sql = None;
    for chunk in clamps.chunks(CHUNK) {
        let ids = IdList::try_from_iter(
            entity_type.id_type().unwrap(),
            chunk.iter().map(|(_, id)| id.to_owned()),
        )
        .unwrap();
        let block = chunk[0].0;
        if chunk.iter().all(|(b, _)| *b == block) {
            let query = ClampRangeQuery::new(table.as_ref(), &ids, block).unwrap();
            single_block_sql = Some(debug_query::<Pg, _>(&query).to_string());
        } else {
            let blocks: Vec<_> = chunk.iter().map(|(block, _)| *block).collect();
            let query = ClampRangeQuery::for_blocks(table.as_ref(), &ids, &blocks).unwrap();
            multi_block_sql = Some(debug_query::<Pg, _>(&query).to_string());
        }
    }

    let single = single_block_sql.expect("a single-block chunk");
    assert!(
        single.contains("set block_range = int4range(lower(\"block_range\"), $1)"),
        "{single}"
    );
    assert!(
        !single.contains("as u(id, block)"),
        "a single-block chunk must keep ClampRangeQuery::new, got: {single}"
    );
    assert!(single.contains("block_range @> 2147483647"), "{single}");

    let multi = multi_block_sql.expect("a multi-block chunk");
    assert!(
        multi.contains(
            "set block_range = int4range(lower(\"block_range\"), u.block)\n  from unnest($1, $2) as u(id, block)\n where "
        ) && multi.contains(".id = u.id"),
        "{multi}"
    );
    assert!(multi.contains("block_range @> 2147483647"), "{multi}");

    // Same shape for the other id types, so a bytes or string primary key
    // still binds through IdList::push_bind_param.
    for (gql, needle) in [
        (
            "type Thing @entity(immutable: false) { id: String! }",
            "unnest($1, $2) as u(id, block)",
        ),
        (
            "type Thing @entity(immutable: false) { id: Bytes! }",
            "unnest($1, $2) as u(id, block)",
        ),
    ] {
        let layout = test_layout(gql);
        let entity_type = layout.input_schema.entity_type("Thing").unwrap();
        let table = layout.table_for_entity(&entity_type).unwrap();
        let id = entity_type.parse_id("aa").unwrap();
        let other = entity_type.parse_id("bb").unwrap();
        let ids =
            IdList::try_from_iter(entity_type.id_type().unwrap(), [id, other].into_iter()).unwrap();
        let query = ClampRangeQuery::for_blocks(table.as_ref(), &ids, &[4, 9]).unwrap();
        let sql = debug_query::<Pg, _>(&query).to_string();
        assert!(sql.contains(needle), "{sql}");
        assert!(sql.contains("block_range @> 2147483647"), "{sql}");
    }

    compare_clamp_ranges_in_postgres(table.as_ref(), &group, CHUNK);
}

/// Run the old per-block SQL and the batched SQL against two scratch tables
/// and compare every row's `block_range`. Uses `THEGRAPH_STORE_POSTGRES_DIESEL_URL`
/// when set, otherwise the throwaway default. A missing database skips this
/// half; the in-process range comparison above still runs.
fn compare_clamp_ranges_in_postgres(
    table: &crate::relational::Table,
    group: &RowGroup,
    chunk_size: usize,
) {
    let mut urls = Vec::new();
    if let Ok(url) = std::env::var("THEGRAPH_STORE_POSTGRES_DIESEL_URL") {
        urls.push(url);
    }
    urls.extend([
        "postgresql://graph:graph@127.0.0.1:5432/graph-test".to_string(),
        "postgresql://graph:graph@127.0.0.1:5432/postgres".to_string(),
        "postgresql://postgres@127.0.0.1:5432/postgres".to_string(),
    ]);
    if let Ok(url) = std::env::var("BATCHED_CLAMP_POSTGRES_URL") {
        urls.insert(0, url);
    }
    let Some(mut conn) = urls
        .iter()
        .find_map(|url| diesel::pg::PgConnection::establish(url).ok())
    else {
        eprintln!("batched clamp range comparison skipped: no local Postgres");
        return;
    };
    conn.begin_test_transaction()
        .expect("begin test transaction");

    let old_table = "batched_clamp_old";
    let new_table = "batched_clamp_new";
    for name in [old_table, new_table] {
        sql_query(format!(
            "create temp table {name} (id int8 primary key, block_range int4range)"
        ))
        .execute(&mut conn)
        .unwrap();
    }

    let clamps: Vec<_> = group
        .clamps_by_block()
        .flat_map(|(block, rows)| rows.iter().map(move |row| (block, row.id().to_owned())))
        .collect();
    for (_, id) in &clamps {
        let Id::Int8(id) = id else {
            panic!("test group uses int8 ids");
        };
        for name in [old_table, new_table] {
            sql_query(format!(
                "insert into {name} (id, block_range) values ($1, int4range(0, null))"
            ))
            .bind::<diesel::sql_types::Int8, _>(id)
            .execute(&mut conn)
            .unwrap();
        }
    }

    let old_layout_table = table_named(table, old_table);
    for (block, rows) in group.clamps_by_block() {
        for chunk in rows.chunks(chunk_size) {
            let ids = IdList::try_from_iter(
                group.entity_type.id_type().unwrap(),
                chunk.iter().map(|row| row.id().to_owned()),
            )
            .unwrap();
            ClampRangeQuery::new(&old_layout_table, &ids, block)
                .unwrap()
                .execute(&mut conn)
                .unwrap();
        }
    }

    let new_layout_table = table_named(table, new_table);
    for chunk in clamps.chunks(chunk_size) {
        let ids = IdList::try_from_iter(
            group.entity_type.id_type().unwrap(),
            chunk.iter().map(|(_, id)| id.to_owned()),
        )
        .unwrap();
        let block = chunk[0].0;
        let updated = if chunk.iter().all(|(b, _)| *b == block) {
            ClampRangeQuery::new(&new_layout_table, &ids, block)
                .unwrap()
                .execute(&mut conn)
                .unwrap()
        } else {
            let blocks: Vec<_> = chunk.iter().map(|(block, _)| *block).collect();
            ClampRangeQuery::for_blocks(&new_layout_table, &ids, &blocks)
                .unwrap()
                .execute(&mut conn)
                .unwrap()
        };
        assert_eq!(updated, chunk.len());
    }

    #[derive(diesel::QueryableByName, Debug, PartialEq)]
    struct RangeRow {
        #[diesel(sql_type = Text)]
        id: String,
        #[diesel(sql_type = Text)]
        block_range: String,
    }

    let load = |conn: &mut diesel::pg::PgConnection, name: &str| {
        sql_query(format!(
            "select id::text as id, block_range::text as block_range from {name} order by id"
        ))
        .load::<RangeRow>(conn)
        .unwrap()
    };
    let old_rows = load(&mut conn, old_table);
    let new_rows = load(&mut conn, new_table);
    assert_eq!(old_rows, new_rows);
    assert!(old_rows.iter().any(|row| row.block_range == "[0,10)"));
    assert!(old_rows.iter().any(|row| row.block_range == "[0,20)"));
    assert!(old_rows.iter().any(|row| row.block_range == "[0,30)"));
}

fn table_named(table: &crate::relational::Table, name: &str) -> crate::relational::Table {
    let mut named = table.clone();
    named.qualified_name = crate::relational::SqlName::verbatim(name.to_string());
    named
}
