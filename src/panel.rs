//! Local X11 controls have a separate connection from the captured window.
//! No session message can select a target or answer the review.
use crate::capture::Source;
use anyhow::{Result, ensure};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

const BG: u32 = 0x172238;
const STOP: Rectangle = Rectangle {
    x: 382,
    y: 8,
    width: 88,
    height: 58,
};
const ALLOW: Rectangle = Rectangle {
    x: 8,
    y: 40,
    width: 106,
    height: 26,
};
const DENY: Rectangle = Rectangle {
    x: 124,
    y: 40,
    width: 90,
    height: 26,
};

#[derive(PartialEq, Eq, Debug)]
pub enum Decision {
    Stop,
    Allow,
    Deny,
}

pub struct Panel {
    conn: RustConnection,
    id: Window,
    gc: Gcontext,
    label: String,
    review: Option<String>,
}

impl Panel {
    pub fn open(source: Source, control: bool) -> Result<Self> {
        let (conn, n) = x11rb::connect(None)?;
        let screen = &conn.setup().roots[n];
        ensure!(
            screen.width_in_pixels >= 480 && screen.height_in_pixels >= 76,
            "no room for sharing controls"
        );
        let id = conn.generate_id()?;
        conn.create_window(
            0,
            id,
            screen.root,
            0,
            0,
            480,
            76,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .override_redirect(1)
                .background_pixel(BG)
                .event_mask(
                    EventMask::EXPOSURE
                        | EventMask::BUTTON_PRESS
                        | EventMask::STRUCTURE_NOTIFY
                        | EventMask::VISIBILITY_CHANGE,
                ),
        )?
        .check()?;
        conn.change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            b"ChuteWire simulation",
        )?
        .check()?;
        let font = conn.generate_id()?;
        conn.open_font(font, b"fixed")?.check()?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, id, &CreateGCAux::new().font(font))?
            .check()?;
        let mode = if control {
            "reviewed control"
        } else {
            "view only"
        };
        let label = format!("LOCAL SIMULATION  Sharing 0x{:x}  |  {mode}", source.id);
        let panel = Self {
            conn,
            id,
            gc,
            label,
            review: None,
        };
        panel.conn.map_window(id)?.check()?;
        panel.draw()?;
        ensure!(
            panel.conn.get_window_attributes(id)?.reply()?.map_state == MapState::VIEWABLE,
            "sharing controls hidden"
        );
        Ok(panel)
    }

    fn text(&self, x: i16, y: i16, bg: u32, text: &str) -> Result<()> {
        self.conn.change_gc(
            self.gc,
            &ChangeGCAux::new().foreground(0xffffff).background(bg),
        )?;
        self.conn
            .image_text8(self.id, self.gc, x, y, text.as_bytes())?;
        Ok(())
    }
    fn button(&self, rect: Rectangle, bg: u32, label: &str) -> Result<()> {
        self.conn
            .change_gc(self.gc, &ChangeGCAux::new().foreground(bg))?;
        self.conn.poly_fill_rectangle(self.id, self.gc, &[rect])?;
        self.text(rect.x + 10, rect.y + rect.height as i16 / 2 + 4, bg, label)
    }
    fn draw(&self) -> Result<()> {
        self.conn.clear_area(false, self.id, 0, 0, 0, 0)?;
        self.text(10, 16, BG, &self.label)?;
        self.button(STOP, 0xb6253b, "STOP")?;
        if let Some(request) = &self.review {
            self.text(10, 33, BG, request)?;
            self.button(ALLOW, 0x12634f, "Send once")?;
            self.button(DENY, 0x49556c, "Decline")?;
        } else {
            self.text(10, 48, BG, "In-memory peer only. No pending input.")?;
        }
        self.conn.flush()?;
        Ok(())
    }
    pub fn review(&mut self, request: Option<String>) -> Result<()> {
        self.review = request;
        self.draw()
    }
    pub fn poll(&self) -> Result<Option<Decision>> {
        let mut choice = None;
        while let Some(event) = self.conn.poll_for_event()? {
            match event {
                Event::Expose(e) if e.count == 0 => self.draw()?,
                Event::UnmapNotify(_) | Event::DestroyNotify(_) => return Ok(Some(Decision::Stop)),
                Event::VisibilityNotify(e) if e.state != Visibility::UNOBSCURED => {
                    return Ok(Some(Decision::Stop));
                }
                Event::ButtonPress(e) if e.detail == 1 => {
                    let hit = |r: Rectangle| {
                        (r.x..r.x + r.width as i16).contains(&e.event_x)
                            && (r.y..r.y + r.height as i16).contains(&e.event_y)
                    };
                    if hit(STOP) {
                        return Ok(Some(Decision::Stop));
                    }
                    if self.review.is_some() && e.response_type == BUTTON_PRESS_EVENT {
                        if hit(DENY) {
                            choice = Some(Decision::Deny)
                        }
                        if hit(ALLOW) && choice.is_none() {
                            choice = Some(Decision::Allow)
                        }
                    }
                }
                Event::Error(_) => return Ok(Some(Decision::Stop)),
                _ => {}
            }
        }
        Ok(choice)
    }
}
