//! `list`, `use` and `ping` commands plus shared node helpers.
//!
//! # Index model (important)
//!
//! v2rayA addresses nodes with **indexes**, not database ids:
//! * `TouchServer.id` / `TouchSubscription.id` are 1-based positions in their
//!   arrays (`id = index + 1`).
//! * A `Which` carries `id` = 1-based server index and `sub` = **0-based**
//!   subscription index (this is what `whichOf`, `Locator.Locate` and
//!   `GetNonDuplicated` all use).
//!
//! The CLI keeps the user-facing, 1-based `TouchSubscription.id` (`3:1`), and
//! [`node_to_which`] converts it to the API's 0-based `sub`; [`which_to_node`]
//! converts back.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use crate::api::models::{OutboundSetting, TouchResponse, TouchServer, TouchType, Which};
use crate::cli::{ListArgs, PingArgs, UseArgs, client};
use crate::error::{Error, Result};

/// A node together with its subscription id (`0` for standalone servers).
pub(crate) type Node = (i64, TouchServer);

/// Enumerate nodes, optionally filtered by subscription id.
pub(crate) fn collect_nodes(touch: &TouchResponse, sub: Option<i64>) -> Vec<Node> {
    let mut nodes = Vec::new();

    if sub.is_none_or(|id| id == 0) {
        for server in &touch.touch.servers {
            nodes.push((0, server.clone()));
        }
    }
    for subscription in &touch.touch.subscriptions {
        if sub.is_none_or(|id| id == subscription.id) {
            for server in &subscription.servers {
                nodes.push((subscription.id, server.clone()));
            }
        }
    }
    nodes
}

/// Map a user-facing subscription id (1-based `TouchSubscription.id`) to the
/// API's 0-based `Which.sub` index.
pub(crate) fn sub_index(touch: &TouchResponse, sub_id: i64) -> Option<i64> {
    touch
        .touch
        .subscriptions
        .iter()
        .position(|subscription| subscription.id == sub_id)
        .map(|index| index as i64)
}

/// Build a `Which` for a node, translating the user-facing `sub_id` into the
/// API's index-based `sub`.
pub(crate) fn node_to_which(
    touch: &TouchResponse,
    sub_id: i64,
    server_id: i64,
    outbound: Option<&str>,
) -> Result<Which> {
    let (type_, sub) = if sub_id == 0 {
        (TouchType::Server, None)
    } else {
        let index = sub_index(touch, sub_id)
            .ok_or_else(|| Error::Other(format!("subscription {sub_id} not found")))?;
        (TouchType::SubscriptionServer, Some(index))
    };

    let mut which = Which::new(type_, server_id);
    which.sub = sub;
    which.outbound = outbound.map(ToString::to_string);
    Ok(which)
}

/// Resolve a `Which` returned by the backend into `(sub_id, server)`.
///
/// `which.sub` is a 0-based subscription index and `which.id` a 1-based server
/// index. Returns `None` for "ghosts": references whose `sub:id` no longer
/// exists in the current `touch` payload.
pub(crate) fn which_to_node(touch: &TouchResponse, which: &Which) -> Option<(i64, TouchServer)> {
    match which.type_ {
        TouchType::Server => touch
            .touch
            .servers
            .iter()
            .find(|server| server.id == which.id)
            .cloned()
            .map(|server| (0, server)),
        TouchType::SubscriptionServer => {
            let index = usize::try_from(which.sub?).ok()?;
            let subscription = touch.touch.subscriptions.get(index)?;
            subscription
                .servers
                .iter()
                .find(|server| server.id == which.id)
                .cloned()
                .map(|server| (subscription.id, server))
        }
        TouchType::Subscription => None,
    }
}

/// First entity assigned to the given outbound in `connectedServer`.
///
/// Prefers the member the backend flagged with `selected` (see `markSelected`).
pub(crate) fn connected_which(touch: &TouchResponse, outbound: &str) -> Option<Which> {
    let servers = touch.touch.connected_server.as_ref()?;
    servers
        .iter()
        .find(|which| which.outbound.as_deref() == Some(outbound) && which.selected == Some(true))
        .or_else(|| {
            servers
                .iter()
                .find(|which| which.outbound.as_deref() == Some(outbound))
        })
        .cloned()
}

/// Keys `(sub_id, server_id)` assigned to the given outbound, ghosts excluded.
pub(crate) fn active_set(touch: &TouchResponse, outbound: &str) -> HashSet<(i64, i64)> {
    let mut set = HashSet::new();
    if let Some(servers) = &touch.touch.connected_server {
        for which in servers {
            if which.outbound.as_deref() == Some(outbound)
                && let Some((sub_id, server)) = which_to_node(touch, which)
            {
                set.insert((sub_id, server.id));
            }
        }
    }
    set
}

/// The server actually selected inside an outbound group.
#[derive(Debug, Clone)]
pub(crate) struct ActiveGroup {
    /// `true` when `setting.selected` pins one specific server (`manual` mode).
    pub manual: bool,
    /// Group mode: `manual` when pinned, otherwise the balancer type.
    pub mode: String,
    /// The resolved active server together with its 1-based subscription id.
    pub server: Option<(i64, TouchServer)>,
}

impl ActiveGroup {
    /// Key `(sub_id, server_id)` of the active server.
    pub fn key(&self) -> Option<(i64, i64)> {
        self.server
            .as_ref()
            .map(|(sub_id, server)| (*sub_id, server.id))
    }
}

/// Determine the actually active server of an outbound group.
///
/// `connectedServer` in `/api/touch` only reflects *membership*; the pin lives
/// in `GET /api/outbound` as `setting.selected` (a full share link):
///
/// * `selected` non-empty → that server is active (`manual` mode);
/// * `selected` empty → the group balances, and the first member (preferring
///   the one flagged `selected`) is reported together with `setting.type`.
pub(crate) fn active_group(
    touch: &TouchResponse,
    outbound: &str,
    setting: &OutboundSetting,
) -> ActiveGroup {
    let selected = setting
        .selected
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    if let Some(link) = selected {
        let server = share_host(link)
            .and_then(|host| find_by_address(touch, &host))
            .or_else(|| connected_which(touch, outbound).and_then(|w| which_to_node(touch, &w)));
        return ActiveGroup {
            manual: true,
            mode: "manual".to_string(),
            server,
        };
    }

    let server = connected_which(touch, outbound).and_then(|which| which_to_node(touch, &which));
    ActiveGroup {
        manual: false,
        mode: if setting.type_.is_empty() {
            "balance".to_string()
        } else {
            setting.type_.clone()
        },
        server,
    }
}

/// Extract the `host:port` authority from a share link.
///
/// Works for links with credentials (`scheme://user:pass@host:port?...`) and
/// degrades gracefully for opaque ones (e.g. base64 `vmess://...`).
pub(crate) fn share_host(link: &str) -> Option<String> {
    let after_userinfo = link
        .rsplit_once('@')
        .map(|(_, rest)| rest)
        .or_else(|| link.split_once("://").map(|(_, rest)| rest))?;

    // Drop the query/fragment and any trailing path.
    let authority = after_userinfo
        .split(['?', '#', '/'])
        .next()
        .unwrap_or(after_userinfo)
        .trim();

    if authority.is_empty() || authority.contains(' ') {
        None
    } else {
        Some(authority.to_string())
    }
}

/// Find a server whose address matches the share-link authority.
pub(crate) fn find_by_address(touch: &TouchResponse, host: &str) -> Option<(i64, TouchServer)> {
    for subscription in &touch.touch.subscriptions {
        for server in &subscription.servers {
            if address_matches(&server.address, host) {
                return Some((subscription.id, server.clone()));
            }
        }
    }
    for server in &touch.touch.servers {
        if address_matches(&server.address, host) {
            return Some((0, server.clone()));
        }
    }
    None
}

/// Whether a server address (`host` or `host:port`) matches a link authority.
pub(crate) fn address_matches(server_address: &str, host: &str) -> bool {
    let a = normalize_address(server_address);
    let b = normalize_address(host);
    if a == b {
        return true;
    }
    let (a_host, a_port) = split_host_port(&a);
    let (b_host, b_port) = split_host_port(&b);
    if a_host != b_host {
        return false;
    }
    match (a_port, b_port) {
        (Some(left), Some(right)) => left == right,
        // Missing port on either side is treated as a wildcard.
        _ => true,
    }
}

fn normalize_address(value: &str) -> String {
    value.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// Split `host:port` into its parts, tolerating IPv6 literals without brackets.
fn split_host_port(value: &str) -> (String, Option<String>) {
    match value.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && !port.contains(':') => {
            (host.to_string(), Some(port.to_string()))
        }
        _ => (value.to_string(), None),
    }
}

/// Parse `<sub_id>:<server_id>` or `<server_id>`.
pub(crate) fn parse_target(target: &str) -> Result<(Option<i64>, i64)> {
    match target.split_once(':') {
        Some((sub, id)) => {
            let sub = sub
                .trim()
                .parse::<i64>()
                .map_err(|_| Error::Arg(format!("invalid subscription id in `{target}`")))?;
            let id = id
                .trim()
                .parse::<i64>()
                .map_err(|_| Error::Arg(format!("invalid server id in `{target}`")))?;
            Ok((Some(sub), id))
        }
        None => {
            let id = target
                .trim()
                .parse::<i64>()
                .map_err(|_| Error::Arg(format!("invalid target `{target}`")))?;
            Ok((None, id))
        }
    }
}

/// Extract the `whiches` array from a latency response.
fn response_whiches(data: &Value) -> Vec<Which> {
    let items = data
        .get("whiches")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| data.as_array().cloned())
        .unwrap_or_default();

    items
        .into_iter()
        .filter_map(|item| serde_json::from_value(item).ok())
        .collect()
}

/// Map `(sub_id, server_id)` → latency string from a latency response.
pub(crate) fn latency_map(touch: &TouchResponse, data: &Value) -> HashMap<(i64, i64), String> {
    let mut map = HashMap::new();
    for which in response_whiches(data) {
        if let Some((sub_id, server)) = which_to_node(touch, &which) {
            map.insert((sub_id, server.id), which.ping_latency.unwrap_or_default());
        }
    }
    map
}

/// Classification of a `pingLatency` value.
#[derive(Debug, PartialEq, Eq)]
enum Latency {
    /// A real measurement, e.g. `356ms`.
    Measured,
    /// A server-side error string, e.g. `TIMEOUT` or `server #1 ... does not exist`.
    Failed(String),
    /// No value at all.
    Empty,
}

/// A measured latency always starts with a number (`"%.0fms"`); every backend
/// failure (`TIMEOUT`, `INVALID`, `server #… does not exist…`) starts with a
/// letter. This mirrors the frontend's `isNaN(parseInt(...))` check.
fn classify_latency(raw: &str) -> Latency {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Latency::Empty;
    }
    let without_sign = trimmed.strip_prefix('-').unwrap_or(trimmed);
    if without_sign
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_digit())
    {
        Latency::Measured
    } else {
        Latency::Failed(trimmed.to_string())
    }
}

/// JSON representation of a node for `list --json`.
#[derive(Debug, Serialize)]
struct NodeJson {
    sub: i64,
    id: i64,
    name: String,
    address: String,
    net: String,
    ping: String,
    /// The single active server of the group (marker `*`).
    active: bool,
    /// A member of the group but not the active server (marker `~`).
    in_group: bool,
    /// Assigned to the `extra` outbound (marker `+`).
    extra: bool,
    connected: bool,
}

/// List nodes.
pub fn list(args: ListArgs) -> Result<()> {
    let mut client = client()?;
    let touch = client.touch()?;
    let outbound = crate::cli::default_outbound();
    let setting = client.outbound(&outbound)?;

    let group = active_group(&touch, &outbound, &setting);
    let active = group.key();
    let in_group = active_set(&touch, &outbound);
    let extra = active_set(&touch, "extra");
    let nodes = collect_nodes(&touch, args.sub);

    if args.json {
        let payload: Vec<NodeJson> = nodes
            .iter()
            .map(|(sub, server)| {
                let key = (*sub, server.id);
                NodeJson {
                    sub: *sub,
                    id: server.id,
                    name: server.name.clone(),
                    address: server.address.clone(),
                    net: server.net.clone(),
                    ping: server.ping_latency.clone(),
                    active: active == Some(key),
                    in_group: in_group.contains(&key),
                    extra: extra.contains(&key),
                    connected: server.connected.unwrap_or(false),
                }
            })
            .collect();
        println!("{}", serde_json::to_string(&payload)?);
    } else {
        for (sub, server) in &nodes {
            let key = (*sub, server.id);
            let marker = if active == Some(key) {
                '*'
            } else if in_group.contains(&key) {
                '~'
            } else if extra.contains(&key) {
                '+'
            } else {
                ' '
            };
            println!(
                "{marker} {sub}:{id}\t{name}\t{address}\t{ping}",
                id = server.id,
                name = server.name,
                address = server.address,
                ping = server.ping_latency,
            );
        }
    }
    Ok(())
}

/// Switch the active node.
///
/// Keeps `connectedServer` and `setting.selected` in sync: a node that is not
/// yet a member of the group is added first, then pinned.
pub fn use_node(args: UseArgs) -> Result<()> {
    let (sub, id) = parse_target(&args.target)?;
    let outbound = args.outbound.unwrap_or_else(crate::cli::default_outbound);
    let sub_id = sub.unwrap_or(0);

    let mut client = client()?;
    let touch = client.touch()?;
    let which = node_to_which(&touch, sub_id, id, Some(&outbound))?;
    let in_group = active_set(&touch, &outbound).contains(&(sub_id, id));

    if args.select_only || in_group {
        // Already a member: just pin it, exactly like the web UI dropdown.
        client.select_outbound(&outbound, Some(which))?;
        println!("Selected {sub_id}:{id} in outbound `{outbound}`.");
    } else {
        client.set_outbound_connections(&outbound, vec![which.clone()])?;
        client.select_outbound(&outbound, Some(which))?;
        println!("Assigned {sub_id}:{id} to outbound `{outbound}` and pinned it.");
    }
    Ok(())
}

/// Measure node latency.
pub fn ping(args: PingArgs) -> Result<()> {
    let mut client = client()?;
    let touch = client.touch()?;
    let nodes = collect_nodes(&touch, args.sub);

    // `sub` is converted to the 0-based index the latency endpoints expect.
    let whiches: Vec<Which> = nodes
        .iter()
        .map(|(sub_id, server)| node_to_which(&touch, *sub_id, server.id, None))
        .collect::<Result<_>>()?;

    let data = if args.http {
        client.http_latency(&whiches)?
    } else {
        client.node_latency(&whiches)?
    };

    if args.json {
        println!("{}", serde_json::to_string(&data)?);
    } else {
        let latencies = latency_map(&touch, &data);
        for (sub_id, server) in &nodes {
            let raw = latencies
                .get(&(*sub_id, server.id))
                .cloned()
                .unwrap_or_default();
            let display = match classify_latency(&raw) {
                Latency::Measured => raw,
                Latency::Failed(message) => format!("ERROR: {message}"),
                Latency::Empty => "-".to_string(),
            };
            println!(
                "{sub_id}:{id}\t{name}\t{display}",
                id = server.id,
                name = server.name
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::{TouchData, TouchSubscription};

    fn subscription(id: i64, servers: &[(i64, &str)]) -> TouchSubscription {
        TouchSubscription {
            id,
            type_: TouchType::Subscription,
            remarks: Some(format!("Sub {id}")),
            profile_title: None,
            host: String::new(),
            address: String::new(),
            status: String::new(),
            info: String::new(),
            servers: servers
                .iter()
                .map(|(sid, address)| TouchServer {
                    id: *sid,
                    type_: TouchType::SubscriptionServer,
                    name: format!("node-{sid}"),
                    address: (*address).into(),
                    net: "tcp".into(),
                    ping_latency: String::new(),
                    sub: None,
                    connected: Some(true),
                })
                .collect(),
            auto_select: false,
        }
    }

    fn which(sub_index: i64, id: i64, outbound: Option<&str>) -> Which {
        let mut which = Which::new(TouchType::SubscriptionServer, id);
        which.sub = Some(sub_index);
        which.outbound = outbound.map(ToString::to_string);
        which
    }

    fn touch_with(subscriptions: Vec<TouchSubscription>, connected: Vec<Which>) -> TouchResponse {
        TouchResponse {
            running: true,
            network_paused: false,
            touch: TouchData {
                servers: vec![],
                subscriptions,
                connected_server: Some(connected),
            },
        }
    }

    #[test]
    fn parse_target_forms() {
        assert_eq!(parse_target("42").unwrap(), (None, 42));
        assert_eq!(parse_target("3:42").unwrap(), (Some(3), 42));
        assert!(parse_target("abc").is_err());
        assert!(parse_target("3:x").is_err());
    }

    #[test]
    fn collect_nodes_filters_by_sub() {
        let touch = touch_with(
            vec![
                subscription(1, &[(1, "a"), (2, "b")]),
                subscription(2, &[(1, "c")]),
            ],
            vec![],
        );
        assert_eq!(collect_nodes(&touch, None).len(), 3);
        assert_eq!(collect_nodes(&touch, Some(1)).len(), 2);
        assert_eq!(collect_nodes(&touch, Some(2)).len(), 1);
    }

    /// 1-based subscription ids (`1, 2, 3`) become 0-based `Which.sub` (`0, 1, 2`).
    #[test]
    fn sub_id_converts_to_zero_based_which_sub() {
        let touch = touch_with(
            vec![
                subscription(1, &[(1, "a")]),
                subscription(2, &[(1, "b")]),
                subscription(3, &[(1, "c")]),
            ],
            vec![],
        );

        assert_eq!(sub_index(&touch, 1), Some(0));
        assert_eq!(sub_index(&touch, 2), Some(1));
        assert_eq!(sub_index(&touch, 3), Some(2));
        assert_eq!(sub_index(&touch, 99), None);

        for (sub_id, expected_sub) in [(1, 0), (2, 1), (3, 2)] {
            let which = node_to_which(&touch, sub_id, 1, Some("proxy")).unwrap();
            assert_eq!(which.type_, TouchType::SubscriptionServer);
            assert_eq!(which.id, 1);
            assert_eq!(which.sub, Some(expected_sub));
            let json = serde_json::to_value(&which).unwrap();
            assert_eq!(json["sub"], expected_sub);
        }
    }

    #[test]
    fn standalone_node_has_no_sub() {
        let touch = touch_with(vec![], vec![]);
        let which = node_to_which(&touch, 0, 5, None).unwrap();
        assert_eq!(which.type_, TouchType::Server);
        assert_eq!(which.id, 5);
        assert!(which.sub.is_none());
    }

    /// The `356ms` from the bug report belongs to server `3:1`.
    #[test]
    fn latency_response_maps_back_to_sub_id() {
        let touch = touch_with(
            vec![
                subscription(1, &[(1, "a.example:443")]),
                subscription(2, &[(1, "b.example:443")]),
                subscription(3, &[(1, "msk.example:8443")]),
            ],
            vec![],
        );

        // Backend reply: 0-based `sub` = 2 (third subscription), id = 1.
        let which: Which = serde_json::from_str(
            r#"{"_type":"subscriptionServer","id":1,"sub":2,"pingLatency":"356ms"}"#,
        )
        .unwrap();
        let (sub_id, server) = which_to_node(&touch, &which).unwrap();
        assert_eq!(sub_id, 3);
        assert_eq!(server.id, 1);
        assert_eq!(format!("{sub_id}:{}", server.id), "3:1");

        let data = serde_json::json!({
            "whiches": [serde_json::to_value(&which).unwrap()]
        });
        let map = latency_map(&touch, &data);
        assert_eq!(map.get(&(3, 1)).map(String::as_str), Some("356ms"));
    }

    #[test]
    fn classify_latency_distinguishes_serverbound_errors() {
        assert_eq!(classify_latency("356ms"), Latency::Measured);
        assert_eq!(classify_latency("0ms"), Latency::Measured);
        assert_eq!(classify_latency(""), Latency::Empty);
        assert_eq!(
            classify_latency("server #1 of subscription #4 does not exist; reload the page"),
            Latency::Failed(
                "server #1 of subscription #4 does not exist; reload the page".to_string()
            )
        );
        assert_eq!(
            classify_latency("TIMEOUT"),
            Latency::Failed("TIMEOUT".to_string())
        );
    }

    #[test]
    fn share_host_parses_authority() {
        assert_eq!(
            share_host("hysteria2://user:pass@msk-nixadev.duckdns.org:8443?insecure=1#t"),
            Some("msk-nixadev.duckdns.org:8443".to_string())
        );
        assert_eq!(
            share_host("trojan://pw@example.com:443?security=tls"),
            Some("example.com:443".to_string())
        );
        assert_eq!(share_host(""), None);
    }

    #[test]
    fn address_matches_host_and_port() {
        assert!(address_matches(
            "msk-nixadev.duckdns.org:8443",
            "msk-nixadev.duckdns.org:8443"
        ));
        assert!(address_matches(
            "MSK-Nixadev.duckdns.org:8443",
            "msk-nixadev.duckdns.org:8443"
        ));
        assert!(address_matches(
            "msk-nixadev.duckdns.org",
            "msk-nixadev.duckdns.org:8443"
        ));
        assert!(!address_matches("example.com:8443", "example.com:443"));
        assert!(!address_matches("other.example", "example.com:443"));
    }

    #[test]
    fn active_group_matches_selected_share_link_to_server() {
        let touch = touch_with(
            vec![
                subscription(1, &[(1, "a.example:443")]),
                subscription(2, &[(1, "b.example:443")]),
                subscription(3, &[(1, "msk-nixadev.duckdns.org:8443")]),
            ],
            vec![which(2, 1, Some("proxy"))],
        );

        let setting = OutboundSetting {
            probe_url: String::new(),
            probe_interval: String::new(),
            type_: "leastping".into(),
            selected: Some(
                "hysteria2://user:pass@msk-nixadev.duckdns.org:8443?insecure=1#msk".into(),
            ),
        };

        let group = active_group(&touch, "proxy", &setting);
        assert!(group.manual);
        assert_eq!(group.mode, "manual");
        assert_eq!(group.key(), Some((3, 1)));
    }

    #[test]
    fn active_group_without_selection_uses_connected_server_and_mode() {
        let touch = touch_with(
            vec![subscription(3, &[(1, "a.example:443")])],
            vec![which(0, 1, Some("proxy"))],
        );
        let setting = OutboundSetting {
            type_: "leastping".into(),
            selected: Some("   ".into()),
            ..OutboundSetting::default()
        };

        let group = active_group(&touch, "proxy", &setting);
        assert!(!group.manual);
        assert_eq!(group.mode, "leastping");
        assert_eq!(group.key(), Some((3, 1)));
    }

    #[test]
    fn active_group_prefers_selected_flag() {
        // Two members, backend flagged the second as `selected`.
        let mut first = which(0, 1, Some("proxy"));
        first.selected = Some(false);
        let mut second = which(0, 2, Some("proxy"));
        second.selected = Some(true);
        let touch = touch_with(
            vec![subscription(3, &[(1, "a"), (2, "b")])],
            vec![first, second],
        );

        let setting = OutboundSetting::default();
        let group = active_group(&touch, "proxy", &setting);
        assert_eq!(group.key(), Some((3, 2)));
    }

    #[test]
    fn active_set_ignores_ghost_references() {
        let touch = touch_with(
            vec![subscription(1, &[(1, "a.example:443")])],
            vec![which(0, 1, Some("extra")), which(0, 99, Some("extra"))],
        );
        assert_eq!(active_set(&touch, "extra").len(), 1);
        assert!(active_set(&touch, "extra").contains(&(1, 1)));
    }
}
