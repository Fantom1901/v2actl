# v2actl

A fast, blocking CLI client and controller for the [v2rayA](https://v2raya.org)
daemon. It talks to the internal HTTP/REST API, starts in under a millisecond and
is designed for terminal use, window-manager hotkeys (Hyprland), status bars
(Caelestia/Waybar/QuickShell) and scripting via machine-readable JSON.

## Highlights

- **Fast cold start:** synchronous `reqwest::blocking` stack, no async runtime.
- **Proxy-safe:** the HTTP client ignores `HTTP(S)_PROXY`, so it never tunnels
  through the proxy it manages.
- **Resilient:** transparent session refresh on `401`/`SESSION_INVALID`,
  exponential backoff on `REQUEST_IN_PROGRESS`, and `wait_connected` recovery
  after the daemon drops the socket while switching routes.
- **Safe secrets:** passwords live only in the Freedesktop Secret Service; the
  JWT token falls back to a `0600` file in `$XDG_RUNTIME_DIR` for headless use.
  `config.toml` never contains a secret.

## Installation

```sh
cargo build --release
install -m755 target/release/v2actl ~/.local/bin/v2actl
```

## Usage

```sh
# Authenticate (password is read without echo, from stdin, or V2ACTL_PASS)
v2actl login --url http://localhost:2017 --user alice
echo 'secret' | v2actl login --user alice --password-stdin

# Power
v2actl on          # alias: start
v2actl off         # alias: stop
v2actl toggle
v2actl status --json

# Nodes
v2actl list --json                 # alias: ls
v2actl use 1:2                     # switch node 2 of subscription 1
v2actl use 1:2 --select-only       # pin inside a balancer group
v2actl ping --http --json

# Subscriptions
v2actl sub list
v2actl sub update 1 --bypass-proxy
v2actl import https://example.com/sub
v2actl sub import https://example.com/sub

# Logs and versions
v2actl logs --follow
v2actl version --json

# Session
v2actl logout
```

Every read command supports `--json`. Errors go to `stderr`; exit codes are
`0` (success), `1` (API/network/config error) and `2` (bad arguments).

## Configuration

`~/.config/v2actl/config.toml` holds only non-sensitive parameters:

```toml
url = "http://localhost:2017"
username = "alice"
default_outbound = "proxy"
```

## Library

The protocol layer is reusable:

```rust
use v2actl::{Config, V2aClient};

let cfg = Config::load()?;
let mut client = V2aClient::new(&cfg.url, "alice")?;
client.set_token(/* token from secrets */);
println!("{:?}", client.touch()?.running);
```

## License

GNU General Public License v3.0 — see [LICENSE](LICENSE).
