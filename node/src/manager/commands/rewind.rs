use std::sync::Arc;
use std::thread;
use std::time::Duration;
use std::{collections::HashSet, convert::TryFrom};

use crate::manager::commands::assign::pause_or_resume;
use crate::manager::deployment::DeploymentSearch;
use graph::anyhow::{Result, bail};
use graph::components::store::{BlockStore as _, ChainStore as _, DeploymentLocator};
use graph::env::ENV_VARS;
use graph::prelude::{BlockNumber, BlockPtr, anyhow};
use graph_store_postgres::command_support::catalog::{self as store_catalog};
use graph_store_postgres::{BlockStore, NotificationSender};
use graph_store_postgres::{ConnectionPool, Store};

async fn block_ptr(
    store: BlockStore,
    locators: &HashSet<(String, DeploymentLocator)>,
    searches: &[DeploymentSearch],
    hash: &str,
    number: BlockNumber,
    force: bool,
) -> Result<BlockPtr, anyhow::Error> {
    let block_ptr_to = BlockPtr::try_from((hash, number as i64))
        .map_err(|e| anyhow!("error converting to block pointer: {}", e))?;

    let chains = locators
        .iter()
        .map(|(chain, _)| chain)
        .collect::<HashSet<_>>();

    if chains.len() > 1 {
        let names = searches
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        bail!("the deployments matching `{names}` are on different chains");
    }

    let chain = chains.iter().next().unwrap().to_string();

    let chain_store = match store.chain_store(&chain).await {
        None => bail!("can not find chain store for {}", chain),
        Some(store) => store,
    };
    if let Some((_, number, _, _)) = chain_store.block_number(&block_ptr_to.hash).await? {
        if number != block_ptr_to.number {
            bail!(
                "the given hash is for block number {} but the command specified block number {}",
                number,
                block_ptr_to.number
            );
        }
    } else if !force {
        bail!(
            "the chain {} does not have a block with hash {} \
               (run with --force to avoid this error)",
            chain,
            block_ptr_to.hash
        );
    }
    Ok(block_ptr_to)
}

/// What the safety checks need to know about one deployment
struct RewindCandidate {
    name: String,
    earliest_block_number: BlockNumber,
    grafted: bool,
}

/// Check that every deployment can be rewound (or, if `to` is `None`,
/// truncated to its start block). This has to run before anything is paused
/// or modified so that a refusal leaves all deployments untouched.
///
/// `to` is `None` for `--start-block`, which truncates all history rather
/// than reverting to a block, so the reorg threshold does not apply. A
/// truncate would however discard the data copied from a graft base, so it
/// is refused for grafted deployments.
fn check_rewind_safety(
    to: Option<BlockNumber>,
    candidates: &[RewindCandidate],
    threshold: BlockNumber,
) -> Result<()> {
    for c in candidates {
        match to {
            None if c.grafted => bail!(
                "Can not truncate deployment {} as it is grafted, and truncating would discard the grafted data",
                c.name
            ),
            Some(to) if to < c.earliest_block_number + threshold => bail!(
                "The block number {} is not safe to rewind to for deployment {}. The earliest block number of this deployment is {}. You can only safely rewind to block number {}",
                to,
                c.name,
                c.earliest_block_number,
                c.earliest_block_number + threshold
            ),
            _ => {}
        }
    }
    Ok(())
}

pub async fn run(
    primary: ConnectionPool,
    store: Arc<Store>,
    searches: Vec<DeploymentSearch>,
    block_hash: Option<String>,
    block_number: Option<BlockNumber>,
    sender: &NotificationSender,
    force: bool,
    sleep: Duration,
    start_block: bool,
) -> Result<(), anyhow::Error> {
    // Sanity check
    if !start_block && (block_hash.is_none() || block_number.is_none()) {
        bail!("--block-hash and --block-number must be specified when --start-block is not set");
    }
    let pconn = primary.get_permitted().await?;
    let mut conn = store_catalog::Connection::new(pconn);

    let subgraph_store = store.subgraph_store();
    let block_store = store.block_store();

    let mut locators = HashSet::new();

    for search in &searches {
        let results = search.lookup(&primary).await?;

        let deployment_locators: HashSet<(String, DeploymentLocator)> = results
            .iter()
            .map(|deployment| (deployment.chain.clone(), deployment.locator()))
            .collect();

        if deployment_locators.len() > 1 {
            bail!(
                "Multiple deployments found for the search : {}. Try using the id of the deployment (eg: sgd143) to uniquely identify the deployment.",
                search
            );
        }
        locators.extend(deployment_locators);
    }

    if locators.is_empty() {
        println!("No deployments found");
        return Ok(());
    }

    let block_ptr_to = if start_block {
        None
    } else {
        Some(
            block_ptr(
                block_store,
                &locators,
                &searches,
                block_hash.as_deref().unwrap_or_default(),
                block_number.unwrap_or_default(),
                force,
            )
            .await?,
        )
    };

    println!("Checking if its safe to rewind deployments");
    let mut candidates = Vec::new();
    for (_, locator) in &locators {
        let site = conn
            .locate_site(locator.clone())
            .await?
            .ok_or_else(|| anyhow!("failed to locate site for {locator}"))?;
        let deployment_store = subgraph_store.for_site(&site)?;
        let details = deployment_store.deployment_details_for_id(locator).await?;
        candidates.push(RewindCandidate {
            name: locator.to_string(),
            earliest_block_number: details.earliest_block_number,
            grafted: details.is_grafted(),
        });
    }
    check_rewind_safety(
        block_ptr_to.as_ref().map(|b| b.number),
        &candidates,
        ENV_VARS.reorg_threshold(),
    )?;

    println!("Pausing deployments");
    for (_, locator) in &locators {
        pause_or_resume(primary.clone(), sender, locator, true).await?;
    }

    // There's no good way to tell that a subgraph has in fact stopped
    // indexing. We sleep and hope for the best.
    println!(
        "\nWaiting {}s to make sure pausing was processed",
        sleep.as_secs()
    );
    thread::sleep(sleep);

    println!("\nRewinding deployments");
    for (chain, loc) in &locators {
        let block_store = store.block_store();
        let deployment_details = subgraph_store
            .load_deployment_by_id(loc.clone().into())
            .await?;
        let block_ptr_to = block_ptr_to.clone();

        let start_block = match deployment_details.start_block {
            Some(ptr) => Some(ptr),
            None => match block_store.chain_store(chain).await {
                Some(chain_store) => chain_store.genesis_block_ptr().await.ok(),
                None => None,
            },
        };

        match (block_ptr_to, start_block) {
            (Some(block_ptr), _) => {
                subgraph_store.rewind(loc.id.into(), block_ptr).await?;
                println!("  ... rewound {}", loc);
            }
            (None, Some(start_block_ptr)) => {
                subgraph_store
                    .truncate(loc.id.into(), start_block_ptr)
                    .await?;
                println!("  ... truncated {}", loc);
            }
            (None, None) => {
                println!("  ... Failed to find start block for {}", loc);
            }
        }
    }

    println!("Resuming deployments");
    for (_, locator) in &locators {
        pause_or_resume(primary.clone(), sender, locator, false).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{RewindCandidate, check_rewind_safety};

    fn cand(name: &str, earliest: i32, grafted: bool) -> RewindCandidate {
        RewindCandidate {
            name: name.to_string(),
            earliest_block_number: earliest,
            grafted,
        }
    }

    #[test]
    fn rewind_inside_reorg_threshold_is_unsafe() {
        let c = [cand("sgd1", 1_000, false)];
        assert!(check_rewind_safety(Some(1_100), &c, 250).is_err());
        assert!(check_rewind_safety(Some(1_250), &c, 250).is_ok());
    }

    #[test]
    fn truncate_to_start_block_ignores_reorg_threshold() {
        let c = [cand("sgd1", 5_000_000, false), cand("sgd2", 0, false)];
        assert!(check_rewind_safety(None, &c, 250).is_ok());
    }

    /// `rewind --start-block` over several deployments, one of them grafted,
    /// must be refused by the check that runs before anything is paused.
    #[test]
    fn truncate_refuses_when_any_deployment_is_grafted() {
        let c = [
            cand("sgd1", 0, false),
            cand("sgd2", 0, true),
            cand("sgd3", 0, false),
        ];
        let err = check_rewind_safety(None, &c, 250).unwrap_err();
        assert!(err.to_string().contains("sgd2"), "{err}");
        // A plain rewind of a grafted deployment is still fine
        assert!(check_rewind_safety(Some(1_000), &c, 250).is_ok());
    }
}
