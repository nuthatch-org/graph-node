-- Marks deployments that are in the middle of a `graphman restore`. Such a
-- deployment has a site but no assignment until the restore finishes, and
-- must not be treated as unused in the meantime.
-- This is populated in the primary
create table active_restores(
   id         int primary key
                  references deployment_schemas(id) on delete cascade,
   started_at timestamptz not null default now()
);
