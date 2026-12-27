//! `v2actl` — a fast, blocking CLI client and controller for the v2rayA daemon.
//!
//! The crate is split into a reusable SDK ([`api`], [`config`], [`secrets`],
//! [`error`]) and a thin CLI layer (`cli`). Everything below is also available
//! as a Rust library for embedding in other tools.

pub mod api;
pub mod config;
pub mod error;
pub mod secrets;

#[doc(hidden)]
pub mod cli;

pub use api::V2aClient;
pub use api::models;
pub use config::Config;
pub use error::{Error, Result};
