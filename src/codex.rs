use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env,
    io::{BufRead, BufReader, Write},
    os::unix::process::CommandExt,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// Keep the MCP configuration in this child process. No changes to ~/.codex.
fn command(window: Option<u32>, control: bool) -> Result<Command> {
    let path = env::current_exe()?;
    let executable = serde_json::to_string(path.to_str().context("non-UTF-8 executable path")?)?;
    let mut args = vec![String::from("mcp")];
    if let Some(id) = window {
        args.extend(["--window".into(), id.to_string()]);
    }
    if control {
        args.push("--control".into());
    }
    let args = serde_json::to_string(&args)?;
    let settings = format!(
        r#"mcp_servers.chutewire={{command={executable},args={args},env_vars=["DISPLAY","XAUTHORITY","XDG_RUNTIME_DIR","DBUS_SESSION_BUS_ADDRESS"],enabled=true,tool_timeout_sec=60}}"#
    );
    let mut cmd = Command::new("codex");
    cmd.arg("-c").arg(settings);
    Ok(cmd)
}

pub fn interactive(id: u32, control: bool) -> Result<()> {
    let target = crate::desktop::WindowTarget::open(id)?.source()?;
    ensure!(
        std::io::IsTerminal::is_terminal(&std::io::stdin()),
        "interactive Codex requires a terminal"
    );
    eprintln!(
        "Codex · sharing window {id} ({} × {}). Requested snapshots can go to your model provider.",
        target.width, target.height
    );
    if control {
        eprintln!("Every input request requires a local approval dialog.");
    }
    Err(command(Some(id), control)?
        .args(["--no-daemon", "--sandbox", "read-only"])
        .exec())
    .context("launch Codex CLI")
}

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    output: mpsc::Receiver<Value>,
    seq: u64,
    _home: Option<tempfile::TempDir>,
}
impl Client {
    fn start(window: Option<u32>) -> Result<Self> {
        let home = window.map(|_| tempfile::tempdir()).transpose()?;
        let mut cmd = command(window, false)?;
        if let Some(home) = &home {
            cmd.env("CODEX_HOME", home.path()).current_dir(home.path());
        }
        let mut child = cmd
            .args(["app-server", "--listen", "stdio://"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("start codex app-server. Is Codex on PATH?")?;
        let stdout = child.stdout.take().unwrap();
        let input = child.stdin.take();
        let (tx, output) = mpsc::sync_channel(16);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(value) = serde_json::from_str(&line)
                    && tx.send(value).is_err()
                {
                    break;
                }
            }
        });
        let mut client = Self {
            child,
            input,
            output,
            seq: 0,
            _home: home,
        };
        client.call("initialize",json!({"clientInfo":{"name":"chutewire","title":"ChuteWire","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}))?;
        client.send(json!({"method":"initialized","params":{}}))?;
        Ok(client)
    }
    fn send(&mut self, msg: Value) -> Result<()> {
        let input = self.input.as_mut().context("connection closed")?;
        writeln!(input, "{msg}")?;
        input.flush()?;
        Ok(())
    }
    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.seq += 1;
        self.send(json!({"method":method,"id":self.seq,"params":params}))?;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let msg = self
                .output
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .with_context(|| format!("waiting for Codex {method}"))?;
            if msg.get("method").is_some() {
                if msg.get("id").is_some() {
                    self.send(json!({"id":msg["id"],"error":{"code":-32601,"message":"No client callbacks during probe"}}))?;
                }
                continue;
            }
            if msg["id"] != self.seq {
                continue;
            }
            if let Some(e) = msg.get("error") {
                bail!("Codex {method}: {}", e["message"]);
            }
            return msg.get("result").cloned().context("missing Codex response");
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        drop(self.input.take());
        for _ in 0..20 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn check() -> Result<()> {
    let mut server = Client::start(None)?;
    println!("Codex app-server · connected via stdio");
    let auth = server.call("account/read", json!({"refreshToken":false}))?;
    println!(
        "Account · {}",
        auth["account"]["type"].as_str().unwrap_or("not signed in")
    );
    let status = server.call(
        "mcpServerStatus/list",
        json!({"serverName":"chutewire","detail":"full"}),
    )?;
    let entry = status["data"]
        .as_array()
        .and_then(|rows| rows.iter().find(|item| item["name"] == "chutewire"))
        .context("ChuteWire was not found in Codex's MCP inventory")?;
    ensure!(
        entry["tools"].get("status").is_some() && entry["tools"].get("preview").is_some(),
        "ChuteWire tools unavailable ({})",
        entry["connectionStatus"]
    );
    println!("MCP · Codex discovered ChuteWire status and preview");
    println!("Choose a window with chutewire connect --pick");
    Ok(())
}

// Detect candidates by method name. Do not interpret generic realtime voice
// or SDP support as a Skydive session or attempt to negotiate a private API.
pub fn live() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let status = Command::new("codex")
        .args([
            "app-server",
            "generate-json-schema",
            "--experimental",
            "--out",
        ])
        .arg(dir.path())
        .status()
        .context("generate Codex protocol schema")?;
    ensure!(status.success(), "Codex schema generation failed");
    let schema = std::fs::read_to_string(dir.path().join("ClientRequest.json"))?;
    if schema.to_ascii_lowercase().contains("skydive") {
        bail!("Skydive appears in this Codex schema. A verified session adapter is still needed.");
    }
    if schema.contains("thread/realtime/start") {
        eprintln!("Codex exposes realtime conversations.");
    }
    bail!(
        "No Skydive session method in the installed Codex schema. No capture or fallback started."
    )
}

/// Test the actual Codex tool path with an ephemeral thread. Never start a model turn.
pub fn demo(id: u32, repaint: impl FnOnce() -> Result<()>) -> Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut client = Client::start(Some(id))?;
    let reply = client.call(
        "thread/start",
        json!({"ephemeral":true,"sandbox":"read-only"}),
    )?;
    let thread = reply["thread"]["id"].as_str().context("no test thread")?;
    let status = client.call(
        "mcpServerStatus/list",
        json!({"threadId":thread,"serverName":"chutewire"}),
    )?;
    ensure!(
        status["data"][0]["tools"].get("snapshot").is_some(),
        "snapshot tool not discovered"
    );
    println!("Codex app-server · ephemeral thread discovered snapshot");
    let mut check = |expected: [u8; 3], frame: u64| -> Result<()> {
        let reply = client.call(
            "mcpServer/tool/call",
            json!({
                "threadId":thread,"server":"chutewire","tool":"snapshot","arguments":{}
            }),
        )?;
        ensure!(
            reply["isError"] != true,
            "snapshot failed: {}",
            reply["content"][0]["text"]
        );
        let meta: Value = serde_json::from_str(
            reply["content"][0]["text"]
                .as_str()
                .context("missing snapshot metadata")?,
        )?;
        ensure!(meta["frame"] == frame, "MCP connection did not persist");
        let data = reply["content"]
            .as_array()
            .and_then(|items| items.iter().find(|v| v["type"] == "image"))
            .and_then(|v| v["data"].as_str())
            .context("MCP response missing PNG")?;
        let bytes = STANDARD.decode(data)?;
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info()?;
        ensure!(
            reader.info().width == 320 && reader.info().height == 180,
            "incorrect snapshot dimensions"
        );
        let mut rgb = vec![0; 320 * 180 * 3];
        reader.next_frame(&mut rgb)?;
        ensure!(
            rgb.as_chunks::<3>().0.iter().all(|p| *p == expected),
            "unexpected preview colour"
        );
        Ok(())
    };
    check([0x28, 0x33, 0x4f], 1)?;
    repaint()?;
    check([0x12, 0x85, 0x66], 2)?;
    println!(
        "FrameTap → MCP → Codex → verified two 320 × 180 PNGs and a colour change. No model turn started."
    );
    Ok(())
}
