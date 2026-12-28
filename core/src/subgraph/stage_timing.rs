use std::sync::LazyLock;
use std::time::{Duration, Instant};

use graph::prelude::{Logger, info};

static INTERVAL: LazyLock<u64> =
    LazyLock::new(|| parse_interval(std::env::var("GRAPH_STAGE_TIMING_BLOCKS").ok().as_deref()));

fn parse_interval(value: Option<&str>) -> u64 {
    value.and_then(|s| s.parse().ok()).unwrap_or(100)
}

fn percent(part: Duration, wall: Duration) -> f64 {
    if wall.is_zero() {
        return 0.0;
    }
    100.0 * part.as_secs_f64() / wall.as_secs_f64()
}

#[derive(Default)]
pub(super) struct StageTiming {
    start: Option<Instant>,
    first: i32,
    blocks: u64,
    triggers: u64,
    pub fetch_decode: Duration,
    wasm: Duration,
    store_read: Duration,
    eth_call: Duration,
    pub cache: Duration,
    pub poi: Duration,
    pub write: Duration,
}

impl StageTiming {
    pub fn enabled() -> Option<Self> {
        (*INTERVAL != 0).then(Self::default)
    }

    pub fn begin(&mut self, now: Instant) {
        self.start.get_or_insert(now);
    }

    pub fn record_handlers(&mut self, elapsed: Duration, reads: Duration, calls: Duration) {
        self.store_read += reads;
        self.eth_call += calls;
        self.wasm += elapsed.saturating_sub(reads + calls);
    }

    pub fn finish(
        &mut self,
        logger: &Logger,
        deployment: &impl std::fmt::Display,
        block: i32,
        triggers: usize,
    ) {
        if self.blocks == 0 {
            self.first = block;
        }
        self.blocks += 1;
        self.triggers += triggers as u64;
        if self.blocks < *INTERVAL {
            return;
        }

        let wall = self.start.map_or(Duration::ZERO, |start| start.elapsed());
        let rate = |n: u64| n as f64 / wall.as_secs_f64().max(1e-9);
        let stage = |d: Duration| {
            format!(
                "{:.2}ms ({:.2}%)",
                d.as_secs_f64() * 1000.0,
                percent(d, wall)
            )
        };
        info!(logger, "Stage timing";
            "deployment_id" => deployment.to_string(),
            "blocks" => format!("{}..{}", self.first, block),
            "wall_ms" => wall.as_millis() as u64,
            "blocks_per_sec" => format!("{:.2}", rate(self.blocks)),
            "triggers_per_sec" => format!("{:.2}", rate(self.triggers)),
            "triggers" => stage(self.fetch_decode),
            "wasm" => stage(self.wasm),
            "store_read" => stage(self.store_read),
            "eth_call" => stage(self.eth_call),
            "entity_cache" => stage(self.cache),
            "store_write" => stage(self.write),
            "poi" => stage(self.poi),
        );
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval() {
        assert_eq!(parse_interval(None), 100);
        assert_eq!(parse_interval(Some("0")), 0);
        assert_eq!(parse_interval(Some("17")), 17);
        assert_eq!(parse_interval(Some("invalid")), 100);
    }

    #[test]
    fn exclusive_handler_time() {
        let mut timing = StageTiming::default();
        let ms = Duration::from_millis;
        timing.record_handlers(ms(10), ms(3), ms(2));
        assert_eq!(
            (timing.wasm, timing.store_read, timing.eth_call),
            (ms(5), ms(3), ms(2))
        );
    }

    #[test]
    fn wall_share() {
        assert_eq!(percent(Duration::ZERO, Duration::ZERO), 0.0);
        assert_eq!(
            percent(Duration::from_micros(250), Duration::from_millis(1)),
            25.0
        );
    }
}
