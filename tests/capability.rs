use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn probes_are_local_and_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let cli = dir.path().join("codex");
    let cases = [
        (None, "Schema check failed"),
        (Some("bad json"), "Schema check failed"),
        (Some("{}"), "Schema check failed"),
        (
            Some(
                r#"{"oneOf":[{"description":"skydive","properties":{"method":{"const":"initialize"}}}]}"#,
            ),
            "No Skydive method",
        ),
        (
            Some(r#"{"oneOf":[{"properties":{"method":{"enum":["thread/realtime/start"]}}}]}"#),
            "Realtime conversations only",
        ),
        (
            Some(
                r##"{"oneOf":[{"$ref":"#/definitions/Test"}],"definitions":{"Test":{"properties":{"method":{"const":"test/skydive/start"}}}}}"##,
            ),
            "Unverified Skydive candidate",
        ),
    ];
    for (schema, expected) in cases {
        if schema.is_some() {
            fs::write(&cli, r#"#!/bin/sh
case "$*" in
 --version) echo codex-cli 1.2.3 ;;
 "app-server generate-json-schema --experimental --out "*) printf '%s' "$SCHEMA" > "$5/ClientRequest.json" ;;
 *) echo unexpected > "$TRAP"; exit 1 ;;
esac
"#).unwrap();
            fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
        }
        for arg in ["doctor", "live"] {
            let trap = dir.path().join("unexpected");
            let out = Command::new(env!("CARGO_BIN_EXE_chutewire"))
                .arg(arg)
                .env_remove("DISPLAY")
                .env("PATH", dir.path())
                .env("TRAP", &trap)
                .env("SCHEMA", schema.unwrap_or_default())
                .output()
                .unwrap();
            let report = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
            assert!(
                report.contains(expected) && report.contains("Skydive unavailable"),
                "{report}"
            );
            assert!(schema.is_none() || report.contains("1.2.3"));
            assert!(!trap.exists());
            if arg == "live" {
                assert!(!out.status.success());
            }
        }
    }
}
