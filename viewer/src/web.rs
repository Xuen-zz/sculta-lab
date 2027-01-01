use crate::bridge::{evaluate, load_script, EvalErr, EvalOk};
use crate::faces::face_map;
use crate::params::{merge_ranges, params_json, parse_top_params, set_param, Param};
use crate::model;
use crate::timeline::{decode_png_data_url, review_note, round_json, Round, Timeline};
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

const DEFAULT_ADDR: &str = "127.0.0.1:8765";
const CAMERA_SCRIPT: &str = "models/vintage-camera/model.sculta";
const BICYCLE_SCRIPT: &str = "models/vintage-bicycle/model.sculta";
const ASSEMBLY_SCRIPT: &str = "models/assembly-check/model.sculta";
const FLOATING_SCRIPT: &str = "models/floating-check/model.sculta";
const MAX_BODY: usize = 16_000_000;

struct WebState {
    name: String,
    script_path: String,
    script: String,
    glb: Vec<u8>,
    status: Value,
    faces: Value,
    param_baseline: Vec<Param>,
}

pub fn serve() {
    let addr = std::env::var("SCULTA_VIEWER_ADDR").unwrap_or_else(|_| DEFAULT_ADDR.to_string());
    let state = Arc::new(Mutex::new(load_named("复古相机", CAMERA_SCRIPT)));
    let timeline = Arc::new(Mutex::new(Timeline::default()));
    let listener = TcpListener::bind(&addr).unwrap_or_else(|err| {
        panic!("无法在 {addr} 启动本地查看页：{err}");
    });
    println!("Sculta 本地查看页：http://{addr}/");
    println!("已载入脚本：{CAMERA_SCRIPT}");

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let state = Arc::clone(&state);
                let timeline = Arc::clone(&timeline);
                thread::spawn(move || {
                    if let Err(err) = handle_client(stream, &state, &timeline) {
                        eprintln!("请求处理失败：{err}");
                    }
                });
            }
            Err(err) => eprintln!("接受连接失败：{err}"),
        }
    }
}

fn load_named(name: &str, relative: &str) -> WebState {
    match load_script(relative) {
        Ok(script) => evaluate_script(name, relative, script),
        Err(message) => WebState {
            name: name.to_string(),
            script_path: relative.to_string(),
            script: String::new(),
            glb: Vec::new(),
            status: json!({
                "ok": false,
                "name": name,
                "script_path": relative,
                "error": message,
            }),
            faces: json!({ "count": 0, "faces": [] }),
            param_baseline: Vec::new(),
        },
    }
}

fn evaluate_script(name: &str, relative: &str, script: String) -> WebState {
    evaluate_script_with_baseline(name, relative, script, None)
}

fn evaluate_script_with_baseline(
    name: &str,
    relative: &str,
    script: String,
    baseline: Option<Vec<Param>>,
) -> WebState {
    let parsed = parse_top_params(&script);
    let param_baseline = baseline.unwrap_or_else(|| parsed.clone());
    let params = merge_ranges(&parsed, &param_baseline);
    match evaluate(&script) {
        Ok(EvalOk {
            glb,
            engine_ms,
            triangles,
            vertices,
            inspect_text,
            parts,
            warnings,
            unit: _,
        }) => {
            let faces = face_map(&glb, &parts).unwrap_or_else(|err| {
                json!({ "count": 0, "faces": [], "error": err })
            });
            WebState {
                name: name.to_string(),
                script_path: relative.to_string(),
                script: script.clone(),
                glb,
                status: json!({
                    "ok": true,
                    "name": name,
                    "script_path": relative,
                    "script": script,
                    "engine_ms": engine_ms,
                    "triangles": triangles,
                    "vertices": vertices,
                    "inspect_text": inspect_text,
                    "params": params_json(&params),
                    "face_count": faces.get("count").cloned().unwrap_or(json!(0)),
                    "warnings": warnings,
                }),
                faces,
                param_baseline,
            }
        }
        Err(EvalErr { engine_ms, message }) => WebState {
            name: name.to_string(),
            script_path: relative.to_string(),
            script: script.clone(),
            glb: Vec::new(),
            status: json!({
                "ok": false,
                "name": name,
                "script_path": relative,
                "script": script,
                "engine_ms": engine_ms,
                "error": message,
                "params": params_json(&params),
            }),
            faces: json!({ "count": 0, "faces": [] }),
            param_baseline,
        },
    }
}

fn handle_client(
    mut stream: TcpStream,
    state: &Mutex<WebState>,
    timeline: &Mutex<Timeline>,
) -> std::io::Result<()> {
    let request = read_request(&mut stream)?;
    let path = request.path.split('?').next().unwrap_or("/");
    let head_only = request.method == "HEAD";

    if request.method != "GET" && request.method != "HEAD" && request.method != "POST" {
        return write_response(
            &mut stream,
            405,
            "text/plain; charset=utf-8",
            b"method not allowed",
            head_only,
        );
    }

    match (request.method.as_str(), path) {
        ("GET" | "HEAD", "/" | "/index.html") => {
            serve_file(&mut stream, web_root().join("index.html"), head_only)
        }
        ("GET" | "HEAD", "/app.js") => serve_file(&mut stream, web_root().join("app.js"), head_only),
        ("GET" | "HEAD", "/favicon.ico") => {
            write_response(&mut stream, 204, "image/x-icon", b"", head_only)
        }
        ("GET" | "HEAD", "/status.json") => {
            let body = {
                let guard = state.lock().expect("web state");
                serde_json::to_vec(&guard.status).unwrap_or_else(|_| b"{}".to_vec())
            };
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                &body,
                head_only,
            )
        }
        ("GET" | "HEAD", "/faces.json") => {
            let body = {
                let guard = state.lock().expect("web state");
                serde_json::to_vec(&guard.faces).unwrap_or_else(|_| b"{}".to_vec())
            };
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                &body,
                head_only,
            )
        }
        ("GET" | "HEAD", "/model.glb") => {
            let body = {
                let guard = state.lock().expect("web state");
                guard.glb.clone()
            };
            if body.is_empty() {
                write_response(
                    &mut stream,
                    503,
                    "text/plain; charset=utf-8",
                    "模型尚未生成".as_bytes(),
                    head_only,
                )
            } else {
                write_response(&mut stream, 200, "model/gltf-binary", &body, head_only)
            }
        }
        ("POST", "/recompute") => {
            let next = recompute_from_body(state, &request.body);
            let code = if next.get("ok").and_then(Value::as_bool) == Some(true) {
                200
            } else {
                400
            };
            let body = serde_json::to_vec(&next).unwrap_or_else(|_| b"{}".to_vec());
            write_response(
                &mut stream,
                code,
                "application/json; charset=utf-8",
                &body,
                false,
            )
        }
        ("GET" | "HEAD", "/agent.json") => {
            let body = serde_json::to_vec(&model::config_json()).unwrap_or_else(|_| b"{}".to_vec());
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                &body,
                head_only,
            )
        }
        ("GET" | "HEAD", "/timeline.json") => {
            let body = {
                let guard = timeline.lock().expect("timeline");
                serde_json::to_vec(&guard.summary()).unwrap_or_else(|_| b"{}".to_vec())
            };
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                &body,
                head_only,
            )
        }
        ("GET" | "HEAD", path) if path.starts_with("/timeline/") => {
            serve_timeline_view(&mut stream, timeline, path, head_only)
        }
        ("POST", "/self-check") => {
            let next = self_check(state, timeline, &request.body);
            let code = if next.get("ok").and_then(Value::as_bool) == Some(true) {
                200
            } else {
                400
            };
            let body = serde_json::to_vec(&next).unwrap_or_else(|_| b"{}".to_vec());
            write_response(
                &mut stream,
                code,
                "application/json; charset=utf-8",
                &body,
                false,
            )
        }
        ("POST", "/timeline/views") => {
            let next = save_views(state, timeline, &request.body);
            let code = if next.get("ok").and_then(Value::as_bool) == Some(true) {
                200
            } else {
                400
            };
            let body = serde_json::to_vec(&next).unwrap_or_else(|_| b"{}".to_vec());
            write_response(
                &mut stream,
                code,
                "application/json; charset=utf-8",
                &body,
                false,
            )
        }
        ("GET" | "HEAD", other) if other.starts_with("/vendor/") => {
            let rel = other.trim_start_matches('/');
            serve_file(&mut stream, web_root().join(rel), head_only)
        }
        _ => write_response(
            &mut stream,
            404,
            "text/plain; charset=utf-8",
            b"not found",
            head_only,
        ),
    }
}

fn self_check(state: &Mutex<WebState>, timeline: &Mutex<Timeline>, body: &[u8]) -> Value {
    let payload: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let prompt = payload
        .get("prompt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut script = payload
        .get("script")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| state.lock().expect("web state").script.clone());
    let llm_ready = model::llm_endpoint().is_some();
    let mut llm_note = model::config_message(llm_ready, model::vlm_endpoint().is_some());
    if !prompt.trim().is_empty() && llm_ready {
        match model::generate_script(&prompt, &script) {
            Ok(generated) => {
                script = generated;
                llm_note = "已根据提示词生成脚本。".to_string();
            }
            Err(err) => {
                let round = failed_round(&prompt, &script, &format!("脚本生成失败：{err}"), &llm_note, false);
                let stored = timeline.lock().expect("timeline").push(round);
                return json!({
                    "ok": false,
                    "error": stored.error,
                    "round": round_json(&stored),
                    "agent": model::config_json(),
                });
            }
        }
    } else if !prompt.trim().is_empty() {
        llm_note = format!(
            "提示词已记录。{} 脚本步骤使用提交的脚本，未做生成。",
            model::config_message(false, model::vlm_endpoint().is_some())
        );
    }

    let name = state.lock().expect("web state").name.clone();
    let path = state.lock().expect("web state").script_path.clone();
    let mut loaded = evaluate_script(&name, &path, script.clone());
    let mut ok = loaded.status.get("ok").and_then(Value::as_bool) == Some(true);
    let mut retry_used = false;
    let mut review = review_note(ok);
    if !ok {
        let inspect_error = status_error(&loaded);
        if llm_ready {
            match model::rewrite_script(&prompt, &script, &inspect_error) {
                Ok(rewritten) => {
                    retry_used = true;
                    script = rewritten;
                    loaded = evaluate_script(&name, &path, script.clone());
                    ok = loaded.status.get("ok").and_then(Value::as_bool) == Some(true);
                    llm_note = format!("{llm_note} inspect 未通过，已做一次改写重试。");
                    review = if ok {
                        "改写后 inspect 已通过。".to_string()
                    } else {
                        format!("改写后 inspect 仍未通过：{}", status_error(&loaded))
                    };
                }
                Err(err) => {
                    review = format!("inspect 未通过，改写重试失败：{err}");
                }
            }
        } else {
            review = format!(
                "inspect 未通过，已拒绝。没有可用的语言模型，不能改写重试。{inspect_error}"
            );
        }
    }

    let round = Round {
        id: 0,
        prompt,
        script: script.clone(),
        ok,
        error: if ok { String::new() } else { status_error(&loaded) },
        inspect_text: loaded
            .status
            .get("inspect_text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        engine_ms: loaded
            .status
            .get("engine_ms")
            .and_then(Value::as_f64)
            .unwrap_or(0.0),
        triangles: loaded
            .status
            .get("triangles")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        vertices: loaded
            .status
            .get("vertices")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        llm_note,
        review,
        critique: String::new(),
        retry_used,
        views: Default::default(),
    };
    let stored = timeline.lock().expect("timeline").push(round);
    if ok {
        let mut status = loaded.status.clone();
        if let Some(object) = status.as_object_mut() {
            object.insert("script".to_string(), json!(script));
            object.insert("round".to_string(), round_json(&stored));
            object.insert("agent".to_string(), model::config_json());
        }
        *state.lock().expect("web state") = loaded;
        status
    } else {
        json!({
            "ok": false,
            "error": stored.error,
            "engine_ms": stored.engine_ms,
            "round": round_json(&stored),
            "agent": model::config_json(),
        })
    }
}

fn failed_round(prompt: &str, script: &str, error: &str, llm_note: &str, retry_used: bool) -> Round {
    Round {
        id: 0,
        prompt: prompt.to_string(),
        script: script.to_string(),
        ok: false,
        error: error.to_string(),
        inspect_text: String::new(),
        engine_ms: 0.0,
        triangles: 0,
        vertices: 0,
        llm_note: llm_note.to_string(),
        review: error.to_string(),
        critique: String::new(),
        retry_used,
        views: Default::default(),
    }
}

fn status_error(loaded: &WebState) -> String {
    loaded
        .status
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("inspect 未通过")
        .to_string()
}

fn save_views(state: &Mutex<WebState>, timeline: &Mutex<Timeline>, body: &[u8]) -> Value {
    let payload: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let Some(id) = payload.get("id").and_then(Value::as_u64) else {
        return json!({ "ok": false, "error": "缺少轮次 id" });
    };
    let Some(views) = payload.get("views").and_then(Value::as_object) else {
        return json!({ "ok": false, "error": "缺少四视图" });
    };
    let mut decoded = std::collections::HashMap::new();
    for name in ["front", "right", "top", "iso"] {
        let Some(data) = views.get(name).and_then(Value::as_str) else {
            return json!({ "ok": false, "error": format!("缺少{name}视图") });
        };
        match decode_png_data_url(data) {
            Ok(png) => {
                decoded.insert(name.to_string(), png);
            }
            Err(err) => return json!({ "ok": false, "error": err }),
        }
    }
    let attached = match timeline.lock().expect("timeline").attach_views(id, decoded.clone()) {
        Ok(round) => round,
        Err(err) => return json!({ "ok": false, "error": err }),
    };
    finish_review(state, timeline, attached, decoded)
}

fn finish_review(
    state: &Mutex<WebState>,
    timeline: &Mutex<Timeline>,
    mut round: Round,
    views: std::collections::HashMap<String, Vec<u8>>,
) -> Value {
    let store = |round: Round| {
        timeline
            .lock()
            .expect("timeline")
            .replace(round)
            .unwrap_or_else(|_| Round {
                id: 0,
                prompt: String::new(),
                script: String::new(),
                ok: false,
                error: "无法保存复查结果".to_string(),
                inspect_text: String::new(),
                engine_ms: 0.0,
                triangles: 0,
                vertices: 0,
                llm_note: String::new(),
                review: "无法保存复查结果".to_string(),
                critique: String::new(),
                retry_used: false,
                views: Default::default(),
            })
    };
    if model::vlm_endpoint().is_none() {
        round.review = review_note(true);
        round.critique.clear();
        let stored = store(round);
        return json!({ "ok": true, "round": round_json(&stored), "recapture": false, "agent": model::config_json() });
    }
    match model::review_views(&round.prompt, &views) {
        Ok((revise, critique)) => {
            round.critique = critique.clone();
            if !revise {
                round.review = format!("视觉复查通过。{critique}");
                let stored = store(round);
                return json!({ "ok": true, "round": round_json(&stored), "recapture": false });
            }
            if round.retry_used || model::llm_endpoint().is_none() {
                let why = if round.retry_used {
                    "已经改写过一次，停止。"
                } else {
                    "没有可用的语言模型，不能按视觉评语改写。"
                };
                round.review = format!("视觉复查提出修改。{critique} {why}");
                let stored = store(round);
                return json!({ "ok": true, "round": round_json(&stored), "recapture": false });
            }
            match model::rewrite_script(&round.prompt, &round.script, &critique) {
                Ok(rewritten) => {
                    round.retry_used = true;
                    let name = state.lock().expect("web state").name.clone();
                    let path = state.lock().expect("web state").script_path.clone();
                    let loaded = evaluate_script(&name, &path, rewritten.clone());
                    if loaded.status.get("ok").and_then(Value::as_bool) == Some(true) {
                        round.ok = true;
                        round.error.clear();
                        round.script = rewritten.clone();
                        round.views.clear();
                        round.inspect_text = loaded
                            .status
                            .get("inspect_text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        round.review = format!("视觉复查提出修改，已做一次改写重试。{critique}");
                        *state.lock().expect("web state") = loaded;
                        let stored = store(round);
                        json!({
                            "ok": true,
                            "round": round_json(&stored),
                            "recapture": true,
                            "script": rewritten,
                        })
                    } else {
                        round.ok = false;
                        round.error = status_error(&loaded);
                        round.review = format!("视觉改写后 inspect 未通过：{}", round.error);
                        let stored = store(round);
                        json!({ "ok": false, "error": stored.error, "round": round_json(&stored), "recapture": false })
                    }
                }
                Err(err) => {
                    round.review = format!("视觉复查提出修改，改写失败：{err}");
                    let stored = store(round);
                    json!({ "ok": true, "round": round_json(&stored), "recapture": false })
                }
            }
        }
        Err(err) => {
            round.review = format!("视觉复查未能完成：{err}");
            let stored = store(round);
            json!({ "ok": true, "round": round_json(&stored), "recapture": false })
        }
    }
}

fn serve_timeline_view(
    stream: &mut TcpStream,
    timeline: &Mutex<Timeline>,
    path: &str,
    head_only: bool,
) -> std::io::Result<()> {
    let rest = path.trim_start_matches("/timeline/");
    let mut parts = rest.split('/');
    let id = parts.next().and_then(|value| value.parse::<u64>().ok());
    let file = parts.next().unwrap_or("");
    let name = file.strip_suffix(".png").unwrap_or("");
    let png = match (id, name) {
        (Some(id), "front" | "right" | "top" | "iso") => {
            timeline.lock().expect("timeline").view_png(id, name)
        }
        _ => None,
    };
    match png {
        Some(bytes) => write_response(stream, 200, "image/png", &bytes, head_only),
        None => write_response(
            stream,
            404,
            "text/plain; charset=utf-8",
            b"not found",
            head_only,
        ),
    }
}

fn recompute_from_body(state: &Mutex<WebState>, body: &[u8]) -> Value {
    let payload: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let (name, path, script, baseline) = {
        let guard = state.lock().expect("web state");
        (
            guard.name.clone(),
            guard.script_path.clone(),
            guard.script.clone(),
            guard.param_baseline.clone(),
        )
    };

    let loaded = if let Some(model) = payload.get("model").and_then(Value::as_str) {
        match model {
            "camera" => load_named("复古相机", CAMERA_SCRIPT),
            "bicycle" => load_named("复古自行车", BICYCLE_SCRIPT),
            "assembly" => load_named("装配检查", ASSEMBLY_SCRIPT),
            "floating" => load_named("漂浮检查", FLOATING_SCRIPT),
            other => {
                return json!({ "ok": false, "error": format!("未知模型 {other}") });
            }
        }
    } else {
        let mut next_script = payload
            .get("script")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or(script);
        if let Some(set) = payload.get("set").and_then(Value::as_object) {
            for (key, value) in set {
                let Some(number) = value.as_f64() else {
                    return json!({ "ok": false, "error": format!("{key} 不是数值") });
                };
                match set_param(&next_script, key, number) {
                    Ok(updated) => next_script = updated,
                    Err(err) => return json!({ "ok": false, "error": err }),
                }
            }
        }
        let keep_baseline = payload.get("script").is_none();
        evaluate_script_with_baseline(
            &name,
            &path,
            next_script,
            if keep_baseline { Some(baseline) } else { None },
        )
    };

    let status = loaded.status.clone();
    *state.lock().expect("web state") = loaded;
    status
}

struct HttpRequest {
    method: String,
    path: String,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> std::io::Result<HttpRequest> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 64 * 1024 {
            break;
        }
    }
    let header_end = buf
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|idx| idx + 4)
        .unwrap_or(buf.len());
    let header_text = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = header_text.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut content_length = 0usize;
    for line in lines {
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }
    if content_length > MAX_BODY {
        content_length = MAX_BODY;
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_length);
    Ok(HttpRequest { method, path, body })
}

fn web_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web")
}

fn serve_file(stream: &mut TcpStream, path: PathBuf, head_only: bool) -> std::io::Result<()> {
    let root = web_root();
    let canonical_root = fs::canonicalize(&root).unwrap_or(root);
    let canonical = match fs::canonicalize(&path) {
        Ok(path) => path,
        Err(_) => {
            return write_response(
                stream,
                404,
                "text/plain; charset=utf-8",
                b"not found",
                head_only,
            )
        }
    };
    if !canonical.starts_with(&canonical_root) || !canonical.is_file() {
        return write_response(
            stream,
            404,
            "text/plain; charset=utf-8",
            b"not found",
            head_only,
        );
    }
    let body = fs::read(&canonical)?;
    write_response(stream, 200, mime_for(&canonical), &body, head_only)
}

fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "glb" => "model/gltf-binary",
        _ => "application/octet-stream",
    }
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    if !head_only {
        stream.write_all(body)?;
    }
    stream.flush()
}
