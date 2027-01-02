use crate::build::{execute, BuildRequest, Category};
use crate::paths::{is_snake_case, repo_root};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

pub fn run_stdio(args: &[String]) -> i32 {
    let mut root = repo_root();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                if let Some(dir) = args.get(i + 1) {
                    root = PathBuf::from(dir);
                    i += 2;
                    continue;
                }
                eprintln!("ERR: --root requires a directory");
                return 2;
            }
            other => {
                eprintln!("ERR: unknown mcp argument '{other}'");
                return 2;
            }
        }
    }
    if !root.is_dir() {
        eprintln!("ERR: MCP root {} is not a directory", root.display());
        return 2;
    }
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = handle_line(&line, &root) {
            let _ = writeln!(stdout, "{reply}");
            let _ = stdout.flush();
        }
    }
    0
}

fn handle_line(line: &str, root: &PathBuf) -> Option<String> {
    let req: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(
                json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                })
                .to_string(),
            );
        }
    };
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
    if id.is_none() {
        return None;
    }
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "game-sculta", "version": "0.1.0" }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": [tool_schema()] })),
        "tools/call" => call_tool(req.get("params").cloned().unwrap_or(json!({})), root),
        other => Err(json!({
            "code": -32601,
            "message": format!("method not found: {other}")
        })),
    };
    Some(match result {
        Ok(value) => json!({ "jsonrpc": "2.0", "id": id, "result": value }).to_string(),
        Err(err) => json!({ "jsonrpc": "2.0", "id": id, "error": err }).to_string(),
    })
}

fn tool_schema() -> Value {
    json!({
        "name": "build_game_asset",
        "description": "Evaluate a Sculta script, check geometry, export model.glb, render four_view.png, and return the JSON receipt plus the four-view PNG. The asset passes only with an empty blocking_errors and a passing `game-sculta verify`.",
        "inputSchema": {
            "type": "object",
            "required": ["name", "category", "script"],
            "properties": {
                "name": { "type": "string", "description": "snake_case asset name" },
                "category": {
                    "type": "string",
                    "enum": ["weapon", "modular_env", "prop", "mech", "vehicle", "architecture"]
                },
                "script": { "type": "string", "description": "Full Sculta-Pipe script" },
                "allow_multi_part": { "type": "boolean", "default": false }
            }
        }
    })
}

fn call_tool(params: Value, root: &PathBuf) -> Result<Value, Value> {
    let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
    if name != "build_game_asset" {
        return Err(json!({
            "code": -32602,
            "message": format!("unknown tool '{name}'")
        }));
    }
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    let asset = args
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| json!({"code": -32602, "message": "name is required"}))?;
    if !is_snake_case(asset) {
        return Err(json!({
            "code": -32602,
            "message": "name must be snake_case"
        }));
    }
    let category = Category::parse(
        args.get("category")
            .and_then(|v| v.as_str())
            .ok_or_else(|| json!({"code": -32602, "message": "category is required"}))?,
    )
    .map_err(|m| json!({"code": -32602, "message": m}))?;
    let script = args
        .get("script")
        .and_then(|v| v.as_str())
        .ok_or_else(|| json!({"code": -32602, "message": "script is required"}))?
        .to_string();
    let allow_multi_part = args
        .get("allow_multi_part")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let out_dir = root.join("logs/mcp").join(asset);
    let req = BuildRequest {
        script_path: PathBuf::from("<mcp>"),
        script_text: Some(script),
        name: asset.to_string(),
        out_dir,
        category,
        allow_multi_part,
        json_stdout: false,
    };
    let receipt = execute(&req);
    let text = serde_json::to_string_pretty(&receipt).unwrap_or_else(|_| "{}".into());
    let mut content = vec![json!({ "type": "text", "text": text })];
    if receipt.artifacts.preview.is_some() {
        let preview = crate::paths::repo_root()
            .join("logs/runs")
            .join(&receipt.run_id)
            .join("four_view.png");
        if let Ok(bytes) = std::fs::read(preview) {
            content.push(json!({
                "type": "image",
                "data": base64_encode(&bytes),
                "mimeType": "image/png"
            }));
        }
    }
    Ok(json!({
        "content": content,
        "isError": !receipt.ok
    }))
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < bytes.len() {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}
