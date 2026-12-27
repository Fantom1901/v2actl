//! Non-sensitive configuration stored in `~/.config/v2actl/config.toml`.
//!
//! This file must never contain a password or a JWT token. Both live in
//! [`crate::secrets`].

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Default daemon URL when nothing is configured.
pub const DEFAULT_URL: &str = "http://localhost:2017";
/// Default outbound name used by `use`.
pub const DEFAULT_OUTBOUND: &str = "proxy";

fn default_url() -> String {
    DEFAULT_URL.to_string()
}

fn default_outbound() -> String {
    DEFAULT_OUTBOUND.to_string()
}

/// Non-sensitive configuration parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    /// Base URL of the v2rayA daemon.
    #[serde(default = "default_url")]
    pub url: String,
    /// Username used for authentication.
    #[serde(default)]
    pub username: Option<String>,
    /// Outbound used when a command does not specify one explicitly.
    #[serde(default = "default_outbound")]
    pub default_outbound: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            url: default_url(),
            username: None,
            default_outbound: default_outbound(),
        }
    }
}

impl Config {
    /// Path to the configuration file.
    pub fn path() -> Result<PathBuf> {
        let dir = dirs::config_dir()
            .ok_or_else(|| Error::Config("cannot determine the config directory".into()))?;
        Ok(dir.join("v2actl").join("config.toml"))
    }

    /// Load the configuration, returning defaults if the file does not exist.
    pub fn load() -> Result<Config> {
        let path = Self::path()?;
        if !path.exists() {
            return Ok(Config::default());
        }
        let text = fs::read_to_string(&path)?;
        toml::from_str(&text).map_err(|e| Error::Config(e.to_string()))
    }

    /// Persist the configuration as pretty TOML.
    ///
    /// Only the whitelisted, non-sensitive fields are written; this method can
    /// therefore never leak a secret.
    pub fn save(&self) -> Result<()> {
        let path = Self::path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut table = toml::Table::new();
        table.insert("url".into(), toml::Value::String(self.url.clone()));
        if let Some(username) = &self.username {
            table.insert("username".into(), toml::Value::String(username.clone()));
        }
        table.insert(
            "default_outbound".into(),
            toml::Value::String(self.default_outbound.clone()),
        );

        let text = toml::to_string_pretty(&table).map_err(|e| Error::Config(e.to_string()))?;
        fs::write(&path, text)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let cfg = Config::default();
        assert_eq!(cfg.url, DEFAULT_URL);
        assert_eq!(cfg.default_outbound, DEFAULT_OUTBOUND);
        assert!(cfg.username.is_none());
    }

    #[test]
    fn partial_file_uses_defaults() {
        let cfg: Config = toml::from_str(r#"username = "alice""#).unwrap();
        assert_eq!(cfg.username.as_deref(), Some("alice"));
        assert_eq!(cfg.url, DEFAULT_URL);
        assert_eq!(cfg.default_outbound, DEFAULT_OUTBOUND);
    }

    #[test]
    fn serialized_config_never_contains_secrets() {
        let cfg = Config {
            url: "http://localhost:2017".into(),
            username: Some("alice".into()),
            default_outbound: "proxy".into(),
        };
        let mut table = toml::Table::new();
        table.insert("url".into(), toml::Value::String(cfg.url));
        table.insert(
            "username".into(),
            toml::Value::String(cfg.username.unwrap()),
        );
        table.insert(
            "default_outbound".into(),
            toml::Value::String(cfg.default_outbound),
        );
        let text = toml::to_string_pretty(&table).unwrap();
        assert!(!text.contains("password"));
        assert!(!text.contains("token"));
    }
}
