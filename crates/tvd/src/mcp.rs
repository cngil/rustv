//! Model Context Protocol (MCP) stdio server for `tvd` (`tvd mcp`).
//!
//! Speaks JSON-RPC 2.0 line-by-line on stdin/stdout and forwards tool calls to
//! the running `tvd` daemon over its local HTTP API using the pairing token.
//! Zero extra crates: uses `tokio::net::TcpStream` and `serde_json`.

use std::io::{BufRead, Write};
use std::net::SocketAddr;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::config::Config;

const PROTOCOL_VERSION: &str = "2024-11-05";

/// Runs the MCP server over stdin/stdout against the configured local `tvd`.
pub async fn serve(cfg: &Config, token: &str) -> Result<()> {
    let bind: SocketAddr = cfg.server.bind.parse().context("invalid server.bind")?;
    let addr = local_addr(bind);
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {err}") }
                });
                writeln!(stdout, "{resp}")?;
                stdout.flush()?;
                continue;
            }
        };
        if let Some(resp) = handle_request(addr, token, &req).await {
            writeln!(stdout, "{resp}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

/// Converts a bind address like `0.0.0.0:8765` or `[::]:8765` into a loopback connect address.
pub fn local_addr(bind: SocketAddr) -> SocketAddr {
    match bind {
        SocketAddr::V4(v4) if v4.ip().is_unspecified() => SocketAddr::from(([127, 0, 0, 1], v4.port())),
        SocketAddr::V6(v6) if v6.ip().is_unspecified() => SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], v6.port())),
        other => other,
    }
}

async fn handle_request(addr: SocketAddr, token: &str, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(Value::as_str).unwrap_or_default();

    // JSON-RPC notifications have no id and expect no response.
    let id = id?;

    let result: Result<Value> = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "rustv",
                "version": env!("CARGO_PKG_VERSION"),
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let name = req.pointer("/params/name").and_then(Value::as_str).unwrap_or_default();
            let args = req.pointer("/params/arguments").cloned().unwrap_or_else(|| json!({}));
            match call_tool(addr, token, name, &args).await {
                Ok(text) => Ok(json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": false
                })),
                Err(err) => Ok(json!({
                    "content": [{ "type": "text", "text": format!("{err:#}") }],
                    "isError": true
                })),
            }
        }
        other => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("method not found: {other}") }
            }));
        }
    };

    match result {
        Ok(res) => Some(json!({ "jsonrpc": "2.0", "id": id, "result": res })),
        Err(err) => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32603, "message": format!("{err:#}") }
        })),
    }
}

pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "rustv_state",
            "description": "Get the current TV state (running app, volume, muted, sleep, locked, idle seconds, remotes).",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "rustv_apps",
            "description": "List all configured TV apps (id, name, description, kind, hidden).",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "rustv_launch",
            "description": "Launch a configured TV app by id (wakes its host via Wake-on-LAN first if configured).",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "string", "description": "App id from rustv_apps" } },
                "required": ["id"],
                "additionalProperties": false
            }
        },
        {
            "name": "rustv_stop",
            "description": "Stop the currently running TV app and return to the home screen.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "rustv_volume",
            "description": "Control TV volume: up, down, mute toggle, or set an exact level (0.0 to 1.0).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["up", "down", "mute", "set"] },
                    "level": { "type": "number", "minimum": 0.0, "maximum": 1.0, "description": "Required when action is 'set'" }
                },
                "required": ["action"],
                "additionalProperties": false
            }
        },
        {
            "name": "rustv_media",
            "description": "Control media playback via MPRIS (play_pause, next, previous, or seek by seconds).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["play_pause", "next", "previous", "seek"] },
                    "seconds": { "type": "integer", "description": "Relative seek offset in seconds (for seek)" }
                },
                "required": ["action"],
                "additionalProperties": false
            }
        },
        {
            "name": "rustv_notify",
            "description": "Show a brief toast notification in the top-right corner of the TV over any app.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Notification title" },
                    "body": { "type": "string", "description": "Optional second line of text" },
                    "duration_ms": { "type": "integer", "minimum": 1000, "maximum": 30000, "description": "Display duration in milliseconds (default 5000)" }
                },
                "required": ["title"],
                "additionalProperties": false
            }
        },
        {
            "name": "rustv_sleep",
            "description": "Put the TV to sleep immediately, or schedule a sleep timer in minutes (0 cancels timer).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "minutes": { "type": "integer", "minimum": 0, "description": "If omitted, sleeps immediately; if set, schedules sleep timer in minutes (0 cancels)" }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "rustv_input",
            "description": "Send a DOM KeyboardEvent.code (e.g. ArrowUp, Enter, Escape) or type UTF-8 text on the TV.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "code": { "type": "string", "description": "DOM key code, e.g. ArrowUp, ArrowDown, Enter, Escape" },
                    "text": { "type": "string", "description": "UTF-8 text to type" }
                },
                "additionalProperties": false
            }
        }
    ])
}

async fn call_tool(addr: SocketAddr, token: &str, name: &str, args: &Value) -> Result<String> {
    match name {
        "rustv_state" => http_request(addr, token, "GET", "/api/v1/state", None).await,
        "rustv_apps" => http_request(addr, token, "GET", "/api/v1/apps", None).await,
        "rustv_launch" => {
            let id = args.get("id").and_then(Value::as_str).context("missing 'id'")?;
            post_cmd(addr, token, &json!({ "type": "launch", "id": id })).await
        }
        "rustv_stop" => post_cmd(addr, token, &json!({ "type": "stop" })).await,
        "rustv_volume" => {
            let action = args.get("action").and_then(Value::as_str).context("missing 'action'")?;
            let mut body = json!({ "type": "volume", "action": action });
            if let Some(level) = args.get("level") {
                body["level"] = level.clone();
            }
            post_cmd(addr, token, &body).await
        }
        "rustv_media" => {
            let action = args.get("action").and_then(Value::as_str).context("missing 'action'")?;
            let mut body = json!({ "type": "media", "action": action });
            if let Some(seconds) = args.get("seconds") {
                body["seconds"] = seconds.clone();
            }
            post_cmd(addr, token, &body).await
        }
        "rustv_notify" => {
            let title = args.get("title").and_then(Value::as_str).context("missing 'title'")?;
            let mut body = json!({ "type": "notify", "title": title });
            if let Some(b) = args.get("body").and_then(Value::as_str) {
                body["body"] = Value::String(b.to_string());
            }
            if let Some(ms) = args.get("duration_ms").and_then(Value::as_u64) {
                body["duration_ms"] = json!(ms);
            }
            post_cmd(addr, token, &body).await
        }
        "rustv_sleep" => match args.get("minutes").and_then(Value::as_u64) {
            Some(minutes) => post_cmd(addr, token, &json!({ "type": "sleep_timer", "minutes": minutes })).await,
            None => post_cmd(addr, token, &json!({ "type": "sleep" })).await,
        },
        "rustv_input" => {
            if let Some(text) = args.get("text").and_then(Value::as_str) {
                post_cmd(addr, token, &json!({ "type": "text", "text": text })).await
            } else if let Some(code) = args.get("code").and_then(Value::as_str) {
                post_cmd(addr, token, &json!({ "type": "key", "code": code })).await
            } else {
                bail!("provide either 'code' or 'text'")
            }
        }
        other => bail!("unknown tool: {other}"),
    }
}

async fn post_cmd(addr: SocketAddr, token: &str, body: &Value) -> Result<String> {
    let text = http_request(addr, token, "POST", "/api/v1/command", Some(body.to_string())).await?;
    Ok(if text.trim().is_empty() { "ok".to_string() } else { text })
}

async fn http_request(addr: SocketAddr, token: &str, method: &str, path: &str, body: Option<String>) -> Result<String> {
    let mut stream =
        TcpStream::connect(addr).await.with_context(|| format!("connecting to tvd at {addr} (is tvd running?)"))?;
    let payload = body.unwrap_or_default();
    let mut req =
        format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n");
    if !payload.is_empty() {
        req.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", payload.len()));
    }
    req.push_str("\r\n");
    req.push_str(&payload);

    stream.write_all(req.as_bytes()).await.context("sending request to tvd")?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.context("reading response from tvd")?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").context("malformed HTTP response from tvd")?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(500);
    if !(200..300).contains(&status) {
        bail!("tvd returned HTTP {status}: {}", body.trim());
    }
    Ok(body.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_unspecified_bind_to_loopback() {
        assert_eq!(local_addr("0.0.0.0:8765".parse().unwrap()), "127.0.0.1:8765".parse().unwrap());
        assert_eq!(local_addr("[::]:8765".parse().unwrap()), "[::1]:8765".parse().unwrap());
        assert_eq!(local_addr("192.168.1.10:8765".parse().unwrap()), "192.168.1.10:8765".parse().unwrap());
    }

    #[tokio::test]
    async fn handles_initialize_ping_and_tools_list() {
        let addr: SocketAddr = "127.0.0.1:1".parse().unwrap();
        let init = handle_request(addr, "tok", &json!({"jsonrpc":"2.0","id":1,"method":"initialize"})).await.unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "rustv");

        let ping = handle_request(addr, "tok", &json!({"jsonrpc":"2.0","id":2,"method":"ping"})).await.unwrap();
        assert_eq!(ping["id"], 2);

        let list = handle_request(addr, "tok", &json!({"jsonrpc":"2.0","id":3,"method":"tools/list"})).await.unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "rustv_launch"));
        assert!(tools.iter().any(|t| t["name"] == "rustv_notify"));

        // Notifications (no id) produce no reply.
        assert!(handle_request(addr, "tok", &json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .await
            .is_none());
    }
}
