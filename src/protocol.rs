// Inferred subset. The names come from the Mac client's type metadata.
// Field types and event ordering are local assumptions until verified live.
use anyhow::{Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Move {
        x: i16,
        y: i16,
    },
    Click {
        #[serde(default)]
        button: Button,
    },
    Scroll {
        dx: i16,
        dy: i16,
    },
    Text {
        text: String,
    },
    Press {
        key: String,
    },
    Sleep {
        ms: u16,
    },
    Release,
    Inspect,
    Stop,
    Hangup,
}

#[derive(Debug, Default, Deserialize, Copy, Clone)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    #[default]
    Left,
    Middle,
    Right,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Event {
    #[serde(rename = "computer.commands")]
    Commands { updates: Vec<Update> },
    #[serde(rename = "computer.safety.started")]
    Hold { check_id: String },
    #[serde(rename = "computer.safety.finished")]
    Decision { check_id: String, outcome: String },
    #[serde(rename = "session.closed")]
    Closed,
}

#[derive(Deserialize)]
struct Update {
    #[serde(alias = "id")]
    command_id: Value,
    op: Op,
    command: Option<Value>,
    append: Option<String>,
    field: Option<String>,
    command_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Op {
    Begin,
    Delta,
    Ready,
    Cancelled,
}

#[derive(Default)]
pub struct Session {
    partial: HashMap<Value, String>,
    finished: HashSet<Value>,
    pending: HashSet<String>,
    pub stopped: bool,
}

impl Session {
    // Any malformed or unsupported event ends this replay. Never execute previews.
    pub fn feed(
        &mut self,
        data: &[u8],
        mut execute: impl FnMut(&Action) -> Result<()>,
    ) -> Result<Value> {
        ensure!(!self.stopped, "session stopped");
        self.stopped = true;
        ensure!(data.len() <= 65536, "event exceeds 64 KiB");
        let event = serde_json::from_slice(data)?;
        let mut results = vec![];
        let mut stop = false;
        match event {
            Event::Hold { check_id } => {
                ensure!(
                    !check_id.is_empty() && check_id.len() <= 128 && self.pending.len() < 64,
                    "invalid or excessive reviews"
                );
                ensure!(self.pending.insert(check_id), "duplicate review");
            }
            Event::Decision { check_id, outcome } => {
                ensure!(self.pending.remove(&check_id), "unmatched review");
                ensure!(outcome == "allowed", "review did not allow this action");
            }
            Event::Closed => stop = true,
            Event::Commands { updates } => {
                ensure!(updates.len() <= 64, "batch too large");
                let mut batch = Vec::new();
                for u in updates {
                    let id = u.command_id;
                    ensure!(
                        id.is_u64() || id.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 128),
                        "invalid command ID"
                    );
                    ensure!(!self.finished.contains(&id), "command ID reused");
                    ensure!(
                        self.finished.len() + self.partial.len() < 4096,
                        "session full"
                    );
                    match u.op {
                        Op::Begin => {
                            ensure!(
                                self.partial.insert(id, String::new()).is_none(),
                                "duplicate begin"
                            );
                        }
                        Op::Delta => {
                            ensure!(
                                u.field.as_deref() == Some("text"),
                                "only text deltas supported"
                            );
                            let text = self
                                .partial
                                .get_mut(&id)
                                .ok_or_else(|| anyhow::anyhow!("delta without begin"))?;
                            text.push_str(
                                &u.append.ok_or_else(|| anyhow::anyhow!("missing delta"))?,
                            );
                            ensure!(text.len() <= 2048, "text too long");
                        }
                        Op::Cancelled => {
                            self.partial.remove(&id);
                            self.finished.insert(id);
                        }
                        Op::Ready => {
                            ensure!(self.pending.is_empty(), "review pending");
                            let partial = self.partial.remove(&id);
                            let action: Action =
                                match (u.command, partial, u.command_type.as_deref()) {
                                    (Some(cmd), _, _) => serde_json::from_value(cmd)?,
                                    (None, Some(text), Some("text")) => Action::Text { text },
                                    _ => bail!("missing final command"),
                                };
                            match &action {
                                Action::Text { text } => ensure!(
                                    text.len() <= 2048 && !text.chars().any(char::is_control),
                                    "invalid text"
                                ),
                                Action::Press { key } => ensure!(
                                    !key.is_empty()
                                        && key.len() <= 32
                                        && key
                                            .bytes()
                                            .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                                    "expected one key name"
                                ),
                                Action::Sleep { ms } => ensure!(*ms <= 2000, "sleep too long"),
                                Action::Scroll { dx, dy } => ensure!(
                                    dx.unsigned_abs().max(dy.unsigned_abs()) <= 12,
                                    "at most 12 wheel steps"
                                ),
                                Action::Move { x, y } => {
                                    ensure!(*x >= 0 && *y >= 0, "negative position")
                                }
                                _ => {}
                            }
                            self.finished.insert(id.clone());
                            batch.push((id, action));
                        }
                    }
                }
                for (id, action) in batch {
                    execute(&action)?;
                    results.push(json!({"command_id":id,"status":"ok"}));
                    if matches!(action, Action::Stop | Action::Hangup) {
                        stop = true;
                        break;
                    }
                }
            }
        }
        self.stopped = stop;
        Ok(json!({"type":"computer.command.results","results":results}))
    }
    pub fn finish(&self) -> Result<()> {
        ensure!(
            self.stopped || (self.pending.is_empty() && self.partial.is_empty()),
            "unfinished review or partial command"
        );
        Ok(())
    }
}
