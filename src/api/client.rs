//! Blocking HTTP client for the v2rayA daemon.
//!
//! Handles the transport concerns from the specification: proxy isolation,
//! the shared response envelope, transparent session refresh, retries while the
//! backend is busy and the `wait_connected` recovery dance after the socket
//! might have been dropped during a route switch.

use std::thread::sleep;
use std::time::{Duration, Instant};

use reqwest::Method;
use reqwest::blocking::{Client, RequestBuilder, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::api::models::{ApiEnvelope, LoginResponse};
use crate::error::{Error, Result};
use crate::secrets;

/// Backoff delays (ms) used when the backend reports `REQUEST_IN_PROGRESS`.
const BUSY_DELAYS_MS: [u64; 3] = [400, 800, 1600];
/// How long `wait_connected` polls before giving up.
const WAIT_CONNECTED_TIMEOUT: Duration = Duration::from_secs(15);
/// Polling interval for `wait_connected`.
const WAIT_CONNECTED_INTERVAL: Duration = Duration::from_millis(500);
/// Default per-request timeout.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// A blocking, deliberately single-threaded client for the v2rayA API.
pub struct V2aClient {
    http: Client,
    base_url: String,
    username: String,
    token: Option<String>,
}

impl V2aClient {
    /// Build a client for `base_url`, authenticating as `username`.
    ///
    /// The underlying reqwest client ignores `HTTP_PROXY`/`HTTPS_PROXY` so that
    /// controlling the daemon never loops back through the proxy it manages.
    pub fn new(base_url: &str, username: &str) -> Result<Self> {
        let http = Client::builder()
            .no_proxy()
            .timeout(REQUEST_TIMEOUT)
            .build()?;
        Ok(V2aClient {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            username: username.to_string(),
            token: None,
        })
    }

    /// Base URL the client talks to.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Username the client authenticates as.
    pub fn username(&self) -> &str {
        &self.username
    }

    /// Install a token previously read from [`crate::secrets`].
    pub fn set_token(&mut self, token: String) {
        self.token = Some(token);
    }

    /// Whether a token is currently available.
    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    // -----------------------------------------------------------------
    // Authentication
    // -----------------------------------------------------------------

    /// Authenticate with an explicit password and persist the issued token.
    ///
    /// Used by `v2actl login`, where the password has just been read from the
    /// user and is therefore not (yet) available from the secret store.
    pub fn login_with_password(&mut self, password: &str) -> Result<()> {
        let body = serde_json::json!({
            "username": self.username,
            "password": password,
        });
        let response = self
            .http
            .post(format!("{}/api/login", self.base_url))
            .json(&body)
            .send()?;

        let (status, text) = read_body(response)?;
        let envelope: ApiEnvelope<LoginResponse> = decode_envelope(status, &text)?;

        if !envelope.is_success() {
            return Err(api_error(&envelope));
        }
        let token = envelope
            .data
            .map(|d| d.token)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| Error::Other("login response did not contain a token".into()))?;

        if let Err(err) = secrets::store_token(&self.username, &token) {
            eprintln!("warning: could not persist token: {err}");
        }
        self.token = Some(token);
        Ok(())
    }

    /// Refresh the session transparently using the stored password.
    fn relogin(&mut self) -> Result<()> {
        let password = secrets::get_password(&self.username).ok_or(Error::NotLoggedIn)?;
        self.login_with_password(&password)
    }

    // -----------------------------------------------------------------
    // Transport
    // -----------------------------------------------------------------

    fn build(
        &self,
        method: &Method,
        path: &str,
        query: &[(String, String)],
        body: &Option<Value>,
    ) -> RequestBuilder {
        let mut request = self
            .http
            .request(method.clone(), format!("{}{}", self.base_url, path));
        if !query.is_empty() {
            request = request.query(query);
        }
        if let Some(token) = &self.token {
            request = request.header("Authorization", token);
        }
        request = request.header("Content-Type", "application/json");
        if let Some(body) = body {
            request = request.json(body);
        }
        request
    }

    /// Execute a request and deserialize the `data` field into `T`.
    pub(crate) fn request_typed<T: DeserializeOwned>(
        &mut self,
        method: Method,
        path: &str,
        query: Vec<(String, String)>,
        body: Option<Value>,
    ) -> Result<T> {
        let value = self.request_json(method, path, query, body)?;
        Ok(serde_json::from_value(value)?)
    }

    /// Execute a request and return the raw `data` field.
    ///
    /// Centralises the envelope handling: 401/`SESSION_INVALID` triggers a
    /// single transparent re-login, and `REQUEST_IN_PROGRESS` on GET requests
    /// is retried with exponential backoff.
    pub(crate) fn request_json(
        &mut self,
        method: Method,
        path: &str,
        query: Vec<(String, String)>,
        body: Option<Value>,
    ) -> Result<Value> {
        let mut relogged = false;
        let mut busy_retries = 0usize;

        loop {
            let response = self.build(&method, path, &query, &body).send()?;
            let (status, text) = read_body(response)?;

            if status == reqwest::StatusCode::UNAUTHORIZED {
                if relogged {
                    return Err(Error::Unauthorized);
                }
                self.relogin()?;
                relogged = true;
                continue;
            }

            let envelope: ApiEnvelope<Value> = decode_envelope(status, &text)?;

            if envelope.is_success() {
                return Ok(envelope.data.unwrap_or(Value::Null));
            }

            if envelope.error_code == "SESSION_INVALID" {
                if relogged {
                    return Err(Error::Unauthorized);
                }
                self.relogin()?;
                relogged = true;
                continue;
            }

            if envelope.error_code == "REQUEST_IN_PROGRESS"
                && method == Method::GET
                && busy_retries < BUSY_DELAYS_MS.len()
            {
                sleep(Duration::from_millis(BUSY_DELAYS_MS[busy_retries]));
                busy_retries += 1;
                continue;
            }

            return Err(api_error(&envelope));
        }
    }

    /// Execute a GET request whose response is `text/plain` (`/api/logger`).
    pub fn request_text(&mut self, path: &str, query: Vec<(String, String)>) -> Result<String> {
        let mut relogged = false;
        loop {
            let response = self.build(&Method::GET, path, &query, &None).send()?;
            let (status, text) = read_body(response)?;

            if status == reqwest::StatusCode::UNAUTHORIZED {
                if relogged {
                    return Err(Error::Unauthorized);
                }
                self.relogin()?;
                relogged = true;
                continue;
            }
            if !status.is_success() {
                return Err(unexpected(status, &text));
            }
            return Ok(text);
        }
    }

    // -----------------------------------------------------------------
    // Recovery
    // -----------------------------------------------------------------

    /// Poll `GET /api/touch` until the core runs and has a connected server.
    ///
    /// Called after a network error on `POST /api/v2ray` or
    /// `PUT /api/outboundConnections`, because the daemon may drop the socket
    /// while reconfiguring routes yet still succeed.
    pub fn wait_connected(&mut self) -> Result<()> {
        let started = Instant::now();
        loop {
            if let Ok(touch) = self.touch()
                && touch.running
                && touch
                    .touch
                    .connected_server
                    .as_ref()
                    .is_some_and(|servers| !servers.is_empty())
            {
                return Ok(());
            }
            if started.elapsed() >= WAIT_CONNECTED_TIMEOUT {
                return Err(Error::Other(
                    "timed out waiting for the core to connect".into(),
                ));
            }
            sleep(WAIT_CONNECTED_INTERVAL);
        }
    }
}

/// Read the body of a response together with its status code.
fn read_body(response: Response) -> Result<(reqwest::StatusCode, String)> {
    let status = response.status();
    let text = response.text()?;
    Ok((status, text))
}

/// Parse the shared `{code,message,errorCode,data}` envelope from raw JSON.
///
/// Single source of truth for envelope deserialization, used by both
/// [`V2aClient::login_with_password`] and [`V2aClient::request_json`], so the
/// tolerant `null` handling lives in one place.
fn decode_envelope<T: DeserializeOwned>(
    status: reqwest::StatusCode,
    text: &str,
) -> Result<ApiEnvelope<T>> {
    serde_json::from_str(text).map_err(|_| unexpected(status, text))
}

/// Build an error for a failed envelope.
fn api_error<T>(envelope: &ApiEnvelope<T>) -> Error {
    let code = if envelope.error_code.is_empty() {
        envelope.code.clone()
    } else {
        envelope.error_code.clone()
    };
    Error::Api {
        code,
        message: envelope.message.clone(),
    }
}

/// Build an error for a response that did not contain a valid envelope.
fn unexpected(status: reqwest::StatusCode, body: &str) -> Error {
    let snippet: String = body.chars().take(200).collect();
    Error::Other(format!("unexpected response (HTTP {status}): {snippet}"))
}

/// Serialize a value into a JSON string suitable for a URL-encoded query param.
pub(crate) fn json_param(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_strips_trailing_slash() {
        let client = V2aClient::new("http://localhost:2017/", "alice").unwrap();
        assert_eq!(client.base_url(), "http://localhost:2017");
    }

    #[test]
    fn json_param_encodes_whiches() {
        use crate::api::models::{TouchType, Which};
        let whiches = vec![Which::new(TouchType::Server, 1)];
        let encoded = json_param(&whiches).unwrap();
        assert_eq!(encoded, r#"[{"_type":"server","id":1}]"#);
    }

    #[test]
    fn decode_envelope_parses_login_body_with_null_message() {
        use crate::api::models::LoginResponse;
        let text = r#"{"code":"SUCCESS","data":{"token":"eyJ..."},"message":null}"#;
        let env: ApiEnvelope<LoginResponse> =
            decode_envelope(reqwest::StatusCode::OK, text).unwrap();
        assert!(env.is_success());
        assert_eq!(env.data.unwrap().token, "eyJ...");
    }
}
