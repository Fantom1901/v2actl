//! Power management and `status` command.

use serde::Serialize;

use crate::cli::{StatusArgs, client, nodes};
use crate::error::Result;

/// Start the core and transparent proxy.
pub fn on() -> Result<()> {
    let mut client = client()?;
    client.start()?;
    println!("v2rayA started.");
    Ok(())
}

/// Stop the core and transparent proxy.
pub fn off() -> Result<()> {
    let mut client = client()?;
    client.stop()?;
    println!("v2rayA stopped.");
    Ok(())
}

/// Flip the power state.
pub fn toggle() -> Result<()> {
    let mut client = client()?;
    if client.touch()?.running {
        client.stop()?;
        println!("v2rayA stopped.");
    } else {
        client.start()?;
        println!("v2rayA started.");
    }
    Ok(())
}

/// The subset of server information shown by `status`.
#[derive(Debug, Clone, Serialize)]
struct StatusServer {
    id: i64,
    sub: i64,
    name: String,
    address: String,
    net: String,
    ping: String,
}

/// Machine-readable `status` payload.
#[derive(Debug, Clone, Serialize)]
struct StatusJson {
    running: bool,
    network_paused: bool,
    outbound: String,
    /// Group mode: `manual` when a server is pinned, otherwise the balancer
    /// type (e.g. `leastping`).
    mode: String,
    /// Whether `setting.selected` pins a specific server.
    manual: bool,
    server: Option<StatusServer>,
    extra_count: usize,
}

/// Show the core status.
pub fn status(args: StatusArgs) -> Result<()> {
    let mut client = client()?;
    let touch = client.touch()?;
    let outbound = crate::cli::default_outbound();

    // `connectedServer` does not track the pinned selection, so the group's
    // true state comes from `GET /api/outbound`. Fail loudly if that request
    // cannot be made or parsed instead of silently falling back.
    let setting = client.outbound(&outbound)?;
    let group = nodes::active_group(&touch, &outbound, &setting);
    let extra_count = nodes::active_set(&touch, "extra").len();

    let payload = StatusJson {
        running: touch.running,
        network_paused: touch.network_paused,
        outbound: outbound.clone(),
        mode: group.mode.clone(),
        manual: group.manual,
        server: group.server.as_ref().map(|(sub, server)| StatusServer {
            id: server.id,
            sub: *sub,
            name: server.name.clone(),
            address: server.address.clone(),
            net: server.net.clone(),
            ping: server.ping_latency.clone(),
        }),
        extra_count,
    };

    if args.json {
        println!("{}", serde_json::to_string(&payload)?);
    } else {
        print_status(&payload);
    }
    Ok(())
}

fn print_status(payload: &StatusJson) {
    println!(
        "v2rayA: {}",
        if payload.running {
            "running"
        } else {
            "stopped"
        }
    );
    if payload.network_paused {
        println!("network: paused");
    }
    println!("outbound: {}", payload.outbound);
    println!("mode: {}", payload.mode);
    match &payload.server {
        Some(server) => {
            println!("server: {}:{}", server.sub, server.id);
            println!("name: {}", server.name);
            println!("address: {}", server.address);
            println!("protocol: {}", server.net);
            println!("ping: {}", server.ping);
        }
        None => println!("server: none"),
    }
    println!("extra_count: {}", payload.extra_count);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::{
        OutboundSetting, TouchData, TouchResponse, TouchServer, TouchSubscription, TouchType, Which,
    };

    fn server(id: i64, sub: Option<i64>, address: &str) -> TouchServer {
        TouchServer {
            id,
            type_: if sub.is_some() {
                TouchType::SubscriptionServer
            } else {
                TouchType::Server
            },
            name: format!("server-{id}"),
            address: address.into(),
            net: "tcp".into(),
            ping_latency: "10ms".into(),
            sub,
            connected: Some(true),
        }
    }

    fn touch_with(connected: Vec<Which>) -> TouchResponse {
        TouchResponse {
            running: true,
            network_paused: false,
            touch: TouchData {
                servers: vec![],
                subscriptions: vec![TouchSubscription {
                    id: 3,
                    type_: TouchType::Subscription,
                    remarks: Some("Sub".into()),
                    profile_title: None,
                    host: String::new(),
                    address: String::new(),
                    status: String::new(),
                    info: String::new(),
                    servers: vec![
                        server(1, Some(3), "msk.example:8443"),
                        server(2, Some(3), "spb.example:8443"),
                    ],
                    auto_select: false,
                }],
                connected_server: Some(connected),
            },
        }
    }

    #[test]
    fn status_reports_pinned_server_over_connected_order() {
        // connectedServer lists node 2 first, but setting.selected pins node 1.
        let touch = touch_with(vec![
            Which::for_server(Some(0), 2).with_outbound("proxy"),
            Which::for_server(Some(0), 1).with_outbound("proxy"),
        ]);
        let setting = OutboundSetting {
            probe_url: String::new(),
            probe_interval: String::new(),
            type_: "leastping".into(),
            selected: Some("hysteria2://u:p@msk.example:8443?insecure=1".into()),
        };

        let group = nodes::active_group(&touch, "proxy", &setting);
        assert!(group.manual);
        assert_eq!(group.mode, "manual");
        assert_eq!(group.key(), Some((3, 1)));
    }

    #[test]
    fn status_reports_balance_mode_when_no_selection() {
        let touch = touch_with(vec![Which::for_server(Some(0), 2).with_outbound("proxy")]);
        let setting = OutboundSetting {
            type_: "leastping".into(),
            selected: None,
            ..OutboundSetting::default()
        };

        let group = nodes::active_group(&touch, "proxy", &setting);
        assert!(!group.manual);
        assert_eq!(group.mode, "leastping");
        assert_eq!(group.key(), Some((3, 2)));
    }

    #[test]
    fn extra_count_excludes_ghosts() {
        let touch = touch_with(vec![
            Which::for_server(Some(0), 1).with_outbound("extra"),
            // id 77 does not exist -> must not be counted.
            Which::for_server(Some(0), 77).with_outbound("extra"),
        ]);
        assert_eq!(nodes::active_set(&touch, "extra").len(), 1);
    }
}
