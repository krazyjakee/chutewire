//! A single scripted, local peer. No external sockets, credentials or model.
use crate::{
    capture::{Frames, Source},
    desktop::WindowTarget,
    link::Link,
    panel::{Decision, Panel},
    protocol::{Action, Button, Session},
    rtc::{CLIENT, PEER, Pair},
    wire,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

struct Review {
    batch: Vec<(Value, Action)>,
    created: Instant,
}

struct Simulation {
    panel: Panel,
    target: WindowTarget,
    source: Source,
    frames: Option<Frames>,
    link: Link,
    commands: Session,
    pending: Option<Review>,
    control: bool,
    serial: u64,
    consumed: u64,
    last_frame: Instant,
}

impl Simulation {
    fn start(id: u32, control: bool) -> Result<Self> {
        let target = WindowTarget::open(id)?;
        let source = target.source()?;
        let panel = Panel::open(source, control)?;
        let link = Link::local(|| Ok(panel.poll()? == Some(Decision::Stop)))?;
        ensure!(target.source()? == source, "window changed during setup");
        let frames = Frames::interactive(source)?;
        Ok(Self {
            panel,
            target,
            source,
            frames: Some(frames),
            link,
            commands: Session::default(),
            pending: None,
            control,
            serial: 0,
            consumed: 0,
            last_frame: Instant::now(),
        })
    }

    fn verify_window(&self) -> Result<()> {
        ensure!(
            self.target.source()? == self.source,
            "window resized during sharing"
        );
        Ok(())
    }

    fn request(&mut self, data: &[u8]) -> Result<()> {
        let event = wire::decode(data)?;
        // Ready IDs have already been reserved by the parser. Withdrawing
        // either half of the still-pending gesture cancels both halves.
        if let wire::Event::Commands { updates, .. } = &event
            && let [update] = updates.as_slice()
            && matches!(update.op, wire::Op::Cancelled)
            && self
                .pending
                .as_ref()
                .is_some_and(|review| review.batch.iter().any(|(id, _)| id == &update.command_id))
        {
            return self.finish_review("cancelled");
        }
        let frame = match &event {
            wire::Event::Commands { frame, .. } => *frame,
            wire::Event::Closed => None,
            _ => anyhow::bail!("unsupported simulation event"),
        };
        let batch = self.commands.prepare(event)?;
        if batch.is_empty() || self.commands.stopped {
            return Ok(());
        }
        ensure!(self.control && self.pending.is_none(), "input unavailable");
        ensure!(
            frame == Some(self.serial)
                && self.serial > self.consumed
                && self.last_frame.elapsed() < Duration::from_secs(5),
            "stale frame"
        );
        // Limit this harness to one fully described pointer gesture. Never
        // execute an arbitrary batch based on the displayed click description.
        let [
            (_, Action::Move { x, y }),
            (
                _,
                Action::Click {
                    button: Button::Left,
                },
            ),
        ] = batch.as_slice()
        else {
            anyhow::bail!("expected one left click")
        };
        ensure!(
            (*x as u16) < self.source.width && (*y as u16) < self.source.height,
            "point outside window"
        );
        self.panel
            .review(Some(format!("Move and left-click once at ({x}, {y})?")))?;
        self.pending = Some(Review {
            batch,
            created: self.last_frame,
        });
        Ok(())
    }

    fn finish_review(&mut self, status: &str) -> Result<()> {
        let review = self.pending.take().context("no review pending")?;
        self.consumed = self.serial;
        self.panel.review(None)?;
        let result = wire::results(review.batch.into_iter().map(|(id, _)| id), status);
        self.link
            .transport()?
            .send(CLIENT, &serde_json::to_vec(&result)?)?;
        Ok(())
    }

    // Terminal on stop or error, even if the caller polls again.
    fn tick(&mut self, peer: &mut Script) -> Result<bool> {
        if self.frames.is_none() {
            return Ok(false);
        }
        let result = self.step(peer);
        if !matches!(result, Ok(true)) {
            self.pending.take();
            self.link.close();
            self.frames.take();
        }
        result
    }

    fn step(&mut self, peer: &mut Script) -> Result<bool> {
        let decision = self.panel.poll()?;
        if decision == Some(Decision::Stop) {
            return Ok(false);
        }
        self.verify_window()?;
        let pair = self.link.transport()?;
        if let Some(frame) = self.frames.as_mut().context("capture closed")?.latest()? {
            pair.video(frame)?;
            peer.on_send(pair, self.source, self.serial)?;
        }
        pair.drive()?;
        while let Some(data) = self.link.transport()?.receive(CLIENT) {
            self.request(&data)?;
            if self.commands.stopped {
                return Ok(false);
            }
        }
        let pair = self.link.transport()?;
        if let Some(video) = pair.take_video() {
            self.last_frame = Instant::now();
            self.serial += 1;
            peer.latest = Some(video);
        }
        ensure!(
            self.last_frame.elapsed() < Duration::from_secs(5),
            "capture stalled"
        );
        while let Some(data) = pair.receive(PEER) {
            let result: Value = serde_json::from_slice(&data)?;
            ensure!(
                result["type"] == "computer.command.results",
                "unexpected reply"
            );
            peer.result = Some(result);
        }
        // Stop, revocation and peer loss take precedence over a queued approval.
        if let Some(review) = &self.pending {
            if review.created.elapsed() >= Duration::from_secs(40)
                || decision == Some(Decision::Deny)
            {
                self.finish_review("declined")?;
            } else if decision == Some(Decision::Allow) {
                self.verify_window()?;
                for (_, action) in &review.batch {
                    self.target.execute(action)?;
                }
                self.finish_review("ok")?;
            }
        }
        Ok(true)
    }
}

#[derive(Default)]
struct Script {
    click: bool,
    latest: Option<Vec<u8>>,
    result: Option<Value>,
}
impl Script {
    fn on_send(&mut self, pair: &mut Pair, source: Source, previous: u64) -> Result<()> {
        // Request the gesture against the first received frame while the
        // second is in flight. Each run can issue this one proposal only.
        if self.click && previous == 1 {
            let event = json!({"type":"computer.commands","frame":previous,"updates":[
                {"op":"ready","command_id":1,"command":{"type":"move","x":source.width/2,"y":source.height/2}},
                {"op":"ready","command_id":2,"command":{"type":"click","button":"left"}}
            ]});
            pair.send(PEER, &serde_json::to_vec(&event)?)?;
        }
        Ok(())
    }
}

pub fn run(id: u32, control: bool) -> Result<()> {
    let mut sim = Simulation::start(id, control)?;
    let mut peer = Script {
        click: control,
        ..Default::default()
    };
    eprintln!("Local simulation · window {id:#x} · use STOP on the sharing panel to finish.");
    while sim.tick(&mut peer)? {
        if let Some(reply) = peer.result.take() {
            eprintln!("Simulated peer received {reply}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("Local simulation stopped after {} frames.", sim.serial);
    Ok(())
}

#[cfg(test)]
mod tests;
