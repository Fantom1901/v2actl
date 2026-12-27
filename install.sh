#!/usr/bin/env bash
#
# v2actl installer.
#
#   curl -fsSL https://raw.githubusercontent.com/Fantom1901/v2actl/main/install.sh | bash
#
# Environment variables:
#   V2ACTL_VERSION      Release tag to install, e.g. "v0.1.0" (the leading "v"
#                       is optional). Defaults to the latest GitHub release.
#   V2ACTL_INSTALL_DIR  Directory to install the binary into. Defaults to
#                       /usr/local/bin when running as root, else ~/.local/bin.

set -euo pipefail

REPO="Fantom1901/v2actl"
BIN="v2actl"

log() { printf '%s\n' "$*"; }
err() { printf 'error: %s\n' "$*" >&2; exit 1; }

# ---------------------------------------------------------------------------
# Download helpers (curl preferred, wget as fallback)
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
