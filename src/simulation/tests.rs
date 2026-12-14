use super::*;
use std::{process::Command, thread::sleep};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
};

fn advance(
    sim: &mut Simulation,
    peer: &mut Script,
    until: impl Fn(&Simulation, &Script) -> bool,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(6);
    while !until(sim, peer) {
        ensure!(Instant::now() < deadline, "simulation stalled");
        ensure!(sim.tick(peer)?, "unexpected stop");
        sleep(Duration::from_millis(10));
    }
    Ok(())
}

// Exercise the real local panel on the private Xvfb display. There is no
// command-line flag or environment switch to auto-approve in the application.
fn press(x: &str) -> Result<()> {
    ensure!(
        Command::new("xdotool")
            .args(["mousemove", x, "52", "click", "1"])
            .status()?
            .success(),
        "test click failed"
    );
    Ok(())
}

#[test]
#[ignore = "requires Xvfb, xauth, xdotool and FFmpeg with libx264"]
fn simulated_session() -> Result<()> {
    if std::env::var_os("CHUTEWIRE_SIM_XVFB").is_none() {
        let status = Command::new("timeout")
            .args([
                "60s",
                "xvfb-run",
                "-a",
                "-s",
                "-screen 0 640x480x24 -nolisten tcp -noreset",
            ])
            .arg(std::env::current_exe()?)
            .args([
                "--ignored",
                "--exact",
                "simulation::tests::simulated_session",
                "--nocapture",
            ])
            .env("CHUTEWIRE_SIM_XVFB", "1")
            .status()?;
        ensure!(status.success(), "Xvfb simulation failed");
        return Ok(());
    }
    for scenario in [
        "allow", "deny", "stop", "lost", "resize", "close", "cancel", "withdraw", "expire", "view",
        "stale",
    ] {
        println!("Local simulation · {scenario}");
        let (conn, n) = x11rb::connect(None)?;
        let root = conn.setup().roots[n].root;
        let id = conn.generate_id()?;
        conn.create_window(
            0,
            id,
            root,
            0,
            100,
            320,
            180,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .background_pixel(0x28334f)
                .event_mask(EventMask::BUTTON_PRESS | EventMask::POINTER_MOTION),
        )?
        .check()?;
        conn.map_window(id)?.check()?;
        let control = scenario != "view";
        let mut sim = Simulation::start(id, control)?;
        let pid = sim.frames.as_ref().unwrap().pid();
        let mut peer = Script {
            click: control && scenario != "stale",
            ..Default::default()
        };
        advance(&mut sim, &mut peer, |s, _| s.serial >= 3)?;
        assert_eq!(sim.pending.is_some(), peer.click);
        let mut video = peer.latest.take().unwrap();
        match scenario {
            "allow" | "deny" | "expire" | "withdraw" => {
                let allowed = scenario == "allow";
                if scenario == "expire" {
                    sim.pending.as_mut().unwrap().created -= Duration::from_secs(41);
                }
                press(if scenario == "deny" { "150" } else { "50" })?;
                if scenario == "withdraw" {
                    sim.link.transport()?.send(PEER,br#"{"type":"computer.commands","updates":[{"op":"cancelled","command_id":2}]}"#)?;
                }
                advance(&mut sim, &mut peer, |_, p| p.result.is_some())?;
                assert_eq!(
                    peer.result.take().unwrap(),
                    wire::results(
                        [json!(1), json!(2)],
                        match scenario {
                            "allow" => "ok",
                            "withdraw" => "cancelled",
                            _ => "declined",
                        }
                    )
                );
                assert!(sim.pending.is_none());
                if allowed {
                    conn.get_input_focus()?.reply()?;
                    assert!(matches!(
                        conn.poll_for_event()?,
                        Some(Event::MotionNotify(_))
                    ));
                    let Some(Event::ButtonPress(e)) = conn.poll_for_event()? else {
                        anyhow::bail!("missed click")
                    };
                    assert_eq!((e.event, e.detail, e.event_x, e.event_y), (id, 1, 160, 90));
                    conn.change_window_attributes(
                        id,
                        &ChangeWindowAttributesAux::new().background_pixel(0x128566),
                    )?
                    .check()?;
                    conn.clear_area(false, id, 0, 0, 0, 0)?.check()?;
                }
                let end = sim.serial + 6;
                advance(&mut sim, &mut peer, |s, _| s.serial >= end)?;
                video.extend(peer.latest.take().unwrap());
                let rgb = crate::demo::decode(&video)?;
                assert_eq!(rgb.len(), 6);
                assert!(rgb[2] > rgb[1]);
                assert_eq!(rgb[4] > rgb[5], allowed);
                press("420")?;
            }
            "stop" => {
                press("50")?;
                press("420")?;
            }
            "lost" => {
                press("50")?;
                sim.link.transport()?.lose_peer();
            }
            "resize" => {
                press("50")?;
                conn.configure_window(id, &ConfigureWindowAux::new().width(330))?
                    .check()?;
            }
            "close" => {
                conn.destroy_window(id)?.check()?;
            }
            "cancel" => {
                press("50")?;
                sim.link
                    .transport()?
                    .send(PEER, br#"{"type":"session.closed"}"#)?;
            }
            "view" | "stale" => {
                let mut msg: Value = serde_json::from_str(include_str!("../../sample.jsonl"))?;
                msg["frame"] = json!(if control { sim.serial - 1 } else { sim.serial });
                sim.link
                    .transport()?
                    .send(PEER, &serde_json::to_vec(&msg)?)?;
            }
            _ => unreachable!(),
        }
        let stop_time = Instant::now();
        let result = sim.tick(&mut peer);
        assert!(
            stop_time.elapsed() < Duration::from_secs(2),
            "slow shutdown during {scenario}"
        );
        if matches!(scenario, "lost" | "resize" | "close" | "view" | "stale") {
            assert!(result.is_err())
        } else {
            assert!(!result?)
        }
        assert!(sim.pending.is_none() && sim.link.transport().is_err());
        assert!(!sim.tick(&mut peer)?);
        assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
        conn.get_input_focus()?.reply()?;
        assert!(
            conn.poll_for_event()?.is_none(),
            "unexpected late input in {scenario}"
        );
    }
    Ok(())
}
