//! Strictly typed data structures mirroring the v2rayA REST API.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// Deserialize a value that may be explicitly `null`, falling back to
/// `Default::default()` for the type.
///
/// v2rayA frequently emits explicit `null`s for absent fields (for example
/// `"message": null` in the `/api/login` response). Plain `#[serde(default)]`
/// only covers *missing* fields, so every optional field is annotated with
/// `default` **and** this function to accept both `null` and omission.
fn null_to_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// The kind of entity a [`Which`] points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TouchType {
    /// A standalone server.
    Server,
    /// A subscription.
    Subscription,
    /// A server that belongs to a subscription.
    SubscriptionServer,
}

/// A lightweight reference to a server or subscription.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Which {
    /// Entity kind. Serialized as `_type`.
    #[serde(rename = "_type")]
    pub type_: TouchType,
    /// Entity id.
    pub id: i64,
    /// Owning subscription id (for subscription servers).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub: Option<i64>,
    /// Cached ping latency.
    #[serde(
        rename = "pingLatency",
        alias = "ping_latency",
        skip_serializing_if = "Option::is_none"
    )]
    pub ping_latency: Option<String>,
    /// Share link, when the entity was imported from a raw link.
    #[serde(
        rename = "link",
        alias = "Link",
        skip_serializing_if = "Option::is_none"
    )]
    pub link: Option<String>,
    /// Outbound the entity is assigned to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outbound: Option<String>,
    /// Whether the entity is selected inside a balancer group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
}

impl Which {
    /// Create a bare reference of the given kind and id.
    pub fn new(type_: TouchType, id: i64) -> Self {
        Which {
            type_,
            id,
            sub: None,
            ping_latency: None,
            link: None,
            outbound: None,
            selected: None,
        }
    }

    /// Create a reference for a subscription/server pair, choosing the right
    /// [`TouchType`] automatically.
    pub fn for_server(sub: Option<i64>, id: i64) -> Self {
        let type_ = match sub {
            Some(_) => TouchType::SubscriptionServer,
            None => TouchType::Server,
        };
        Which {
            sub,
            ..Which::new(type_, id)
        }
    }

    /// Builder-style setter for the outbound field.
    pub fn with_outbound(mut self, outbound: impl Into<String>) -> Self {
        self.outbound = Some(outbound.into());
        self
    }
}

/// A fully described server from `/api/touch`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TouchServer {
    /// Server id.
    pub id: i64,
    /// Entity kind (`server` or `subscriptionServer`).
    #[serde(rename = "_type")]
    pub type_: TouchType,
    /// Display name.
    #[serde(default, deserialize_with = "null_to_default")]
    pub name: String,
    /// Host address.
    #[serde(default, deserialize_with = "null_to_default")]
    pub address: String,
    /// Network protocol (tcp, ws, ...).
    #[serde(default, deserialize_with = "null_to_default")]
    pub net: String,
    /// Cached ping latency.
    #[serde(rename = "pingLatency", default, deserialize_with = "null_to_default")]
    pub ping_latency: String,
    /// Owning subscription id.
    #[serde(default)]
    pub sub: Option<i64>,
    /// Whether the core currently has an active connection to this server.
    #[serde(default)]
    pub connected: Option<bool>,
}

/// A subscription from `/api/touch`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TouchSubscription {
    /// Subscription id.
    pub id: i64,
    /// Entity kind (`subscription`).
    #[serde(rename = "_type")]
    pub type_: TouchType,
    /// Human readable remark.
    #[serde(default)]
    pub remarks: Option<String>,
    /// Subscription profile title.
    #[serde(rename = "profileTitle", default)]
    pub profile_title: Option<String>,
    /// Subscription host.
    #[serde(default, deserialize_with = "null_to_default")]
    pub host: String,
    /// Subscription URL.
    #[serde(default, deserialize_with = "null_to_default")]
    pub address: String,
    /// Last update status.
    #[serde(default, deserialize_with = "null_to_default")]
    pub status: String,
    /// Informational message (e.g. last update time).
    #[serde(default, deserialize_with = "null_to_default")]
    pub info: String,
    /// Servers contained in the subscription.
    #[serde(default, deserialize_with = "null_to_default")]
    pub servers: Vec<TouchServer>,
    /// Whether the subscription auto-selects the fastest server.
    #[serde(rename = "autoSelect", default, deserialize_with = "null_to_default")]
    pub auto_select: bool,
}

/// Payload nested under `touch` in [`TouchResponse`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TouchData {
    /// Standalone servers.
    #[serde(default, deserialize_with = "null_to_default")]
    pub servers: Vec<TouchServer>,
    /// Subscriptions.
    #[serde(default, deserialize_with = "null_to_default")]
    pub subscriptions: Vec<TouchSubscription>,
    /// Currently connected entities, one entry per outbound.
    #[serde(rename = "connectedServer", default)]
    pub connected_server: Option<Vec<Which>>,
}

/// Response of `GET /api/touch`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TouchResponse {
    /// Whether the core is running.
    #[serde(default, deserialize_with = "null_to_default")]
    pub running: bool,
    /// Whether networking is paused.
    #[serde(
        rename = "networkPaused",
        default,
        deserialize_with = "null_to_default"
    )]
    pub network_paused: bool,
    /// Detailed connection state.
    #[serde(default, deserialize_with = "null_to_default")]
    pub touch: TouchData,
}

/// Settings of a single outbound (`GET /api/outbound`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OutboundSetting {
    /// Probe URL used by the balancer.
    #[serde(rename = "probeURL", default, deserialize_with = "null_to_default")]
    pub probe_url: String,
    /// Probe interval.
    #[serde(
        rename = "probeInterval",
        default,
        deserialize_with = "null_to_default"
    )]
    pub probe_interval: String,
    /// Balancer type.
    #[serde(rename = "type", default, deserialize_with = "null_to_default")]
    pub type_: String,
    /// Currently pinned server.
    #[serde(default)]
    pub selected: Option<String>,
}

/// Response of `GET /api/outbound?outbound=<name>`.
///
/// The daemon nests the outbound settings under a `setting` key, so the raw
/// `data` must not be deserialized directly into [`OutboundSetting`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OutboundResponse {
    /// The outbound settings.
    #[serde(default, deserialize_with = "null_to_default")]
    pub setting: OutboundSetting,
}

/// Response of `GET /api/version`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VersionResponse {
    /// v2rayA daemon version.
    #[serde(default, deserialize_with = "null_to_default")]
    pub version: String,
    /// Core (xray/v2ray) version.
    #[serde(rename = "coreVersion", default)]
    pub core_version: Option<String>,
    /// Host operating system.
    #[serde(default, deserialize_with = "null_to_default")]
    pub os: String,
    /// Whether the daemon runs as root.
    #[serde(rename = "isRoot", default, deserialize_with = "null_to_default")]
    pub is_root: bool,
    /// Whether TUN mode is supported.
    #[serde(rename = "tunSupported", default, deserialize_with = "null_to_default")]
    pub tun_supported: bool,
    /// v2rayA lite mode flag.
    #[serde(default, deserialize_with = "null_to_default")]
    pub lite: i32,
}

/// Response of `POST /api/login`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginResponse {
    /// Freshly issued JWT token. `null`/absent becomes an empty string so the
    /// caller can report a clear error instead of a parse failure.
    #[serde(default, deserialize_with = "null_to_default")]
    pub token: String,
}

/// The uniform API envelope wrapping every JSON response.
#[derive(Debug, Clone, Deserialize)]
pub struct ApiEnvelope<T> {
    /// `SUCCESS` or `FAIL`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub code: String,
    /// Human readable message. May be `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub message: String,
    /// Machine readable error code. May be absent or `null`.
    #[serde(rename = "errorCode", default, deserialize_with = "null_to_default")]
    pub error_code: String,
    /// Payload. Missing/`null` data maps to `None`.
    pub data: Option<T>,
}

impl<T> ApiEnvelope<T> {
    /// Whether the envelope represents a successful call.
    pub fn is_success(&self) -> bool {
        self.code == "SUCCESS"
    }
}

/// Convenience alias for an envelope carrying a raw JSON value.
pub type RawEnvelope = ApiEnvelope<Value>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_serializes_type_with_underscore() {
        let which = Which::for_server(Some(3), 42).with_outbound("proxy");
        let value = serde_json::to_value(&which).unwrap();
        assert_eq!(value["_type"], "subscriptionServer");
        assert_eq!(value["id"], 42);
        assert_eq!(value["sub"], 3);
        assert_eq!(value["outbound"], "proxy");
        assert!(value.get("pingLatency").is_none());
    }

    #[test]
    fn standalone_server_uses_server_type() {
        let which = Which::for_server(None, 7);
        let value = serde_json::to_value(&which).unwrap();
        assert_eq!(value["_type"], "server");
        assert!(value.get("sub").is_none());
    }

    #[test]
    fn touch_type_deserializes_camel_case() {
        let t: TouchType = serde_json::from_str("\"subscriptionServer\"").unwrap();
        assert_eq!(t, TouchType::SubscriptionServer);
        let t: TouchType = serde_json::from_str("\"server\"").unwrap();
        assert_eq!(t, TouchType::Server);
    }

    #[test]
    fn touch_response_tolerates_missing_optional_fields() {
        let touch: TouchResponse =
            serde_json::from_str(r#"{"running":true,"touch":{"servers":[],"subscriptions":[]}}"#)
                .unwrap();
        assert!(touch.running);
        assert!(!touch.network_paused);
        assert!(touch.touch.connected_server.is_none());
    }

    #[test]
    fn envelope_parses_error_code() {
        let env: RawEnvelope = serde_json::from_str(
            r#"{"code":"FAIL","message":"busy","errorCode":"REQUEST_IN_PROGRESS"}"#,
        )
        .unwrap();
        assert!(!env.is_success());
        assert_eq!(env.error_code, "REQUEST_IN_PROGRESS");
        assert!(env.data.is_none());
    }

    #[test]
    fn version_response_uses_camel_case_aliases() {
        let v: VersionResponse = serde_json::from_str(
            r#"{"version":"2.2.6.7","coreVersion":"1.8.24","os":"linux","isRoot":true,"tunSupported":false,"lite":0}"#,
        )
        .unwrap();
        assert_eq!(v.version, "2.2.6.7");
        assert_eq!(v.core_version.as_deref(), Some("1.8.24"));
        assert!(v.is_root);
    }

    #[test]
    fn login_envelope_with_null_message_parses() {
        // Exact body returned by `POST /api/login` in the bug report.
        let text = r#"{"code":"SUCCESS","data":{"token":"eyJhbGciOiJIUzI1NiJ9.payload.sig"},"message":null}"#;
        let env: ApiEnvelope<LoginResponse> = serde_json::from_str(text).unwrap();
        assert!(env.is_success());
        assert!(env.error_code.is_empty());
        assert_eq!(env.data.unwrap().token, "eyJhbGciOiJIUzI1NiJ9.payload.sig");
    }

    #[test]
    fn envelope_tolerates_null_and_missing_optional_fields() {
        // `errorCode` absent, `message` null, `data` null.
        let env: RawEnvelope =
            serde_json::from_str(r#"{"code":"FAIL","message":null,"data":null}"#).unwrap();
        assert!(!env.is_success());
        assert!(env.message.is_empty());
        assert!(env.error_code.is_empty());
        assert!(env.data.is_none());

        // Every envelope field present but null.
        let env: RawEnvelope =
            serde_json::from_str(r#"{"code":null,"message":null,"errorCode":null,"data":null}"#)
                .unwrap();
        assert_eq!(env.code, "");
    }

    #[test]
    fn login_response_tolerates_null_token() {
        let env: ApiEnvelope<LoginResponse> =
            serde_json::from_str(r#"{"code":"SUCCESS","data":{"token":null},"message":null}"#)
                .unwrap();
        assert_eq!(env.data.unwrap().token, "");
    }

    #[test]
    fn outbound_response_unwraps_setting() {
        // Exact body of `GET /api/outbound?outbound=proxy`.
        let text = r#"{"code":"SUCCESS","data":{"setting":{"probeURL":"https://www.gstatic.com/generate_204","probeInterval":"60s","type":"leastping","selected":"hysteria2://70wia0n1cjmw6032@msk-nixadev.duckdns.org:8443?alpn=h3&obfs=salamander&obfs-password=j50iu5rd6n7ce16g&security=tls&sni="}},"message":null}"#;
        let env: ApiEnvelope<OutboundResponse> = serde_json::from_str(text).unwrap();
        assert!(env.is_success());
        let setting = env.data.unwrap().setting;
        assert_eq!(setting.probe_url, "https://www.gstatic.com/generate_204");
        assert_eq!(setting.probe_interval, "60s");
        assert_eq!(setting.type_, "leastping");
        assert!(
            setting
                .selected
                .as_deref()
                .unwrap()
                .starts_with("hysteria2://70wia0n1cjmw6032@msk-nixadev.duckdns.org:8443?")
        );
    }

    #[test]
    fn outbound_response_tolerates_missing_setting() {
        // `setting` absent or null must degrade to defaults, not fail.
        let env: ApiEnvelope<OutboundResponse> =
            serde_json::from_str(r#"{"code":"SUCCESS","data":{},"message":null}"#).unwrap();
        assert_eq!(env.data.unwrap().setting.type_, "");
        let env: ApiEnvelope<OutboundResponse> =
            serde_json::from_str(r#"{"code":"SUCCESS","data":{"setting":null}}"#).unwrap();
        assert!(env.data.unwrap().setting.selected.is_none());
    }
}
