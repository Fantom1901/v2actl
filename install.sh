#!/usr/bin/env bash
#
# v2actl installer and uninstaller.
#
# Install:
#   curl -fsSL https://raw.githubusercontent.com/Fantom1901/v2actl/main/install.sh | bash
#
# Uninstall:
#   curl -fsSL https://raw.githubusercontent.com/Fantom1901/v2actl/main/install.sh | bash -s -- --uninstall
#
# Environment variables:
#   V2ACTL_VERSION      Release tag to install, e.g. "v0.1.0" (the leading "v"
#                       is optional). Defaults to the latest GitHub release.
#   V2ACTL_INSTALL_DIR  Directory to install the binary into. Defaults to
#                       /usr/local/bin when running as root, else ~/.local/bin.
#
# Options:
#   -u, --uninstall     Remove the installed binary and stored credentials.
#   -y, --yes           Assume "yes"; with --uninstall this also purges data.
#       --purge         With --uninstall, also remove configuration and cache.
#   -h, --help          Show this help and exit.

set -euo pipefail

REPO="Fantom1901/v2actl"
BIN="v2actl"

log() { printf '%s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
err() { printf 'error: %s\n' "$*" >&2; exit 1; }

usage() {
    cat <<EOF
v2actl installer / uninstaller

Usage:
  $BIN-install.sh [--uninstall] [--purge] [--yes]

Options:
  -u, --uninstall   Remove the installed binary and stored credentials.
      --purge       Also remove configuration and cache (implies --yes).
  -y, --yes         Do not ask for confirmation; also purges config and cache.
  -h, --help        Show this help.

Environment:
  V2ACTL_VERSION      Version to install (default: latest release).
  V2ACTL_INSTALL_DIR  Install directory (default: ~/.local/bin, or /usr/local/bin as root).
EOF
}

# ---------------------------------------------------------------------------
# Argument parsing
# ---------------------------------------------------------------------------
mode="install"
purge=0
assume_yes=0

for arg in "$@"; do
    case "$arg" in
        -u | --uninstall) mode="uninstall" ;;
        --purge | -y | --yes)
            purge=1
            assume_yes=1
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *) err "unknown argument: $arg (see --help)" ;;
    esac
done

# A piped invocation (curl | bash) has no terminal to prompt on; the explicit
# request is treated as consent so the documented one-liners work unattended.
if [ ! -t 0 ]; then
    assume_yes=1
fi

# ---------------------------------------------------------------------------
# Uninstall
# ---------------------------------------------------------------------------
if [ "$mode" = "uninstall" ]; then
    # Candidate locations of an installed binary, in resolution order.
    uninstall_candidates() {
        if [ -n "${V2ACTL_INSTALL_DIR:-}" ]; then
            printf '%s\n' "$V2ACTL_INSTALL_DIR/$BIN"
        fi
        if [ -n "${HOME:-}" ]; then
            printf '%s\n' "$HOME/.local/bin/$BIN"
        fi
        printf '%s\n' "/usr/local/bin/$BIN"
        command -v "$BIN" 2>/dev/null || true
    }

    # Remove a file, escalating to sudo when the directory is not writable.
    remove_path() {
        local path="$1"
        if rm -f "$path" 2>/dev/null; then
            log "Removed $path"
            return 0
        fi
        if command -v sudo >/dev/null 2>&1; then
            log "Removing $path (requires root)..."
            if sudo rm -f "$path"; then
                log "Removed $path"
                return 0
            fi
        fi
        warn "could not remove $path; retry with sudo"
        return 1
    }

    # Best-effort credential cleanup: `v2actl logout` clears the Secret Service
    # entry and the cached token in $XDG_RUNTIME_DIR.
    logout_v2actl() {
        local path
        while IFS= read -r path; do
            [ -n "$path" ] || continue
            [ -x "$path" ] || continue
            log "Clearing stored credentials: $path logout"
            if "$path" logout; then
                log "Stored credentials cleared."
                return 0
            fi
            warn "could not clear stored credentials with $path"
        done < <(uninstall_candidates)
        warn "no $BIN binary found; skipping credential cleanup"
        return 0
    }

    # Remove every candidate binary that actually exists.
    remove_binaries() {
        local removed=0 path
        while IFS= read -r path; do
            [ -n "$path" ] || continue
            if [ -e "$path" ] || [ -L "$path" ]; then
                if remove_path "$path"; then
                    removed=1
                fi
            fi
        done < <(uninstall_candidates | awk '!seen[$0]++')
        [ "$removed" -eq 1 ] || warn "no installed $BIN binary was found"
        return 0
    }

    # Recursively delete a directory, escalating to sudo when needed.
    purge_dir() {
        local dir="$1"
        [ -d "$dir" ] || return 0
        if rm -rf "$dir" 2>/dev/null; then
            log "Removed $dir"
            return 0
        fi
        if command -v sudo >/dev/null 2>&1 && sudo rm -rf "$dir"; then
            log "Removed $dir"
            return 0
        fi
        warn "could not remove $dir; retry with sudo"
        return 0
    }

    purge_data() {
        if [ -n "${HOME:-}" ]; then
            # The app resolves these paths via the `dirs` crate, which honors
            # XDG_CONFIG_HOME / XDG_CACHE_HOME; also cover the literal defaults.
            purge_dir "${XDG_CONFIG_HOME:-$HOME/.config}/v2actl"
            purge_dir "$HOME/.config/v2actl"
            purge_dir "${XDG_CACHE_HOME:-$HOME/.cache}/v2actl"
            purge_dir "$HOME/.cache/v2actl"
        else
            warn "HOME is not set; skipping config and cache cleanup"
        fi
        if [ -n "${XDG_RUNTIME_DIR:-}" ]; then
            purge_dir "$XDG_RUNTIME_DIR/v2actl"
        fi
    }

    # Confirm before touching the system, unless told not to.
    if [ "$assume_yes" -eq 0 ]; then
        printf 'Remove %s and its stored credentials? [y/N] ' "$BIN" >&2
        reply=""
        if ! read -r reply || ! { [ "$reply" = "y" ] || [ "$reply" = "Y" ] \
            || [ "$reply" = "yes" ] || [ "$reply" = "YES" ]; }; then
            log "Aborted."
            exit 0
        fi
    fi

    logout_v2actl
    remove_binaries

    if [ "$purge" -eq 0 ] && [ -t 0 ]; then
        printf 'Also remove configuration and cached data? [y/N] ' >&2
        reply=""
        if read -r reply && { [ "$reply" = "y" ] || [ "$reply" = "Y" ] \
            || [ "$reply" = "yes" ] || [ "$reply" = "YES" ]; }; then
            purge=1
        fi
    fi

    if [ "$purge" -eq 1 ]; then
        purge_data
    else
        log "Kept configuration and cached data (use --purge to remove them)."
    fi

    log "Uninstall complete."
    exit 0
fi

# ---------------------------------------------------------------------------
# Install — download helpers (curl preferred, wget as fallback)
# ---------------------------------------------------------------------------
if command -v curl >/dev/null 2>&1; then
    fetch() { curl -fsSL "$1"; }
    fetch_to() { curl -fsSL -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
    fetch() { wget -qO- "$1"; }
    fetch_to() { wget -qO "$2" "$1"; }
else
    err "neither curl nor wget is available; install one of them and retry"
fi

command -v tar >/dev/null 2>&1 || err "tar is required but not installed"
command -v sha256sum >/dev/null 2>&1 || err "sha256sum is required but not installed"

# ---------------------------------------------------------------------------
# Detect the platform
# ---------------------------------------------------------------------------
os="$(uname -s)"
machine="$(uname -m)"

[ "$os" = "Linux" ] || err "unsupported operating system: $os (only Linux is supported)"

case "$machine" in
    x86_64 | amd64) target="x86_64-unknown-linux-gnu" ;;
    aarch64 | arm64) target="aarch64-unknown-linux-gnu" ;;
    *) err "unsupported architecture: $machine (supported: x86_64, aarch64)" ;;
esac

# ---------------------------------------------------------------------------
# Resolve the release version
# ---------------------------------------------------------------------------
version="${V2ACTL_VERSION:-}"
if [ -n "$version" ]; then
    case "$version" in
        v*) ;;
        *) version="v$version" ;;
    esac
else
    log "Resolving the latest release of $REPO..."
    api_url="https://api.github.com/repos/$REPO/releases/latest"
    if ! response="$(fetch "$api_url" 2>/dev/null)"; then
        err "failed to query the GitHub API (network error or rate limit); set V2ACTL_VERSION to install a specific version"
    fi
    version="$(printf '%s' "$response" \
        | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' \
        | head -n 1)"
    [ -n "$version" ] || err "could not determine the latest version; set V2ACTL_VERSION to install a specific version"
fi

# ---------------------------------------------------------------------------
# Pick the install directory
# ---------------------------------------------------------------------------
if [ -n "${V2ACTL_INSTALL_DIR:-}" ]; then
    install_dir="$V2ACTL_INSTALL_DIR"
elif [ "$(id -u)" -eq 0 ]; then
    install_dir="/usr/local/bin"
else
    [ -n "${HOME:-}" ] || err "HOME is not set; set V2ACTL_INSTALL_DIR to choose an install directory"
    install_dir="$HOME/.local/bin"
fi

archive="$BIN-$version-$target.tar.gz"
checksum="$archive.sha256"
base_url="https://github.com/$REPO/releases/download/$version"

# ---------------------------------------------------------------------------
# Download into a temporary directory and verify the checksum
# ---------------------------------------------------------------------------
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

log "Downloading $archive..."
fetch_to "$base_url/$archive" "$tmp/$archive" \
    || err "failed to download $base_url/$archive"
fetch_to "$base_url/$checksum" "$tmp/$checksum" \
    || err "failed to download $base_url/$checksum"

log "Verifying checksum..."
if ! (cd "$tmp" && sha256sum -c "$checksum" >/dev/null 2>&1); then
    err "checksum verification failed for $archive"
fi

tar -xzf "$tmp/$archive" -C "$tmp" || err "failed to extract $archive"
[ -f "$tmp/$BIN" ] || err "the archive did not contain the $BIN binary"

# ---------------------------------------------------------------------------
# Install the binary
# ---------------------------------------------------------------------------
mkdir -p "$install_dir" || err "cannot create install directory: $install_dir"
if command -v install >/dev/null 2>&1; then
    install -m 0755 "$tmp/$BIN" "$install_dir/$BIN"
else
    cp "$tmp/$BIN" "$install_dir/$BIN"
    chmod 0755 "$install_dir/$BIN"
fi

log "Installed $BIN $version to $install_dir/$BIN"

# ---------------------------------------------------------------------------
# Suggest a PATH change when the install directory is not on it
# ---------------------------------------------------------------------------
case ":$PATH:" in
    *":$install_dir:"*) ;;
    *)
        cat <<EOF

$install_dir is not in your PATH. Add it permanently with:

  # zsh
  echo 'export PATH="$install_dir:\$PATH"' >> ~/.zshrc && source ~/.zshrc

  # bash
  echo 'export PATH="$install_dir:\$PATH"' >> ~/.bashrc && source ~/.bashrc

Then run:  $BIN version
EOF
        ;;
esac
