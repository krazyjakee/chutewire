use crate::{desktop::WindowTarget, protocol::Session, rtc::Pair};
use anyhow::{Result, ensure};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
};

pub fn run(codex: bool) -> Result<()> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let id = conn.generate_id()?;
    conn.create_window(
        0,
        id,
        root,
        0,
        0,
        320,
        180,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(0x28334f)
            .event_mask(EventMask::BUTTON_PRESS | EventMask::KEY_PRESS),
    )?
    .check()?;
    conn.map_window(id)?.check()?;
    let repaint = || -> Result<()> {
        conn.change_window_attributes(
            id,
            &ChangeWindowAttributesAux::new().background_pixel(0x128566),
        )?
        .check()?;
        conn.clear_area(false, id, 0, 0, 0, 0)?.check()?;
        Ok(())
    };
    if codex {
        return crate::codex::demo(id, repaint);
    }
    let mut target = WindowTarget::open(id)?;
    let mut session = Session::default();
    let mut pair = Pair::new()?;
    let mut frames = crate::capture::Frames::start(target.source()?)?;
    let mut received = Vec::new();
    for _ in 0..3 {
        received.extend(pair.send_frame(frames.next()?)?);
    }
    println!("FrameTap · X11 320×180 → H.264 → in-memory WebRTC peer");
    let text = br#"{"type":"input.text.append","text":"Click the test window"}"#;
    pair.message(0, text)?;
    let commands = include_bytes!("../sample.jsonl");
    let incoming = pair.message(1, commands)?;
    let results = session.feed(&incoming, |a| target.execute(a))?;
    session.finish()?;
    pair.message(0, &serde_json::to_vec(&results)?)?;
    conn.get_input_focus()?.reply()?;
    let mut hit = false;
    while let Some(e) = conn.poll_for_event()? {
        if let Event::ButtonPress(e) = e {
            hit = e.event == id && e.detail == 1 && e.event_x == 160 && e.event_y == 90;
        }
    }
    ensure!(hit, "test window missed the click");
    repaint()?;
    for _ in 0..9 {
        received.extend(pair.send_frame(frames.next()?)?);
    }
    drop(frames);
    // Decode only what reached the far end of WebRTC and check the colour change.
    let colors = decode(&received)?;
    ensure!(
        colors.len() == 36,
        "expected 12 decoded frames, got {}",
        colors.len() / 3
    );
    ensure!(
        colors[2] > colors[1] && colors[34] > colors[35],
        "expected blue before click and green afterwards: {colors:?}"
    );
    println!(
        "Text → scripted move and click → X11 event → results → 12 decoded frames with verified colour change"
    );
    println!("Local demo passed. No OpenAI session or model was used.");
    Ok(())
}

pub fn decode(received: &[u8]) -> Result<Vec<u8>> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut child = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-f",
            "h264",
            "-i",
            "pipe:0",
            "-vf",
            "scale=1:1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stdin(Stdio::piped())
        .spawn()?;
    let write = child.stdin.take().unwrap().write_all(received);
    let decoded = child.wait_with_output()?;
    write?;
    ensure!(decoded.status.success(), "decode failed");
    Ok(decoded.stdout)
}
