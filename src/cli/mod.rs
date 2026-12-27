//! Command line interface: argument parsing, dispatch and shared helpers.

pub mod auth;
pub mod logs;
pub mod nodes;
pub mod power;
pub mod subs;

use clap::{Parser, Subcommand};

use crate::api::V2aClient;
use crate::config::Config;
use crate::error::{Error, Result};
use crate::secrets;

/// Fast CLI client and controller for the v2rayA daemon.
#[derive(Debug, Parser)]
#[command(
    name = "v2actl",
    version,
    about = "CLI client and controller for v2rayA",
    disable_help_subcommand = true
)]
pub struct Cli {
    /// Subcommand to run. Defaults to `status` when omitted.
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Available subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Store the daemon URL, username and password, then log in.
    Login(LoginArgs),
    /// Remove stored credentials and the cached token.
    Logout,
    /// Turn the core and transparent proxy on.
    #[command(alias = "start")]
    On,
    /// Turn the core and transparent proxy off.
    #[command(alias = "stop")]
    Off,
    /// Toggle the power state.
    Toggle,
    /// Show the current status (default command).
    Status(StatusArgs),
    /// List nodes as `<sub_id>:<server_id>`.
    #[command(alias = "ls")]
    List(ListArgs),
    /// Switch the active node.
    Use(UseArgs),
    /// Measure TCP or HTTP latency of nodes.
    Ping(PingArgs),
    /// Manage subscriptions.
    #[command(subcommand)]
    Sub(SubCommand),
    /// Read or stream core logs.
    Logs(LogsArgs),
    /// Show v2actl, daemon and core versions.
    Version(VersionArgs),
}

/// `v2actl sub` subcommands.
#[derive(Debug, Subcommand)]
pub enum SubCommand {
    /// List subscriptions.
    List(SubListArgs),
    /// Update one or all subscriptions.
    Update(SubUpdateArgs),
    /// Import a subscription URL or a share link.
    Import(SubImportArgs),
}

/// Arguments of `login`.
#[derive(Debug, clap::Args)]
pub struct LoginArgs {
    /// Daemon base URL, e.g. `http://localhost:2017`.
    #[arg(long)]
    pub url: Option<String>,
    /// Username.
    #[arg(long)]
    pub user: Option<String>,
    /// Read the password from stdin instead of prompting.
    #[arg(long)]
    pub password_stdin: bool,
}

/// Arguments of `status`.
#[derive(Debug, clap::Args)]
pub struct StatusArgs {
    /// Emit machine-readable JSON.
    #[arg(short, long)]
    pub json: bool,
}

/// Arguments of `list`.
#[derive(Debug, clap::Args)]
pub struct ListArgs {
    /// Show only nodes of this subscription id.
    #[arg(long)]
    pub sub: Option<i64>,
    /// Emit machine-readable JSON.
    #[arg(short, long)]
    pub json: bool,
}

/// Arguments of `use`.
#[derive(Debug, clap::Args)]
pub struct UseArgs {
    /// Target node: `<sub_id>:<server_id>` or `<server_id>`.
    pub target: String,
    /// Outbound to assign the node to.
    #[arg(long)]
    pub outbound: Option<String>,
    /// Only pin the node inside its balancer group, without reassigning it.
    #[arg(long)]
    pub select_only: bool,
}

/// Arguments of `ping`.
#[derive(Debug, clap::Args)]
pub struct PingArgs {
    /// Use HTTP latency instead of TCP latency.
    #[arg(long)]
    pub http: bool,
    /// Measure only nodes of this subscription id.
    #[arg(long)]
    pub sub: Option<i64>,
    /// Emit machine-readable JSON.
    #[arg(short, long)]
    pub json: bool,
}

/// Arguments of `sub list`.
#[derive(Debug, clap::Args)]
pub struct SubListArgs {
    /// Emit machine-readable JSON.
    #[arg(short, long)]
    pub json: bool,
}

/// Arguments of `sub update`.
#[derive(Debug, clap::Args)]
pub struct SubUpdateArgs {
    /// Subscription id. When omitted, update every subscription.
    pub id: Option<i64>,
    /// Download through the proxy instead of directly.
    #[arg(long)]
    pub bypass_proxy: bool,
}

/// Arguments of `sub import`.
#[derive(Debug, clap::Args)]
pub struct SubImportArgs {
    /// Subscription URL or share link.
    pub url: String,
    /// Download through the proxy instead of directly.
    #[arg(long)]
    pub bypass_proxy: bool,
}

/// Arguments of `logs`.
#[derive(Debug, clap::Args)]
pub struct LogsArgs {
    /// Keep streaming new log lines.
    #[arg(short = 'f', long)]
    pub follow: bool,
}

/// Arguments of `version`.
#[derive(Debug, clap::Args)]
pub struct VersionArgs {
    /// Emit machine-readable JSON.
    #[arg(short, long)]
    pub json: bool,
}

/// Parse arguments and run the selected command.
pub fn run(cli: Cli) -> Result<()> {
    match cli
        .command
        .unwrap_or(Command::Status(StatusArgs { json: false }))
    {
        Command::Login(args) => auth::login(args),
        Command::Logout => auth::logout(),
        Command::On => power::on(),
        Command::Off => power::off(),
        Command::Toggle => power::toggle(),
        Command::Status(args) => power::status(args),
        Command::List(args) => nodes::list(args),
        Command::Use(args) => nodes::use_node(args),
        Command::Ping(args) => nodes::ping(args),
        Command::Sub(sub) => match sub {
            SubCommand::List(args) => subs::list(args),
            SubCommand::Update(args) => subs::update(args),
            SubCommand::Import(args) => subs::import(args),
        },
        Command::Logs(args) => logs::logs(args),
        Command::Version(args) => logs::version(args),
    }
}

/// Build an authenticated client from the stored configuration and token.
pub(crate) fn client() -> Result<V2aClient> {
    let cfg = Config::load()?;
    let username = cfg.username.clone().ok_or(Error::NotLoggedIn)?;
    let mut client = V2aClient::new(&cfg.url, &username)?;
    if let Some(token) = secrets::get_token(&username) {
        client.set_token(token);
    }
    Ok(client)
}

/// The outbound to use when a command does not specify one explicitly.
pub(crate) fn default_outbound() -> String {
    Config::load()
        .map(|cfg| cfg.default_outbound)
        .unwrap_or_else(|_| crate::config::DEFAULT_OUTBOUND.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_subcommand_defaults_to_status() {
        let cli = Cli::try_parse_from(["v2actl"]).unwrap();
        assert!(cli.command.is_none());
    }

    #[test]
    fn aliases_resolve() {
        assert!(matches!(
            Cli::try_parse_from(["v2actl", "start"]).unwrap().command,
            Some(Command::On)
        ));
        assert!(matches!(
            Cli::try_parse_from(["v2actl", "stop"]).unwrap().command,
            Some(Command::Off)
        ));
        assert!(matches!(
            Cli::try_parse_from(["v2actl", "ls"]).unwrap().command,
            Some(Command::List(_))
        ));
    }

    #[test]
    fn json_flag_parses() {
        let cli = Cli::try_parse_from(["v2actl", "status", "--json"]).unwrap();
        match cli.command {
            Some(Command::Status(args)) => assert!(args.json),
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn sub_update_id_is_optional() {
        let cli = Cli::try_parse_from(["v2actl", "sub", "update"]).unwrap();
        match cli.command {
            Some(Command::Sub(SubCommand::Update(args))) => assert!(args.id.is_none()),
            other => panic!("unexpected command: {other:?}"),
        }
    }
}
