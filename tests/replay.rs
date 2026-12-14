use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(data: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_chutewire"))
        .arg("replay")
        .env_remove("DISPLAY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(data.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn commands(updates: &str) -> String {
    format!(r#"{{"type":"computer.commands","updates":[{updates}]}}"#)
}

#[test]
fn dry_run_needs_no_display() {
    let r = run(include_str!("../sample.jsonl"));
    assert!(r.status.success());
    let data: serde_json::Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(data["results"][1]["command_id"], 2);
    assert!(String::from_utf8_lossy(&r.stderr).contains("Dry run"));
}

#[test]
fn streamed_text_only_runs_when_ready() {
    let begin =
        commands(r#"{"op":"begin","id":1},{"op":"delta","id":1,"field":"text","append":"Hello "}"#);
    let end = commands(
        r#"{"op":"delta","id":1,"field":"text","append":"Linux"},{"op":"ready","id":1,"command_type":"text"}"#,
    );
    let r = run(&format!("{begin}\n{end}"));
    assert!(r.status.success());
    assert_eq!(
        String::from_utf8_lossy(&r.stderr)
            .matches("Hello Linux")
            .count(),
        1
    );
    assert!(!run(&begin).status.success());
}

#[test]
fn cancelled_preview_is_discarded() {
    let r = run(&commands(
        r#"{"op":"begin","id":"a"},{"op":"delta","id":"a","field":"text","append":"discard me"},{"op":"cancelled","id":"a"}"#,
    ));
    assert!(r.status.success());
    assert!(!String::from_utf8_lossy(&r.stderr).contains("discard me"));
}

#[test]
fn invalid_batch_never_executes_the_first_action() {
    for bad in [
        r#"{"type":"move","x":-4,"y":1}"#,
        r#"{"type":"exec"}"#,
        r#"{"type":"sleep","ms":3000}"#,
        r#"{"type":"press","key":"a+b"}"#,
        r#"{"type":"scroll","dx":-32768,"dy":0}"#,
        r#"{"type":"text","text":"a\nb"}"#,
    ] {
        let msg = commands(&format!(
            r#"{{"op":"ready","id":1,"command":{{"type":"inspect"}}}},{{"op":"ready","id":2,"command":{bad}}}"#
        ));
        let r = run(&msg);
        assert!(!r.status.success());
        assert!(!String::from_utf8_lossy(&r.stderr).contains("Inspect"));
    }
}

#[test]
fn duplicate_ids_are_rejected_across_lines() {
    assert!(
        !run(&include_str!("../sample.jsonl").repeat(2))
            .status
            .success()
    );
}

#[test]
fn review_must_match_and_allow() {
    let hold = r#"{"type":"computer.safety.started","check_id":"a"}"#;
    let outcome = r#"{"type":"computer.safety.finished","check_id":"a","outcome":"allowed"}"#;
    let cmd = include_str!("../sample.jsonl");
    let valid = format!("{hold}\n{outcome}\n{cmd}");
    assert!(run(&valid).status.success());
    assert!(!run(&format!("{hold}\n{cmd}")).status.success());
    assert!(!run(&valid.replace("allowed", "blocked")).status.success());
    assert!(!run(outcome).status.success());
}

#[test]
fn stop_ends_the_batch_and_stream() {
    let r = run(&format!(
        "{}\nmalformed",
        commands(
            r#"{"op":"ready","id":1,"command":{"type":"stop"}},{"op":"ready","id":2,"command":{"type":"click"}}"#
        )
    ));
    assert!(r.status.success());
    assert!(!String::from_utf8_lossy(&r.stderr).contains("Click"));
}

#[test]
fn rejects_oversized_events() {
    let mut bad = String::from("x");
    bad.push_str(&" ".repeat(65536));
    assert!(String::from_utf8_lossy(&run(&bad).stderr).contains("64 KiB"));
}

#[test]
#[ignore = "requires Xvfb, xauth and FFmpeg with libx264"]
fn frametap_webrtc_round_trip() {
    let r = Command::new(env!("CARGO_BIN_EXE_chutewire"))
        .arg("demo")
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    assert!(String::from_utf8_lossy(&r.stdout).contains("12 decoded frames"));
}

#[test]
fn local_wire_examples_preserve_ids_order_and_cancellation() {
    let output = run(include_str!("fixtures/commands.jsonl"));
    assert!(output.status.success());
    let parse = |lines: &str| {
        lines
            .lines()
            .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        parse(std::str::from_utf8(&output.stdout).unwrap()),
        parse(include_str!("fixtures/results.jsonl"))
    );
    let log = String::from_utf8_lossy(&output.stderr);
    assert_eq!(log.matches("Hello Linux").count(), 1);
    assert!(!log.contains("cancelled text"));
}

#[test]
fn invalid_wire_messages_never_dispatch() {
    let ready = r#"{"op":"ready","id":1,"command":{"type":"inspect"}}"#;
    for data in [
        commands(&format!("{ready},{ready}")),
        commands(&format!(r#"{ready},{{"op":"unknown","id":2}}"#)),
        commands(&format!("{ready},")),
        format!("{}{}", commands(ready), " ".repeat(65536)),
    ] {
        let result = run(&data);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&result.stderr).contains("Inspect"));
    }
}
