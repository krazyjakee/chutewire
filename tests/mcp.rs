use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

fn rpc(args: &[&str], path: Option<&std::ffi::OsStr>, mut requests: Vec<Value>) -> Vec<Value> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chutewire"));
    if let Some(p) = path {
        cmd.env("PATH", p);
    }
    let mut child = cmd
        .arg("mcp")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    requests.insert(
        0,
        json!({"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
    );
    let mut results = vec![];
    for (id, req) in requests.iter_mut().enumerate() {
        req["jsonrpc"] = json!("2.0");
        req["id"] = json!(id);
        writeln!(stdin, "{req}").unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let result: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(result["id"], id);
        if id == 0 {
            assert_eq!(result["result"]["protocolVersion"], "2025-06-18");
            writeln!(
                stdin,
                "{}",
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )
            .unwrap();
        } else {
            results.push(result["result"].clone());
        }
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
    results
}

fn call(name: &str, args: Value) -> Value {
    json!({"method":"tools/call","params":{"name":name,"arguments":args}})
}

#[test]
fn mcp_is_windowless_by_default() {
    let event: Value = serde_json::from_str(include_str!("../sample.jsonl")).unwrap();
    let responses = rpc(
        &[],
        None,
        vec![
            json!({"method":"tools/list"}),
            call("snapshot", json!({})),
            call("act", json!({})),
            call("preview", json!({"event":event})),
        ],
    );
    assert_eq!(responses[0]["tools"].as_array().unwrap().len(), 2);
    assert_eq!(responses[1]["isError"], true);
    assert_eq!(responses[2]["isError"], true);
    let dry: Value =
        serde_json::from_str(responses[3]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(dry["applied"], false);
    assert_eq!(dry["actions"].as_array().unwrap().len(), 2);
}

#[test]
#[ignore = "requires Xvfb"]
fn scoped_window_input() {
    // Re-exec the test under a private display. Do not touch the X11 user session.
    if std::env::var_os("CHUTEWIRE_TEST_DISPLAY").is_none() {
        let status = Command::new("xvfb-run")
            .args(["-a", "-s", "-screen 0 1600x900x24 -nolisten tcp"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "scoped_window_input", "--ignored"])
            .env("CHUTEWIRE_TEST_DISPLAY", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    use x11rb::{
        connection::Connection,
        protocol::{Event, xproto::*},
    };
    let (conn, n) = x11rb::connect(None).unwrap();
    let root = conn.setup().roots[n].root;
    let id = conn.generate_id().unwrap();
    conn.create_window(
        0,
        id,
        root,
        0,
        0,
        1600,
        900,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(0x117744)
            .event_mask(EventMask::BUTTON_PRESS),
    )
    .unwrap()
    .check()
    .unwrap();
    conn.map_window(id).unwrap().check().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let reviewer = tmp.path().join("zenity");
    std::fs::write(&reviewer, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&reviewer, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = Some(tmp.path().as_os_str());
    let target = id.to_string();
    let opts = ["--window", &target, "--control"];
    let snapshot = call("snapshot", json!({}));
    let click = call("act", json!({"frame":1,"type":"click","x":640,"y":360}));
    let snap_only = rpc(&opts[..2], path, vec![snapshot.clone(), click.clone()]);
    assert_eq!(snap_only[0]["content"][1]["mimeType"], "image/png");
    assert_eq!(snap_only[1]["isError"], true);
    let declined = rpc(&opts, path, vec![snapshot.clone(), click.clone()]);
    assert_eq!(declined[1]["isError"], true);
    assert!(conn.poll_for_event().unwrap().is_none());
    // A deterministic review stub is only on the child PATH for this test.
    std::fs::write(&reviewer, "#!/bin/sh\nexit 0\n").unwrap();
    let results = rpc(
        &opts,
        path,
        vec![click.clone(), snapshot, click.clone(), click],
    );
    assert_eq!(results[0]["isError"], true);
    assert_eq!(results[2]["isError"], Value::Null);
    assert_eq!(results[3]["isError"], true);
    let Some(Event::ButtonPress(e)) = conn.poll_for_event().unwrap() else {
        panic!("no click received")
    };
    assert_eq!((e.event_x, e.event_y), (800, 450));
    assert!(conn.poll_for_event().unwrap().is_none());
}
