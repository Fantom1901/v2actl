//! `sub` subcommands: list, update and import.

use serde::Serialize;

use crate::api::V2aClient;
use crate::api::models::TouchSubscription;
use crate::cli::{SubImportArgs, SubListArgs, SubUpdateArgs, client};
use crate::error::Result;

/// JSON representation of a subscription.
#[derive(Debug, Serialize)]
struct SubJson {
    id: i64,
    title: String,
    host: String,
    address: String,
    status: String,
    info: String,
    servers: usize,
    auto_select: bool,
}

fn title(subscription: &TouchSubscription) -> String {
    subscription
        .remarks
        .clone()
        .or_else(|| subscription.profile_title.clone())
        .unwrap_or_else(|| format!("#{}", subscription.id))
}

/// List subscriptions.
pub fn list(args: SubListArgs) -> Result<()> {
    let mut client = client()?;
    let touch = client.touch()?;
    let subscriptions = &touch.touch.subscriptions;

    if args.json {
        let payload: Vec<SubJson> = subscriptions
            .iter()
            .map(|subscription| SubJson {
                id: subscription.id,
                title: title(subscription),
                host: subscription.host.clone(),
                address: subscription.address.clone(),
                status: subscription.status.clone(),
                info: subscription.info.clone(),
                servers: subscription.servers.len(),
                auto_select: subscription.auto_select,
            })
            .collect();
        println!("{}", serde_json::to_string(&payload)?);
    } else {
        for subscription in subscriptions {
            println!(
                "{id}\t{title}\t{servers} servers\t{status}\t{info}",
                id = subscription.id,
                title = title(subscription),
                servers = subscription.servers.len(),
                status = subscription.status,
                info = subscription.info,
            );
        }
    }
    Ok(())
}

/// Update one or all subscriptions.
pub fn update(args: SubUpdateArgs) -> Result<()> {
    let mut client = client()?;

    match args.id {
        Some(id) => {
            client.update_subscription(V2aClient::subscription_which(id), args.bypass_proxy)?;
            println!("Updated subscription {id}.");
        }
        None => {
            let touch = client.touch()?;
            let ids: Vec<i64> = touch
                .touch
                .subscriptions
                .iter()
                .map(|subscription| subscription.id)
                .collect();
            if ids.is_empty() {
                println!("No subscriptions to update.");
                return Ok(());
            }
            for id in ids {
                client.update_subscription(V2aClient::subscription_which(id), args.bypass_proxy)?;
                println!("Updated subscription {id}.");
            }
        }
    }
    Ok(())
}

/// Import a subscription URL or a share link.
pub fn import(args: SubImportArgs) -> Result<()> {
    let mut client = client()?;
    client.import(&args.url, args.bypass_proxy)?;
    println!("Imported {}.", args.url);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::TouchType;

    #[test]
    fn title_prefers_remarks_then_profile() {
        let mut subscription = TouchSubscription {
            id: 9,
            type_: TouchType::Subscription,
            remarks: Some("Remarks".into()),
            profile_title: Some("Profile".into()),
            host: String::new(),
            address: String::new(),
            status: String::new(),
            info: String::new(),
            servers: vec![],
            auto_select: false,
        };
        assert_eq!(title(&subscription), "Remarks");

        subscription.remarks = None;
        assert_eq!(title(&subscription), "Profile");

        subscription.profile_title = None;
        assert_eq!(title(&subscription), "#9");
    }
}
