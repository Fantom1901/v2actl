//! `logs` and `version` commands.

use std::io::Write;
use std::thread::sleep;
use std::time::Duration;

use serde_json::json;

use crate::cli::{LogsArgs, VersionArgs, client};
use crate::error::Result;

/// Polling interval while following logs.
const FOLLOW_INTERVAL: Duration = Duration::from_millis(500);

/// Read (and optionally follow) the core logs.
pub fn logs(args: LogsArgs) -> Result<()> {
    let mut client = client()?;
    let mut skip = 0usize;
    let stdout = std::io::stdout();

    loop {
        let chunk = client.logger(skip)?;
        if !chunk.is_empty() {
            skip += chunk.len();
            let mut lock = stdout.lock();
            lock.write_all(chunk.as_bytes())?;
            lock.flush()?;
        }
        if !args.follow {
            break;
        }
        sleep(FOLLOW_INTERVAL);
    }
    Ok(())
}

/// Show v2actl, daemon and core versions.
pub fn version(args: VersionArgs) -> Result<()> {
    let v2actl = env!("CARGO_PKG_VERSION");

    // The daemon may be unreachable or we may not be logged in; that should not
    // stop us from reporting the local CLI version.
    let mut daemon = None;
    if let Ok(mut client) = client()
        && let Ok(info) = client.version()
    {
        daemon = Some(info);
    }

    if args.json {
        let payload = json!({
            "v2actl": v2actl,
            "daemon": daemon.as_ref().map(|d| d.version.clone()),
            "core": daemon.as_ref().and_then(|d| d.core_version.clone()),
            "os": daemon.as_ref().map(|d| d.os.clone()),
            "isRoot": daemon.as_ref().map(|d| d.is_root),
            "tunSupported": daemon.as_ref().map(|d| d.tun_supported),
        });
        println!("{}", serde_json::to_string(&payload)?);
    } else {
        println!("v2actl {v2actl}");
        match &daemon {
            Some(info) => {
                println!("v2rayA {}", info.version);
                if let Some(core) = &info.core_version {
                    println!("core {core}");
                }
            }
            None => println!("v2rayA: unavailable"),
        }
    }
    Ok(())
}
