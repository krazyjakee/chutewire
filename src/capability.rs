use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::process::Command;

#[derive(Debug, PartialEq)]
enum Support {
    Missing,
    Realtime,
    Candidate,
}

// Only inspect the request discriminator. Descriptions, parameter names and
// methods inside unrelated definitions are not advertised entry points.
fn inspect(schema: &Value) -> Result<Support> {
    fn resolve<'a>(schema: &'a Value, node: &'a Value) -> Result<&'a Value> {
        if let Some(path) = node["$ref"].as_str() {
            return schema
                .pointer(path.strip_prefix('#').context("external reference")?)
                .context("missing definition");
        }
        Ok(node)
    }
    let mut status = Support::Missing;
    let variants = schema["oneOf"]
        .as_array()
        .context("expected request variants")?;
    ensure!(!variants.is_empty(), "empty schema");
    for variant in variants {
        let variant = resolve(schema, variant)?;
        let method = resolve(schema, &variant["properties"]["method"])?;
        let names = match method["enum"].as_array() {
            Some(values) if !values.is_empty() => values.as_slice(),
            _ => std::slice::from_ref(&method["const"]),
        };
        for name in names {
            let name = name.as_str().context("invalid method")?;
            if name.to_ascii_lowercase().contains("skydive") {
                status = Support::Candidate;
            } else if name == "thread/realtime/start" && status == Support::Missing {
                status = Support::Realtime;
            }
        }
    }
    Ok(status)
}

fn probe() -> Result<Support> {
    let dir = tempfile::tempdir()?;
    let output = Command::new("codex")
        .args([
            "app-server",
            "generate-json-schema",
            "--experimental",
            "--out",
        ])
        .arg(dir.path())
        .output()?;
    ensure!(output.status.success(), "schema generation failed");
    inspect(&serde_json::from_slice(&std::fs::read(
        dir.path().join("ClientRequest.json"),
    )?)?)
}

pub fn report() -> String {
    let version = Command::new("codex")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            s.split_whitespace()
                .find(|v| v.starts_with(|c: char| c.is_ascii_digit()))
                .map(String::from)
        })
        .unwrap_or_else(|| "version unknown".into());
    let message = match probe() {
        Err(_) => "Schema check failed. Check the Codex installation and schema format.",
        Ok(Support::Missing) => "No Skydive method. Check again after a Codex update.",
        Ok(Support::Realtime) => {
            "Realtime conversations only. No Skydive method. Check again after a Codex update."
        }
        Ok(Support::Candidate) => {
            "Unverified Skydive candidate. Verify the service contract and adapter before use."
        }
    };
    format!("Skydive unavailable (Codex {version}). {message}")
}
