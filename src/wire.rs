// Inferred subset. The names come from the Mac client's type metadata.
// Field types and event ordering are local assumptions until verified live.
use crate::protocol::Action;
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "type")]
pub enum Event {
    #[serde(rename = "computer.commands")]
    Commands {
        frame: Option<u64>,
        updates: Vec<Update>,
    },
    #[serde(rename = "computer.safety.started")]
    Hold { check_id: String },
    #[serde(rename = "computer.safety.finished")]
    Decision { check_id: String, outcome: String },
    #[serde(rename = "session.closed")]
    Closed,
}

#[derive(Deserialize)]
pub struct Update {
    #[serde(alias = "id")]
    pub command_id: Value,
    pub op: Op,
    pub command: Option<Action>,
    pub append: Option<String>,
    pub field: Option<String>,
    pub command_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Begin,
    Delta,
    Ready,
    Cancelled,
}

pub fn decode(data: &[u8]) -> Result<Event> {
    ensure!(data.len() <= 65536, "event exceeds 64 KiB");
    Ok(serde_json::from_slice(data)?)
}

pub fn results(ids: impl IntoIterator<Item = Value>, status: &str) -> Value {
    let results: Vec<_> = ids
        .into_iter()
        .map(|id| json!({"command_id":id,"status":status}))
        .collect();
    json!({"type":"computer.command.results","results":results})
}
