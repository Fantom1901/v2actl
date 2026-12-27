# v2actl

[![GitHub Release](https://img.shields.io/badge/release-v0.1.2-brightgreen)](https://github.com/Fantom1901/v2actl/releases)
[![CI](https://github.com/Fantom1901/v2actl/actions/workflows/ci.yml/badge.svg)](https://github.com/Fantom1901/v2actl/actions/workflows/ci.yml)
[![Release](https://github.com/Fantom1901/v2actl/actions/workflows/release.yml/badge.svg)](https://github.com/Fantom1901/v2actl/actions/workflows/release.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](https://github.com/Fantom1901/v2actl/blob/main/LICENSE)
![Platform](https://badgen.net/static/platform/linux%20x86_64%20%7C%20aarch64/blue)
![Rust](https://img.shields.io/badge/rust-edition%202024-orange?logo=rust&logoColor=white)

A fast, blocking CLI client and controller for the [v2rayA](https://v2raya.org)
daemon. It talks directly to v2rayA's internal HTTP/REST API and is designed for
terminal use, window-manager hotkeys, status bars and scripting.

```console
$ time v2actl toggle
v2rayA started.

real    0m0.001s
```

## Features

- **Instant cold start (~1 ms).** A synchronous `reqwest::blocking` stack with no
  heavy async runtime — ideal for hotkeys and status bars that are invoked
  repeatedly.
- **Safe secrets.** Passwords never touch `config.toml` or CLI flags. They are
  stored in the Freedesktop Secret Service (via the `keyring` crate); the JWT
  token falls back to a `0600` file in `$XDG_RUNTIME_DIR` (tmpfs) and then to a
  `0600` file in the cache directory for headless sessions.
- **Resilient sessions.** Transparent auto-relogin when the session expires, and
  automatic recovery when the daemon drops the socket during a route switch.
- **Proxy-safe.** The HTTP client ignores `HTTP(S)_PROXY`, so v2actl never
  tunnels through the proxy it manages.
- **Scriptable.** Every read command supports `--json` for status bars and
  automation, with strict exit codes and errors on `stderr`.

## Installation

### Quick install (recommended)

```sh
curl -fsSL https://raw.githubusercontent.com/Fantom1901/v2actl/main/install.sh | bash
```

The installer detects your architecture, downloads the matching release,
verifies its SHA-256 checksum and installs the binary to `~/.local/bin`
(or `/usr/local/bin` when run as root).

Useful environment variables:

| Variable | Description |
| --- | --- |
| `V2ACTL_VERSION` | Install a specific release, e.g. `V2ACTL_VERSION=v0.1.0`. Defaults to the latest release. |
| `V2ACTL_INSTALL_DIR` | Install into a custom directory, e.g. `V2ACTL_INSTALL_DIR=~/.local/bin`. |

```sh
# Pin a version and install elsewhere
V2ACTL_VERSION=v0.1.0 V2ACTL_INSTALL_DIR=~/.local/bin \
  bash -c "$(curl -fsSL https://raw.githubusercontent.com/Fantom1901/v2actl/main/install.sh)"
```

### Arch Linux (AUR / Chaotic-AUR)

A prebuilt binary package, `v2actl-bin`, is published to the
[AUR](https://aur.archlinux.org/packages/v2actl-bin) and built by
[Chaotic-AUR](https://aur.chaotic.cx/). On a system with the Chaotic-AUR
repository enabled, install it directly with `pacman`:

```sh
sudo pacman -S v2actl-bin
```

An AUR helper fetches it the same way (from Chaotic-AUR, or by building the
package from the AUR):

```sh
paru -S v2actl-bin
yay -S v2actl-bin
```

The `PKGBUILD` ships in this repository, so you can also build and install the
package locally:

```sh
cd packaging/arch
makepkg -si
```

### Build from source

```sh
cargo install --git https://github.com/Fantom1901/v2actl
```

Or from a local checkout:

```sh
git clone https://github.com/Fantom1901/v2actl
cd v2actl
cargo build --release
install -m755 target/release/v2actl ~/.local/bin/v2actl
```

Building requires a few system dependencies because of the keyring/DBus
integration:

| Distribution | Packages |
| --- | --- |
| Debian / Ubuntu | `pkg-config libdbus-1-dev` |
| Arch Linux | `dbus` |

```sh
sudo apt-get install -y pkg-config libdbus-1-dev   # Debian / Ubuntu
sudo pacman -S --needed dbus                        # Arch Linux
```

### Uninstallation

Remove the binary and stored credentials (the Secret Service entry and the
cached token in `$XDG_RUNTIME_DIR`) in one line:

```sh
curl -fsSL https://raw.githubusercontent.com/Fantom1901/v2actl/main/install.sh | bash -s -- --uninstall
```

Add `--purge` to also delete the configuration and cache
(`~/.config/v2actl`, `~/.cache/v2actl` and `$XDG_RUNTIME_DIR/v2actl`):

```sh
curl -fsSL https://raw.githubusercontent.com/Fantom1901/v2actl/main/install.sh | bash -s -- --uninstall --purge
```

The uninstaller runs `v2actl logout` first, then removes the binary from
`$V2ACTL_INSTALL_DIR`, `~/.local/bin`, `/usr/local/bin` and any location found via
`PATH` (asking for `sudo` only when a directory is not writable). When run from
an interactive terminal it asks for confirmation before removing anything; pass
`--yes`/`-y` to assume "yes" and skip the prompts.

## Usage

Run `v2actl` with no arguments to print the current status.

```console
$ v2actl --help
```

### `login`

Store the daemon URL, username and password, then authenticate. The password is
read without echo by default, or from stdin / the environment:

```sh
# Interactive (no echo)
v2actl login --url http://localhost:2017 --user alice

# Non-interactive: password from stdin
echo 'secret' | v2actl login --user alice --password-stdin

# Non-interactive: password from an environment variable
V2ACTL_PASS='secret' v2actl login --user alice

# Remove stored credentials and the cached token
v2actl logout
```

### Power

```sh
v2actl on        # start the core and transparent proxy (alias: start)
v2actl off       # stop them                              (alias: stop)
v2actl toggle    # flip the power state
```

### Status

```sh
v2actl status
v2actl status --json
```

```console
$ v2actl status
v2rayA: running
outbound: proxy
mode: manual
server: 1:2
name: Node B
address: b.example:443
protocol: ws
ping: 34ms
extra_count: 0
```

`--json` prints a single machine-readable object to stdout:

```json
{"running":true,"network_paused":false,"outbound":"proxy","mode":"manual","manual":true,"server":{"id":2,"sub":1,"name":"Node B","address":"b.example:443","net":"ws","ping":"34ms"},"extra_count":0}
```

`mode` is `manual` when a specific node is pinned, otherwise it is the balancer
type (`leastping`, `leastload`, `roundrobin`, `random`).

### Nodes

Nodes are addressed as `<sub_id>:<server_id>`, where the subscription id matches
the numbering shown by `v2actl list`.

```sh
v2actl list                  # alias: ls
v2actl list --sub 1          # only nodes of subscription 1
v2actl list --json
```

The text listing uses markers: `*` the active/pinned node, `~` another member of
the active group, and `+` a node assigned to the `extra` outbound.

```console
$ v2actl list
  0:9  Root Node  r.example:80  77ms
~ 1:1  Node A     a.example:443 12ms
* 1:2  Node B     b.example:443 34ms
```

Switch the active node:

```sh
v2actl use 1:2                  # switch to node 2 of subscription 1
v2actl use 1:2 --outbound extra # assign the node to another outbound first
v2actl use 1:2 --select-only    # only pin it inside its balancer group
```

Measure latency (TCP by default):

```sh
v2actl ping             # TCP latency for all nodes
v2actl ping --http      # HTTP latency
v2actl ping --sub 1     # only nodes of subscription 1
v2actl ping --json
```

### Subscriptions

```sh
v2actl sub list
v2actl sub update         # update every subscription
v2actl sub update 1       # update subscription 1
v2actl sub update 1 --bypass-proxy

v2actl import https://example.com/sub   # import a subscription URL or share link
v2actl sub import https://example.com/sub
```

### Logs and version

```sh
v2actl logs              # print the current core log
v2actl logs --follow     # stream new log lines (alias: -f)
v2actl version
v2actl version --json
```

## Integrations

### Hyprland

Bind a key to toggle the proxy:

```conf
# ~/.config/hypr/hyprland.conf
bind = $mainMod, V, exec, v2actl toggle
```

### Waybar / status bars

Use a custom module that parses `v2actl status --json` with `jq`:

```jsonc
// ~/.config/waybar/config.jsonc
"custom/v2raya": {
  "exec": "v2actl status --json | jq -c '{text: (if .running then \"󰒍 \" + (.server.name // \"on\") else \"󰒎 off\" end), class: (if .running then \"active\" else \"inactive\" end), tooltip: \"mode: \\(.mode)\\noutbound: \\(.outbound)\"}'",
  "return-type": "json",
  "interval": 5,
  "on-click": "v2actl toggle"
}
```

```css
/* ~/.config/waybar/style.css */
#custom-v2raya.active   { color: #8ec07c; }
#custom-v2raya.inactive { color: #fb4934; }
```

### Interactive node picker with fzf

```sh
v2actl list --json \
  | jq -r '.[] | "\(.sub):\(.id)\t\(.name)\t\(.address)\t\(.ping)"' \
  | fzf --prompt='node> ' \
  | cut -f1 \
  | xargs -r v2actl use
```

## Configuration & Security

Non-sensitive parameters live in `~/.config/v2actl/config.toml`:

```toml
url = "http://localhost:2017"
username = "alice"
default_outbound = "proxy"
```

Credentials and tokens are resolved in the following order, and the config file
never contains a secret:

1. **Password** — Freedesktop Secret Service only (via the `keyring` crate). If
   the service is unavailable, v2actl warns and the password is not stored.
2. **Token** — Freedesktop Secret Service first.
3. **Token fallback** — `$XDG_RUNTIME_DIR/v2actl/token` (tmpfs), then
   `~/.cache/v2actl/token`. The file is written atomically with `0600`
   permissions inside a `0700` directory, and is only trusted when it is owned
   by the current user with no group/other permissions.

Because tokens are refreshed automatically, headless sessions can reuse the
fallback file until the token expires.

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | API, network, configuration or secret-storage error |
| `2` | Invalid command line arguments |

## License

Licensed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE).
