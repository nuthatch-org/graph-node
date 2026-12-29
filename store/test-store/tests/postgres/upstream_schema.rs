//! A default start must leave the database schema as upstream graph-node
//! v0.45.0 (b87b4c0c3) leaves it, so that either can run on the database of
//! the other. Run against a fresh database and without `GRAPH_STORE_*`
//! opt-ins
use diesel::sql_types::Text;
use diesel_async::RunQueryDsl;

use graph::prelude::DeploymentHash;
use test_store::*;

/// The newest migration in upstream v0.45.0
const UPSTREAM_LAST_MIGRATION: &str = "20260527171745";

const GQL: &str = "
    type Thing @entity {
        id: Bytes!
        name: String!
        big_int: BigInt
        big_decimal: BigDecimal
        tags: [String!]!
    }
";

#[derive(diesel::QueryableByName)]
struct Name {
    #[diesel(sql_type = Text)]
    name: String,
}

#[test]
fn default_schema_matches_upstream_v0_45_0() {
    run_test_sequentially(|_store| async move {
        let id = DeploymentHash::new("upstreamSchema").unwrap();
        remove_subgraphs().await;
        create_test_subgraph(&id, GQL).await;

        let mut conn = PRIMARY_POOL.get().await.unwrap();

        let added: Vec<Name> = diesel::sql_query(format!(
            "select version::text as name from public.__diesel_schema_migrations \
              where version > '{UPSTREAM_LAST_MIGRATION}'"
        ))
        .load(&mut conn)
        .await
        .unwrap();
        let added: Vec<_> = added.into_iter().map(|n| n.name).collect();
        assert_eq!(
            Vec::<String>::new(),
            added,
            "migrations unknown to upstream"
        );

        // Upstream never sets a column compression method
        let compressed: Vec<Name> = diesel::sql_query(
            "select format('%I.%I.%I', n.nspname, c.relname, a.attname) as name \
               from pg_attribute a \
               join pg_class c on c.oid = a.attrelid \
               join pg_namespace n on n.oid = c.relnamespace \
              where a.attcompression <> '' \
                and a.attnum > 0 \
                and not a.attisdropped \
                and n.nspname not like 'pg\\_%' \
              order by 1",
        )
        .load(&mut conn)
        .await
        .unwrap();
        let compressed: Vec<_> = compressed.into_iter().map(|n| n.name).collect();
        assert_eq!(Vec::<String>::new(), compressed, "non-default compression");

        remove_subgraphs().await;
    })
}
