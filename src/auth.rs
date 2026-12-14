//! Only Codex handles credentials. ChuteWire checks account metadata over stdio.
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

fn private_home() -> Result<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME").context("HOME is unset")?);
    ensure!(home.is_absolute(), "HOME must be absolute");
    let dir = home.join(".local/share/chutewire/codex");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let meta = dir.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.permissions().mode() & 0o077 == 0,
        "ChuteWire needs a private Codex directory (mode 0700)"
    );
    let dir = dir.canonicalize()?;
    for other in [
        Some(home.join(".codex")),
        env::var_os("CODEX_HOME").map(PathBuf::from),
    ]
    .into_iter()
    .flatten()
    {
        if let Ok(path) = other.canonicalize() {
            ensure!(
                dir != path,
                "ChuteWire and standalone Codex share a home. Refusing to continue."
            );
        }
    }
    Ok(dir)
}

pub fn isolated(home: &Path) -> Command {
    let mut cmd = Command::new("codex");
    for key in [
        "CODEX_API_KEY",
        "CODEX_ACCESS_TOKEN",
        "OPENAI_API_KEY",
        "OPENAI_BASE_URL",
        "OPENAI_IDENTITY_TOKEN_FILE",
        "OPENAI_FEDERATION_RULE_ID",
        "CODEX_SQLITE_HOME",
        "CODEX_THREAD_ID",
        "CODEX_SESSION_ID",
    ] {
        cmd.env_remove(key);
    }
    cmd.env("CODEX_HOME", home).args([
        "-c",
        r#"cli_auth_credentials_store="file""#,
        "-c",
        r#"forced_login_method="chatgpt""#,
    ]);
    cmd
}

pub fn command() -> Result<Command> {
    let home = private_home()?;
    let mut cmd = isolated(&home);
    // Don't load the calling project's config for login, logout or status.
    cmd.current_dir(home);
    Ok(cmd)
}

pub fn login() -> Result<()> {
    eprintln!("Choose the Business workspace in the Codex sign-in window.");
    ensure!(
        command()?.arg("login").status()?.success(),
        "ChuteWire sign-in failed"
    );
    crate::codex::business_workspace().map(drop)
}

pub fn logout() -> Result<()> {
    ensure!(
        command()?.arg("logout").status()?.success(),
        "ChuteWire sign-out failed"
    );
    Ok(())
}
