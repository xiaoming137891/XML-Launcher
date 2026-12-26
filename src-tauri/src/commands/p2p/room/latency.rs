//! 使用端到端 QUIC 往返耗时选路；中继测量只供显示，二者不能互换。
use iroh::{
    defaults::prod,
    endpoint::transports::{PathSelection, PathSelectionContext, PathSelector},
    Endpoint, RelayMode, RelayUrl, Watcher,
};
use serde::Serialize;
use std::time::Duration;

#[derive(Debug)]
pub(crate) struct LowestLatency;

// 相差不足 5ms 时不在两条健康路径之间来回跳。旧路径消失则立即选择可用路径。
fn faster(current: Option<Duration>, best: Duration) -> bool {
    current.is_none_or(|old| best.saturating_add(Duration::from_millis(5)) <= old)
}

impl PathSelector for LowestLatency {
    fn select(&self, ctx: &PathSelectionContext<'_>) -> PathSelection {
        let mut choice = PathSelection::none();
        let mut current: Option<Duration> = None;
        let fastest = ctx
            .paths()
            .filter_map(|path| {
                let rtt = path.stats()?.rtt;
                if ctx.current() == Some(path.network_path()) {
                    current = Some(current.map_or(rtt, |prev| prev.min(rtt)));
                }
                Some((path, rtt))
            })
            .min_by_key(|(_, rtt)| *rtt);
        if let Some((path, rtt)) = fastest {
            if faster(current, rtt) {
                choice.set(&path);
            }
        }
        choice
    }
}

#[derive(Serialize)]
pub(super) struct RelayInfo {
    name: String,
    rtt_ms: Option<u64>,
    connected: bool,
}

fn region(url: &RelayUrl) -> String {
    let name = url.host_str().unwrap_or_default().trim_end_matches('.');
    match name {
        n if n == prod::AP_RELAY_HOSTNAME.trim_end_matches('.') => "新加坡",
        n if n == prod::NA_EAST_RELAY_HOSTNAME.trim_end_matches('.') => "美国东部",
        n if n == prod::NA_WEST_RELAY_HOSTNAME.trim_end_matches('.') => "美国西部",
        n if n == prod::EU_RELAY_HOSTNAME.trim_end_matches('.') => "欧洲中部",
        _ => name,
    }
    .to_owned()
}

pub(super) fn snapshot(endpoint: &Endpoint) -> Vec<RelayInfo> {
    let report = endpoint.net_report().get();
    let home = endpoint.home_relay_status().get();
    let mut nodes = RelayMode::Default
        .relay_map()
        .urls::<Vec<_>>()
        .into_iter()
        .map(|url| {
            let rtt_ms = report.as_ref().and_then(|report| {
                report
                    .relay_latency
                    .iter()
                    .filter_map(|(_, target, t)| (target == &url).then_some(t))
                    .min()
                    .map(|t| t.as_millis() as u64)
            });
            RelayInfo {
                name: region(&url),
                rtt_ms,
                connected: home.iter().any(|s| s.is_connected() && s.url() == &url),
            }
        })
        .collect::<Vec<_>>();
    nodes.sort_by_key(|n| (n.rtt_ms.unwrap_or(u64::MAX), n.name.clone()));
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefer_lower_rtt_but_do_not_flap() {
        let ms = Duration::from_millis;
        assert!(faster(None, ms(400)));
        assert!(faster(Some(ms(90)), ms(85)));
        assert!(faster(Some(ms(95)), ms(20)));
        assert!(!faster(Some(ms(90)), ms(86)));
        assert!(!faster(Some(ms(19)), ms(20)));
    }
    #[test]
    fn show_four_distinct_production_regions() {
        let mut entries = RelayMode::Default
            .relay_map()
            .urls::<Vec<_>>()
            .iter()
            .map(region)
            .collect::<Vec<_>>();
        entries.sort();
        entries.dedup();
        assert_eq!(entries.len(), 4);
        assert!(entries.contains(&"新加坡".to_owned()));
    }
}
