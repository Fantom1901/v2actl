//! Entry point: parse arguments, dispatch, and map errors to exit codes.

use clap::Parser;

use v2actl::cli::{self, Cli};

fn main() {
    let cli = Cli::parse();
    if let Err(err) = cli::run(cli) {
        eprintln!("error: {err}");
        std::process::exit(err.exit_code());
    }
}
