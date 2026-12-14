use crate::capture::Source;
use crate::protocol::{Action, Button};
use anyhow::{Context, Result, ensure};
use std::{cell::Cell, process::Command, thread, time::Duration};
use x11rb::{connection::Connection, protocol::xproto::*, rust_connection::RustConnection};

pub struct WindowTarget {
    conn: RustConnection,
    id: Window,
    root: Window,
    position: Option<(i16, i16)>,
    revoked: Cell<bool>,
}

impl WindowTarget {
    pub fn open(id: Window) -> Result<Self> {
        let display = std::env::var("DISPLAY")?;
        ensure!(
            display.starts_with(':')
                && display[1..]
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b == b'.'),
            "use a local X11 display"
        );
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        ensure!(id != 0 && id != root, "select one application window");
        // Stop using a grant once the original window is hidden or destroyed.
        // X11 numeric IDs can be recycled while a session remains open.
        conn.change_window_attributes(
            id,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
        )?
        .check()?;
        let target = Self {
            conn,
            id,
            root,
            position: None,
            revoked: Cell::new(false),
        };
        target.geometry()?;
        Ok(target)
    }
    fn geometry(&self) -> Result<GetGeometryReply> {
        let g = self.conn.get_geometry(self.id)?.reply()?;
        while let Some(event) = self.conn.poll_for_event()? {
            if matches!(
                event,
                x11rb::protocol::Event::DestroyNotify(_) | x11rb::protocol::Event::UnmapNotify(_)
            ) {
                self.revoked.set(true);
            }
        }
        ensure!(
            !self.revoked.get(),
            "window grant ended. Select the window again"
        );
        ensure!(
            g.root == self.root
                && self.conn.get_window_attributes(self.id)?.reply()?.map_state
                    == MapState::VIEWABLE,
            "window not visible on selected display"
        );
        Ok(g)
    }
    pub fn source(&self) -> Result<Source> {
        let g = self.geometry()?;
        ensure!(
            matches!(g.depth, 24 | 32)
                && self
                    .conn
                    .setup()
                    .pixmap_formats
                    .iter()
                    .any(|f| f.depth == g.depth && f.bits_per_pixel == 32),
            "FrameTap requires 32-bit pixel storage"
        );
        ensure!(
            u64::from(g.width) * u64::from(g.height) <= 33_177_600,
            "window exceeds 8K"
        );
        Ok(Source {
            id: self.id,
            width: g.width,
            height: g.height,
        })
    }
    // XSendEvent targets a specific window, never the global pointer or keyboard.
    fn pointer(&self, button: u8) -> Result<()> {
        let (x, y) = self
            .position
            .context("move to a point before clicking or scrolling")?;
        let g = self.geometry()?;
        ensure!(
            x >= 0 && y >= 0 && (x as u16) < g.width && (y as u16) < g.height,
            "point outside window"
        );
        let coords = self
            .conn
            .translate_coordinates(self.id, self.root, x, y)?
            .reply()?;
        let mut ev = ButtonPressEvent {
            response_type: BUTTON_PRESS_EVENT,
            detail: button,
            sequence: 0,
            time: 0,
            root: self.root,
            event: self.id,
            child: 0,
            root_x: coords.dst_x,
            root_y: coords.dst_y,
            event_x: x,
            event_y: y,
            state: KeyButMask::default(),
            same_screen: true,
        };
        if button == 0 {
            ev.response_type = MOTION_NOTIFY_EVENT;
            self.conn
                .send_event(false, self.id, EventMask::POINTER_MOTION, ev)?
                .check()?;
        } else {
            self.conn
                .send_event(false, self.id, EventMask::BUTTON_PRESS, ev)?
                .check()?;
            ev.response_type = BUTTON_RELEASE_EVENT;
            ev.state = KeyButMask::from(1u16 << (7 + button));
            self.conn
                .send_event(false, self.id, EventMask::BUTTON_RELEASE, ev)?
                .check()?;
        }
        Ok(())
    }
    pub fn execute(&mut self, a: &Action) -> Result<()> {
        self.geometry()?;
        match a {
            Action::Move { x, y } => {
                self.position = Some((*x, *y));
                self.pointer(0)?
            }
            Action::Click { button } => self.pointer(match button {
                Button::Left => 1,
                Button::Middle => 2,
                Button::Right => 3,
            })?,
            Action::Scroll { dx, dy } => {
                for _ in 0..dy.unsigned_abs() {
                    self.pointer(if *dy < 0 { 4 } else { 5 })?
                }
                for _ in 0..dx.unsigned_abs() {
                    self.pointer(if *dx < 0 { 6 } else { 7 })?
                }
            }
            Action::Text { .. } | Action::Press { .. } => {
                let (cmd, value) = match a {
                    Action::Text { text } => ("type", text),
                    Action::Press { key } => ("key", key),
                    _ => unreachable!(),
                };
                ensure!(
                    Command::new("xdotool")
                        .args([cmd, "--window", &self.id.to_string(), "--", value])
                        .status()?
                        .success(),
                    "xdotool failed"
                );
            }
            Action::Sleep { ms } => thread::sleep(Duration::from_millis((*ms).into())),
            Action::Release | Action::Stop | Action::Hangup => self.position = None,
            Action::Inspect => {
                let g = self.geometry()?;
                eprintln!("Window {} · {} × {}", self.id, g.width, g.height);
            }
        }
        Ok(())
    }
}
