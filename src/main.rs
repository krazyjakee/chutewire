mod capability;
mod capture;
mod codex;
mod demo;
mod desktop;
mod link;
mod mcp;
mod panel;
mod protocol;
mod rtc;
mod simulation;
mod wire;
use anyhow::{Result, bail, ensure};
use desktop::WindowTarget;
use protocol::Session;
use std::{
    env,
    io::{self, BufRead, IsTerminal, Read},
    os::unix::process::CommandExt,
    process::Command,
};

const HELP: &str = "chutewire  ·  FrameTap, Codex and X11

  connect                        Verify Codex sign-in and MCP discovery
  connect --demo                 Test a FrameTap snapshot through Codex on Xvfb
  connect --pick [--control]     Pick one window and open Codex
  connect --window ID [--control]  Open Codex with a specific window
  mcp [--window ID [--control]]  Serve local tools over stdio
  live                           Check Codex for Skydive session support
  doctor                         Check desktop and transport prerequisites
  demo                           Run the scripted WebRTC round trip on Xvfb
  simulate --window ID [--control]  Share with a local test peer until STOP
  replay                         Validate JSONL on stdin and print actions
  replay --apply WINDOW          Review then send actions to one X11 window
  capture WINDOW                 Stream H.264 to stdout until interrupted

WINDOW is an X11 ID (decimal or 0x hex). Interactive Codex may send requested snapshots to your model provider.";

fn parse_id(s: &str) -> Result<u32> {
    Ok(if let Some(hex) = s.strip_prefix("0x") {
        u32::from_str_radix(hex, 16)?
    } else {
        s.parse()?
    })
}

fn doctor() -> Result<()> {
    println!("{}", capability::report());
    let (conn, screen) = x11rb::connect(None)?;
    use x11rb::connection::Connection;
    let info = &conn.setup().roots[screen];
    println!(
        "FrameTap {} · X11 connected · {} × {}",
        env!("FRAMETAP_VERSION"),
        info.width_in_pixels,
        info.height_in_pixels
    );
    let path = env::var_os("PATH").unwrap_or_default();
    for name in ["ffmpeg", "xdotool", "xvfb-run", "xauth", "codex", "zenity"] {
        let found = env::split_paths(&path).any(|p| p.join(name).is_file());
        println!("{name}   {}", if found { "found" } else { "missing" });
    }
    Ok(())
}

fn replay(mut target: Option<WindowTarget>) -> Result<()> {
    let mut session = Session::default();
    let mut input = io::stdin().lock();
    let mut line = Vec::new();
    if target.is_none() {
        eprintln!("Dry run. No input will be sent.");
    }
    while !session.stopped {
        line.clear();
        if input.by_ref().take(65537).read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let result = session.feed(&line, |action| {
            eprintln!("{action:?}");
            if let Some(window) = target.as_mut() {
                eprintln!("Send to the selected window? Type yes to continue.");
                let mut answer = String::new();
                io::BufReader::new(std::fs::File::open("/dev/tty")?).read_line(&mut answer)?;
                ensure!(answer.trim() == "yes", "cancelled");
                window.execute(action)?;
            }
            Ok(())
        })?;
        println!("{result}");
    }
    session.finish()
}

fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    match args.as_slice() {
        [] | ["--help"] | ["-h"] | [_, "--help"] => {
            println!("{HELP}");
            Ok(())
        }
        ["--version"] | ["-V"] => {
            println!("chutewire {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["doctor"] => doctor(),
        ["simulate", "--window", id] | ["simulate", "--window", id, "--control"] => {
            simulation::run(parse_id(id)?, args.len() == 4)
        }
        ["connect"] => codex::check(),
        ["live"] => bail!("{}", capability::report()),
        ["mcp"] => mcp::serve(None, false),
        ["mcp", "--window", id] | ["mcp", "--window", id, "--control"] => {
            mcp::serve(Some(parse_id(id)?), args.len() == 4)
        }
        ["connect", "--window", id] | ["connect", "--window", id, "--control"] => {
            codex::interactive(parse_id(id)?, args.len() == 4)
        }
        ["connect", "--pick"] | ["connect", "--pick", "--control"] => {
            eprintln!(
                "Select one X11 window to share with Codex. Snapshots may be sent to your model provider."
            );
            let pick = Command::new("xdotool").arg("selectwindow").output()?;
            ensure!(pick.status.success(), "selection cancelled");
            codex::interactive(
                parse_id(std::str::from_utf8(&pick.stdout)?.trim())?,
                args.len() == 3,
            )
        }
        ["demo"] | ["connect", "--demo"] => Err(Command::new("xvfb-run")
            .args(["-a", "-s", "-screen 0 640x480x24 -nolisten tcp"])
            .arg(env::current_exe()?)
            .arg(if args.len() == 2 {
                "codex-window"
            } else {
                "demo-window"
            })
            .exec()
            .into()),
        ["demo-window"] => demo::run(false),
        ["codex-window"] => demo::run(true),
        ["replay"] => replay(None),
        ["replay", "--apply", id] => replay(Some(WindowTarget::open(parse_id(id)?)?)),
        ["capture", id] => {
            ensure!(
                !io::stdout().is_terminal(),
                "pipe video to ffplay or a file"
            );
            WindowTarget::open(parse_id(id)?)?.source()?.stream()
        }
        _ => bail!("{HELP}"),
    }
}
