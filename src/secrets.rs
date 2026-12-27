//! Secure storage for credentials and JWT tokens.
//!
//! Resolution order for a token:
//! 1. Freedesktop Secret Service via the `keyring` crate.
//! 2. `$XDG_RUNTIME_DIR/v2actl/token` (tmpfs, for headless/SSH sessions).
//! 3. `~/.cache/v2actl/token`.
//!
//! Passwords are only ever kept in the Secret Service. The fallback files
//! therefore only hold a token, which is enough for headless re-use within a
//! session; when the token expires the user must log in again.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

use keyring::Entry;

use crate::error::{Error, Result};

/// Keyring service name.
const SERVICE: &str = "v2actl";

fn password_key(username: &str) -> String {
    format!("password:{username}")
}

fn token_key(username: &str) -> String {
    format!("token:{username}")
}

fn entry(key: &str) -> Result<Entry> {
    Entry::new(SERVICE, key).map_err(|e| Error::Secret(e.to_string()))
}

// ---------------------------------------------------------------------------
// Password (Secret Service only)
// ---------------------------------------------------------------------------

/// Store a password in the Secret Service. Best effort on headless systems.
pub fn store_password(username: &str, password: &str) -> Result<()> {
    entry(&password_key(username))?
        .set_password(password)
        .map_err(|e| Error::Secret(e.to_string()))
}

/// Retrieve a stored password, or `None` when unavailable.
pub fn get_password(username: &str) -> Option<String> {
    entry(&password_key(username))
        .and_then(|e| e.get_password().map_err(|e| Error::Secret(e.to_string())))
        .ok()
}

/// Remove a stored password. Missing entries are ignored.
pub fn delete_password(username: &str) -> Result<()> {
    if let Ok(entry) = entry(&password_key(username)) {
        let _ = entry.delete_credential();
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Token (Secret Service, then fallback file)
// ---------------------------------------------------------------------------

/// Store a JWT token, preferring the Secret Service.
pub fn store_token(username: &str, token: &str) -> Result<()> {
    if let Ok(entry) = entry(&token_key(username))
        && entry.set_password(token).is_ok()
    {
        return Ok(());
    }
    write_token_file(username, token)
}

/// Retrieve a stored JWT token, or `None` when unavailable.
pub fn get_token(username: &str) -> Option<String> {
    if let Ok(entry) = entry(&token_key(username))
        && let Ok(token) = entry.get_password()
    {
        return Some(token);
    }
    read_token_file()
        .filter(|(owner, _)| owner == username)
        .map(|(_, t)| t)
}

/// Remove the token from both the Secret Service and the fallback file.
pub fn delete_token(username: &str) -> Result<()> {
    if let Ok(entry) = entry(&token_key(username)) {
        let _ = entry.delete_credential();
    }
    if let Some(path) = token_file_path()
        && path.exists()
    {
        fs::remove_file(path)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Fallback file storage
// ---------------------------------------------------------------------------

/// Absolute path of the fallback token file, if one can be determined.
fn token_file_path() -> Option<PathBuf> {
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        return Some(PathBuf::from(runtime).join("v2actl").join("token"));
    }
    dirs::cache_dir().map(|dir| dir.join("v2actl").join("token"))
}

/// Atomically write `username\n token` with 0600 permissions into a 0700 dir.
fn write_token_file(username: &str, token: &str) -> Result<()> {
    let path = token_file_path()
        .ok_or_else(|| Error::Secret("cannot determine fallback token path".into()))?;
    let dir = path
        .parent()
        .ok_or_else(|| Error::Secret("invalid fallback token path".into()))?;

    let mut builder = DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder.create(dir)?;
    // Tighten permissions in case the directory already existed.
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));

    let tmp = dir.join(format!("token.tmp.{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(username.as_bytes())?;
    file.write_all(b"\n")?;
    file.write_all(token.as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    drop(file);

    fs::rename(&tmp, &path)?;
    Ok(())
}

/// Read the fallback token file after validating ownership and permissions.
fn read_token_file() -> Option<(String, String)> {
    let path = token_file_path()?;
    // `symlink_metadata` avoids following a symlink that an attacker could
    // have planted in the fallback directory.
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    // SAFETY: geteuid never fails and has no side effects.
    let euid = unsafe { libc::geteuid() };
    if meta.uid() != euid {
        return None;
    }
    if meta.mode() & 0o077 != 0 {
        return None;
    }

    let mut file = File::open(&path).ok()?;
    let mut contents = String::new();
    file.read_to_string(&mut contents).ok()?;

    let mut lines = contents.lines();
    let owner = lines.next()?.trim().to_string();
    let token = lines.next()?.trim().to_string();
    if owner.is_empty() || token.is_empty() {
        return None;
    }
    Some((owner, token))
}

/// Exposed for tests: temporarily redirect the fallback directory.
#[cfg(test)]
pub(crate) fn write_token_file_at(
    dir: &std::path::Path,
    username: &str,
    token: &str,
) -> Result<PathBuf> {
    let path = dir.join("token");
    let mut builder = DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder.create(dir)?;
    let tmp = dir.join(format!("token.tmp.{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(format!("{username}\n{token}\n").as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_file_roundtrip() {
        let base = std::env::temp_dir().join(format!("v2actl-test-{}", std::process::id()));
        let path = write_token_file_at(&base, "alice", "jwt-token").unwrap();

        let meta = fs::symlink_metadata(&path).unwrap();
        assert_eq!(meta.mode() & 0o777, 0o600, "file must be 0600");

        let contents = fs::read_to_string(&path).unwrap();
        let mut lines = contents.lines();
        assert_eq!(lines.next(), Some("alice"));
        assert_eq!(lines.next(), Some("jwt-token"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn password_roundtrip_keyring_is_best_effort() {
        // Only asserts that the API does not panic when the keyring is absent.
        let user = format!("test-user-{}", std::process::id());
        let _ = store_password(&user, "secret");
        let _ = get_password(&user);
        let _ = delete_password(&user);
        let _ = store_token(&user, "tok");
        let _ = get_token(&user);
        let _ = delete_token(&user);
    }
}
