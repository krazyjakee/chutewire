use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::{Command, Output},
};

fn setup() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let cli = home.path().join("codex");
    fs::write(&cli, r#"#!/bin/sh
set -eu
[ "$CODEX_HOME" = "$HOME/.local/share/chutewire/codex" ]
[ "$PWD" = "$CODEX_HOME" ]
[ -z "${CODEX_API_KEY-}${OPENAI_API_KEY-}${CODEX_ACCESS_TOKEN-}${CODEX_SQLITE_HOME-}" ]
[ "$2" = 'cli_auth_credentials_store="file"' ]
[ "$4" = 'forced_login_method="chatgpt"' ]
case "$*" in
  *" login") echo login > "$HOME/action" ;;
  *" logout") echo logout > "$HOME/action" ;;
  *" app-server --listen stdio://")
    while read -r request; do
      case "$request" in
        *'"method":"initialize"'*) echo '{"id":1,"result":{}}' ;;
        *'"method":"initialized"'*) ;;
        *'"method":"account/read"'*) printf '{"id":2,"result":%s}\n' "$ACCOUNT" ;;
        *'"method":"mcpServerStatus/list"'*)
          echo discovery > "$HOME/discovery"
          echo '{"id":3,"result":{"data":[{"name":"chutewire","tools":{"status":{},"preview":{}}}]}}' ;;
        *) exit 2 ;;
      esac
    done ;;
  *) exit 3 ;;
esac
"#).unwrap();
    fs::set_permissions(cli, fs::Permissions::from_mode(0o700)).unwrap();
    home
}

fn run(home: &Path, args: &[&str], account: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_chutewire"))
        .args(args)
        .env("HOME", home)
        .env("PATH", home)
        .env("CODEX_HOME", home.join(".codex"))
        .env("CODEX_SQLITE_HOME", home.join("personal"))
        .env("OPENAI_API_KEY", "test-only")
        .env("CODEX_API_KEY", "test-only")
        .env("CODEX_ACCESS_TOKEN", "test-only")
        .env("ACCOUNT", account)
        .env_remove("DISPLAY")
        .output()
        .unwrap()
}

#[test]
fn business_login_and_logout_use_private_state() {
    let dir = setup();
    let home = dir.path();
    let info = r#"{"account":{"type":"chatgpt","planType":"business","email":"sensitive@example.test"},"workspaceRouting":{"chatgptAccountId":"a0000000-0000-4000-b000-000000000001"}}"#;
    for args in [&["auth", "login"][..], &["auth", "status"], &["connect"]] {
        let output = run(home, args, info);
        assert!(output.status.success(), "{output:?}");
        let report = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
        assert!(report.contains("Business verified"));
        assert!(!report.contains("sensitive") && !report.contains("a0000000"));
    }
    assert!(home.join("discovery").exists());
    assert_eq!(fs::read_to_string(home.join("action")).unwrap(), "login\n");
    assert!(run(home, &["auth", "logout"], "{}").status.success());
    assert_eq!(fs::read_to_string(home.join("action")).unwrap(), "logout\n");
    let mode = home
        .join(".local/share/chutewire/codex")
        .metadata()
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
    assert!(!home.join(".codex").exists());
}

#[test]
fn wrong_or_missing_identity_stops_before_window_selection() {
    let dir = setup();
    for (info, reason) in [
        (r#"{"account":null}"#, "signed out"),
        (
            r#"{"account":{"type":"chatgpt","planType":"pro"},"workspaceRouting":{"chatgptAccountId":"a0000000-0000-4000-b000-000000000001"}}"#,
            "requires ChatGPT Business",
        ),
        (
            r#"{"account":{"type":"apiKey"}}"#,
            "requires ChatGPT Business",
        ),
        (
            r#"{"account":{"type":"chatgpt","planType":"team"}}"#,
            "did not report",
        ),
        (
            r#"{"account":{"type":"chatgpt","planType":"business"},"workspaceRouting":{"chatgptAccountId":"bad"}}"#,
            "Invalid Codex workspace",
        ),
    ] {
        for args in [
            &["connect"][..],
            &["connect", "--pick"],
            &["connect", "--window", "1"],
        ] {
            let output = run(dir.path(), args, info);
            assert!(!output.status.success());
            assert!(
                String::from_utf8_lossy(&output.stderr).contains(reason),
                "{output:?}"
            );
        }
    }
    assert!(!dir.path().join("discovery").exists());
}

#[test]
fn refuses_link_to_regular_codex_home() {
    let dir = setup();
    let home = dir.path();
    fs::create_dir(home.join(".codex")).unwrap();
    fs::create_dir_all(home.join(".local/share/chutewire")).unwrap();
    symlink(
        home.join(".codex"),
        home.join(".local/share/chutewire/codex"),
    )
    .unwrap();
    assert!(!run(home, &["auth", "logout"], "{}").status.success());
    assert!(!home.join("action").exists());
}
