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
fn with_mcp(mut cmd: Command, window: Option<u32>, control: bool) -> Result<Command> {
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
    cmd.arg("-c").arg(settings);
    Ok(cmd)
}

pub fn interactive(window: Option<u32>, control: bool) -> Result<()> {
    let workspace = business_workspace()?;
    ensure!(
        std::io::IsTerminal::is_terminal(&std::io::stdin()),
        "interactive Codex requires a terminal"
    );
    let id = match window {
        Some(id) => id,
        None => {
            eprintln!("Select one X11 window to share with Codex in the Business workspace.");
            let pick = Command::new("xdotool").arg("selectwindow").output()?;
            ensure!(pick.status.success(), "selection cancelled");
            crate::parse_id(std::str::from_utf8(&pick.stdout)?.trim())?
        }
    };
    let target = crate::desktop::WindowTarget::open(id)?.source()?;
    eprintln!(
        "Codex · sharing window {id} ({} × {}). Requested snapshots can go to your model provider.",
        target.width, target.height
    );
    if control {
        eprintln!("Every input request requires a local approval dialog.");
    }
    Err(with_mcp(crate::auth::command()?, Some(id), control)?
        .current_dir(env::current_dir()?)
        .arg("-c")
        .arg(format!(r#"forced_chatgpt_workspace_id="{workspace}""#))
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
        let cmd = match &home {
            Some(home) => {
                let mut cmd = crate::auth::isolated(home.path());
                cmd.current_dir(home.path());
                cmd
            }
            None => crate::auth::command()?,
        };
        let mut cmd = with_mcp(cmd, window, false)?;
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

fn verify_business(server: &mut Client) -> Result<String> {
    let auth = server.call("account/read", json!({"refreshToken":false}))?;
    let account = &auth["account"];
    ensure!(
        !account.is_null(),
        "ChuteWire is signed out. Run chutewire auth login."
    );
    ensure!(
        account["type"] == "chatgpt"
            && matches!(
                account["planType"].as_str(),
                Some(
                    "business"
                        | "team"
                        | "self_serve_business_prolite"
                        | "self_serve_business_usage_based"
                )
            ),
        "ChuteWire requires ChatGPT Business. Run chutewire auth logout, then chutewire auth login and choose Business."
    );
    let workspace = auth["workspaceRouting"]["chatgptAccountId"]
        .as_str()
        .context("Codex did not report a workspace ID. Cannot pin the session.")?;
    ensure!(
        workspace.len() == 36
            && workspace.bytes().enumerate().all(|(i, c)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    c == b'-'
                } else {
                    c.is_ascii_hexdigit()
                }
            }),
        "Invalid Codex workspace ID"
    );
    println!("ChuteWire · ChatGPT Business verified");
    Ok(workspace.to_owned())
}

pub fn business_workspace() -> Result<String> {
    verify_business(&mut Client::start(None)?)
}

pub fn check() -> Result<()> {
    let mut server = Client::start(None)?;
    verify_business(&mut server)?;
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
