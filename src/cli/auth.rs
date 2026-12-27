//! `login` and `logout` commands.

use std::io::Write;

use crate::api::V2aClient;
use crate::cli::LoginArgs;
use crate::config::Config;
use crate::error::{Error, Result};
use crate::secrets;

/// Store configuration, credentials and a fresh token.
pub fn login(args: LoginArgs) -> Result<()> {
    let mut cfg = Config::load()?;
    if let Some(url) = args.url.clone() {
        cfg.url = url;
    }
    if let Some(user) = args.user.clone() {
        cfg.username = Some(user);
    }

    let username = match cfg.username.clone() {
        Some(username) => username,
        None => prompt_line("Username: ")?,
    };
    if username.is_empty() {
        return Err(Error::Arg("username must not be empty".into()));
    }
    cfg.username = Some(username.clone());

    let password = read_password(&args)?;

    // Persist the non-sensitive configuration first; the password then goes to
    // the secret store (best effort, since the Secret Service may be missing).
    cfg.save()?;
    if let Err(err) = secrets::store_password(&username, &password) {
        eprintln!("warning: could not store password in the Secret Service: {err}");
    }

    let mut client = V2aClient::new(&cfg.url, &username)?;
    client.login_with_password(&password)?;

    println!("Logged in to {} as {}.", cfg.url, username);
    Ok(())
}

/// Remove credentials, token and the fallback file.
pub fn logout() -> Result<()> {
    let cfg = Config::load()?;
    if let Some(username) = cfg.username {
        secrets::delete_password(&username)?;
        secrets::delete_token(&username)?;
        println!("Logged out {username}.");
    } else {
        println!("Nothing to log out.");
    }
    Ok(())
}

/// Read the password according to the requested source.
fn read_password(args: &LoginArgs) -> Result<String> {
    // 1. Explicit stdin.
    if args.password_stdin {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        return validate(password_trim(&line));
    }

    // 2. Environment variable (removed immediately after reading).
    if let Some(value) = std::env::var_os("V2ACTL_PASS") {
        // SAFETY: single-threaded at this point; no other thread reads the env.
        unsafe { std::env::remove_var("V2ACTL_PASS") };
        return validate(value.to_string_lossy().to_string());
    }

    // 3. Interactive prompt without echo.
    validate(rpassword::prompt_password("Password: ")?)
}

fn validate(password: String) -> Result<String> {
    if password.is_empty() {
        return Err(Error::Arg("password must not be empty".into()));
    }
    Ok(password)
}

fn password_trim(line: &str) -> String {
    line.trim_end_matches(['\n', '\r']).to_string()
}

fn prompt_line(prompt: &str) -> Result<String> {
    eprint!("{prompt}");
    std::io::stderr().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_trim_handles_crlf() {
        assert_eq!(password_trim("secret\r\n"), "secret");
        assert_eq!(password_trim("secret\n"), "secret");
    }

    #[test]
    fn validate_rejects_empty() {
        assert!(validate(String::new()).is_err());
        assert_eq!(validate("ok".into()).unwrap(), "ok");
    }
}
