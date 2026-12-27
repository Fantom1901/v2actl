//! Typed wrappers for every v2rayA endpoint used by the CLI.

use reqwest::Method;
use serde_json::{Value, json};

use crate::api::client::V2aClient;
use crate::api::models::{
    OutboundResponse, OutboundSetting, TouchResponse, TouchType, VersionResponse, Which,
};
use crate::error::{Error, Result};

impl V2aClient {
    /// `GET /api/version` — daemon and core versions.
    pub fn version(&mut self) -> Result<VersionResponse> {
        self.request_typed(Method::GET, "/api/version", Vec::new(), None)
    }

    /// `GET /api/touch` — full state of servers, subscriptions and connections.
    pub fn touch(&mut self) -> Result<TouchResponse> {
        self.request_typed(Method::GET, "/api/touch", Vec::new(), None)
    }

    /// `POST /api/v2ray` — start the core and the transparent proxy.
    pub fn start(&mut self) -> Result<()> {
        match self.request_json(Method::POST, "/api/v2ray", Vec::new(), Some(json!({}))) {
            Err(Error::Http(_)) => self.wait_connected(),
            other => other.map(|_| ()),
        }
    }

    /// `DELETE /api/v2ray` — stop the core and the transparent proxy.
    pub fn stop(&mut self) -> Result<()> {
        self.request_json(Method::DELETE, "/api/v2ray", Vec::new(), None)
            .map(|_| ())
    }

    /// `PUT /api/outboundConnections` — assign a node list to an outbound.
    pub fn set_outbound_connections(&mut self, outbound: &str, touches: Vec<Which>) -> Result<()> {
        let body = json!({ "outbound": outbound, "touches": touches });
        match self.request_json(
            Method::PUT,
            "/api/outboundConnections",
            Vec::new(),
            Some(body),
        ) {
            Err(Error::Http(_)) => self.wait_connected(),
            other => other.map(|_| ()),
        }
    }

    /// `PUT /api/outboundSelection` — pin (or with `None` reset) a node inside a
    /// balancer group.
    pub fn select_outbound(&mut self, outbound: &str, which: Option<Which>) -> Result<()> {
        let body = json!({ "outbound": outbound, "which": which });
        self.request_json(
            Method::PUT,
            "/api/outboundSelection",
            Vec::new(),
            Some(body),
        )
        .map(|_| ())
    }

    /// `GET /api/outbounds` — names of all configured outbounds.
    pub fn outbounds(&mut self) -> Result<Vec<String>> {
        let value = self.request_json(Method::GET, "/api/outbounds", Vec::new(), None)?;
        Ok(extract_outbounds(value))
    }

    /// `GET /api/outbound?outbound=<name>` — settings of a single outbound.
    ///
    /// The daemon wraps them in `{"setting": {...}}`, so the envelope payload is
    /// decoded as [`OutboundResponse`] and the inner `setting` is returned.
    pub fn outbound(&mut self, name: &str) -> Result<OutboundSetting> {
        let query = vec![("outbound".to_string(), name.to_string())];
        let response: OutboundResponse =
            self.request_typed(Method::GET, "/api/outbound", query, None)?;
        Ok(response.setting)
    }

    /// `PUT /api/subscription` — update one subscription.
    ///
    /// The daemon (and the web UI) expect a *flat* body: the `Which` fields sit
    /// at the top level, optionally alongside `bypassProxy`.
    pub fn update_subscription(&mut self, which: Which, bypass_proxy: bool) -> Result<()> {
        let body = subscription_update_body(&which, bypass_proxy)?;
        self.request_json(Method::PUT, "/api/subscription", Vec::new(), Some(body))
            .map(|_| ())
    }

    /// `POST /api/import` — import a subscription URL or a raw share link.
    pub fn import(&mut self, url: &str, bypass_proxy: bool) -> Result<()> {
        let body = json!({ "url": url, "which": null, "bypassProxy": bypass_proxy });
        self.request_json(Method::POST, "/api/import", Vec::new(), Some(body))
            .map(|_| ())
    }

    /// Build the `whiches` query parameter (a URL-encoded JSON string).
    fn latency_query(whiches: &[Which]) -> Result<Vec<(String, String)>> {
        Ok(vec![(
            "whiches".to_string(),
            crate::api::client::json_param(&whiches)?,
        )])
    }

    /// `GET /api/nodeLatency?whiches=<json>` — TCP latency measurement.
    pub fn node_latency(&mut self, whiches: &[Which]) -> Result<Value> {
        let query = Self::latency_query(whiches)?;
        self.request_json(Method::GET, "/api/nodeLatency", query, None)
    }

    /// `GET /api/httpLatency?whiches=<json>` — HTTP latency measurement.
    pub fn http_latency(&mut self, whiches: &[Which]) -> Result<Value> {
        let query = Self::latency_query(whiches)?;
        self.request_json(Method::GET, "/api/httpLatency", query, None)
    }

    /// `GET /api/logger?skip=<offset>` — read core logs from a byte offset.
    pub fn logger(&mut self, skip: usize) -> Result<String> {
        let query = vec![("skip".to_string(), skip.to_string())];
        self.request_text("/api/logger", query)
    }

    /// Convenience helper: build a `Which` for a subscription update.
    pub fn subscription_which(id: i64) -> Which {
        Which::new(TouchType::Subscription, id)
    }
}

/// Build the flat request body for `PUT /api/subscription`.
///
/// `which` is serialized directly into the root object (the daemon expects
/// `{"_type": "subscription", "id": ...}`), with `bypassProxy` added at the
/// same level when requested.
fn subscription_update_body(which: &Which, bypass_proxy: bool) -> Result<Value> {
    let mut body = serde_json::to_value(which)?;
    if bypass_proxy {
        body["bypassProxy"] = json!(true);
    }
    Ok(body)
}

/// Accept both `{"outbounds": [...]}` and a bare array.
fn extract_outbounds(value: Value) -> Vec<String> {
    let array = value
        .get("outbounds")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| value.as_array().cloned())
        .unwrap_or_default();

    array
        .into_iter()
        .filter_map(|item| match item {
            Value::String(name) => Some(name),
            Value::Object(map) => map
                .get("name")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outbounds_from_object() {
        let value = json!({"outbounds": ["proxy", "direct", "extra"]});
        assert_eq!(extract_outbounds(value), vec!["proxy", "direct", "extra"]);
    }

    #[test]
    fn outbounds_from_array_of_objects() {
        let value = json!([{"name": "proxy"}, {"name": "direct"}]);
        assert_eq!(extract_outbounds(value), vec!["proxy", "direct"]);
    }

    #[test]
    fn subscription_which_has_correct_type() {
        let which = V2aClient::subscription_which(5);
        let value = serde_json::to_value(&which).unwrap();
        assert_eq!(value["_type"], "subscription");
        assert_eq!(value["id"], 5);
    }

    #[test]
    fn subscription_update_body_is_flat() {
        // Exact body the daemon and the web UI expect for `PUT /api/subscription`.
        let which = V2aClient::subscription_which(3);

        let body = subscription_update_body(&which, false).unwrap();
        assert_eq!(body, json!({ "_type": "subscription", "id": 3 }));
        assert!(
            body.get("which").is_none(),
            "body must not nest the node under a `which` key"
        );

        let body = subscription_update_body(&which, true).unwrap();
        assert_eq!(
            body,
            json!({ "_type": "subscription", "id": 3, "bypassProxy": true })
        );
        assert!(body.get("which").is_none());
    }
}
