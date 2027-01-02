use crate::bridge::{evaluate, load_script, prepare_script, repo_root, EvalErr, EvalOk};
use crate::export_check::{export_check, part_tree};
use crate::faces::face_map;
use crate::params::{merge_ranges, params_json, parse_top_params, set_param, Param};
use crate::update::update_from_github;
use crate::bridge::render_view;
use crate::timeline::{decode_png_data_url, review_note, round_json, Round, Timeline};
use std::collections::HashMap;
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

const DEFAULT_ADDR: &str = "127.0.0.1:8765";
const MAX_BODY: usize = 256_000_000;

type DroppedStore = HashMap<String, Vec<u8>>;

struct WebState {
    name: String,
    script_path: String,
    script: String,
    glb: Vec<u8>,
    status: Value,
    faces: Value,
    param_baseline: Vec<Param>,
    selector: String,
    revision: u64,
    views: HashMap<String, Vec<u8>>,
    failed_script: String,
}

pub fn serve() {
    let addr = std::env::var("SCULTA_VIEWER_ADDR").unwrap_or_else(|_| DEFAULT_ADDR.to_string());
    let state = Arc::new(Mutex::new(empty_state()));
    let timeline = Arc::new(Mutex::new(Timeline::default()));
    let dropped = Arc::new(Mutex::new(DroppedStore::new()));
    let listener = TcpListener::bind(&addr).unwrap_or_else(|err| {
        panic!("无法在 {addr} 启动本地查看页：{err}");
    });
    let identity = server_identity();
    println!(
        "Sculta Lab {}  commit {}  cwd {}",
        identity["version"].as_str().unwrap_or("0.4.1"),
        identity["commit"].as_str().unwrap_or("unknown"),
        identity["cwd"].as_str().unwrap_or("")
    );
    println!("Sculta 本地查看页：http://{addr}/");
    println!("尚未载入模型，等待选择脚本或 GLB。");

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let state = Arc::clone(&state);
                let timeline = Arc::clone(&timeline);
                let dropped = Arc::clone(&dropped);
                thread::spawn(move || {
                    if let Err(err) = handle_client(stream, &state, &timeline, &dropped) {
                        eprintln!("请求处理失败：{err}");
                    }
                });
            }
            Err(err) => eprintln!("接受连接失败：{err}"),
        }
    }
}

fn empty_state() -> WebState {
    WebState {
        name: String::new(),
        script_path: String::new(),
        script: String::new(),
        glb: Vec::new(),
        status: json!({
            "ok": true,
            "empty": true,
            "name": "",
            "script_path": "",
            "script": "",
            "params": [],
            "warnings": [],
        }),
        faces: json!({ "count": 0, "faces": [] }),
        param_baseline: Vec::new(),
        selector: String::new(),
        revision: 1,
        views: HashMap::new(),
        failed_script: String::new(),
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
            selector: String::new(),
            revision: 1,
            views: HashMap::new(),
            failed_script: String::new(),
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
            unit,
        }) => {
            let faces = face_map(&glb, &parts).unwrap_or_else(|err| {
                json!({ "count": 0, "faces": [], "error": err })
            });
            let check = export_check(&glb, triangles, &script);
            let tree = part_tree(&glb);
            WebState {
                name: name.to_string(),
                script_path: relative.to_string(),
                script: script.clone(),
                glb,
                status: json!({
                    "ok": true,
                    "empty": false,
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
                    "unit": unit,
                    "export_check": check,
                    "part_tree": tree,
                }),
                faces,
                param_baseline,
                selector: String::new(),
                revision: 0,
                views: HashMap::new(),
                failed_script: String::new(),
            }
        }
        Err(EvalErr { engine_ms, message }) => {
            let location = parse_error_location(&message);
            WebState {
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
                "line": location.0,
                "column": location.1,
                "reason": location.2,
                "params": params_json(&params),
            }),
            faces: json!({ "count": 0, "faces": [] }),
            param_baseline,
            selector: String::new(),
            revision: 0,
            views: HashMap::new(),
            failed_script: script,
        }
        },
    }
}

fn handle_client(
    mut stream: TcpStream,
    state: &Mutex<WebState>,
    timeline: &Mutex<Timeline>,
    dropped: &Mutex<DroppedStore>,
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
        ("GET" | "HEAD", "/sculta.wasm") => serve_wasm(&mut stream, head_only),
        ("GET" | "HEAD", "/sculta-edge.mjs") => serve_engine_loader(&mut stream, head_only),
        ("GET" | "HEAD", "/prepared.sculta") => {
            let script = state.lock().expect("web state").script.clone();
            match prepare_script(&script) {
                Ok(prepared) => write_response(
                    &mut stream,
                    200,
                    "text/plain; charset=utf-8",
                    prepared.as_bytes(),
                    head_only,
                ),
                Err(err) => write_response(
                    &mut stream,
                    400,
                    "text/plain; charset=utf-8",
                    err.message.as_bytes(),
                    head_only,
                ),
            }
        }
        ("GET" | "HEAD", "/favicon.ico") => {
            write_response(&mut stream, 204, "image/x-icon", b"", head_only)
        }
        ("GET" | "HEAD", "/models.json") => {
            let body = serde_json::to_vec(&list_models()).unwrap_or_else(|_| b"{}".to_vec());
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                &body,
                head_only,
            )
        }
        ("GET" | "HEAD", "/assets.json") => {
            let body = serde_json::to_vec(&list_assets()).unwrap_or_else(|_| b"{}".to_vec());
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                &body,
                head_only,
            )
        }
        ("GET" | "HEAD", "/lab-file") => {
            serve_lab_file(&mut stream, &request.path, head_only)
        }
        ("POST", "/dropped-reset") => {
            dropped.lock().expect("dropped store").clear();
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                br#"{"ok":true}"#,
                false,
            )
        }
        ("POST", "/dropped-upload") => {
            let next = handle_dropped_upload(dropped, &request.path, request.body);
            let code = if next.get("ok").and_then(Value::as_bool) == Some(true) {
                200
            } else {
                400
            };
            let body = serde_json::to_vec(&next).unwrap_or_else(|_| b"{}".to_vec());
            write_response(&mut stream, code, "application/json; charset=utf-8", &body, false)
        }
        ("POST", "/dropped-zip") => {
            let next = handle_dropped_zip(dropped, &request.path, &request.body);
            let code = if next.get("ok").and_then(Value::as_bool) == Some(true) {
                200
            } else {
                400
            };
            let body = serde_json::to_vec(&next).unwrap_or_else(|_| b"{}".to_vec());
            write_response(&mut stream, code, "application/json; charset=utf-8", &body, false)
        }
        ("GET" | "HEAD", path) if path.starts_with("/dropped/") => {
            serve_dropped_file(&mut stream, dropped, path, head_only)
        }
        ("POST", "/update") => {
            let next = update_from_github();
            let code = if next.get("ok").and_then(Value::as_bool) == Some(true) {
                200
            } else {
                400
            };
            let body = serde_json::to_vec(&next).unwrap_or_else(|_| b"{}".to_vec());
            write_response(&mut stream, code, "application/json; charset=utf-8", &body, false)
        }
        ("GET" | "HEAD", "/version.json") => {
            let body = serde_json::to_vec(&server_identity()).unwrap_or_else(|_| b"{}".to_vec());
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                &body,
                head_only,
            )
        }
        ("POST", "/export-check") => {
            let check = export_check(&request.body, 0, "");
            let body = serde_json::to_vec(&check).unwrap_or_else(|_| b"{}".to_vec());
            write_response(&mut stream, 200, "application/json; charset=utf-8", &body, false)
        }
        ("GET" | "HEAD", "/status.json") => {
            let body = {
                let guard = state.lock().expect("web state");
                serde_json::to_vec(&status_with_revision(&guard)).unwrap_or_else(|_| b"{}".to_vec())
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
        ("GET" | "HEAD", "/agent/state") => {
            let body = {
                let guard = state.lock().expect("web state");
                serde_json::to_vec(&agent_state(&guard)).unwrap_or_else(|_| b"{}".to_vec())
            };
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                &body,
                head_only,
            )
        }
        ("GET" | "HEAD", "/agent/script") => {
            let script = state.lock().expect("web state").script.clone();
            write_response(
                &mut stream,
                200,
                "text/plain; charset=utf-8",
                script.as_bytes(),
                head_only,
            )
        }
        ("GET" | "HEAD", "/agent/selector") => {
            let body = {
                let guard = state.lock().expect("web state");
                serde_json::to_vec(&json!({ "selector": guard.selector })).unwrap_or_else(|_| b"{}".to_vec())
            };
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                &body,
                head_only,
            )
        }
        ("POST", "/agent/selector") => {
            let next = set_selector(state, &request.body);
            let body = serde_json::to_vec(&next).unwrap_or_else(|_| b"{}".to_vec());
            write_response(&mut stream, 200, "application/json; charset=utf-8", &body, false)
        }
        ("POST", "/agent/script") => {
            let next = agent_load_script(state, &request.body);
            let code = if next.get("ok").and_then(Value::as_bool) == Some(true) { 200 } else { 400 };
            let body = serde_json::to_vec(&next).unwrap_or_else(|_| b"{}".to_vec());
            write_response(&mut stream, code, "application/json; charset=utf-8", &body, false)
        }
        ("POST", "/agent/recompute") => {
            let next = recompute_from_body(state, b"{}");
            let code = if next.get("ok").and_then(Value::as_bool) == Some(true) { 200 } else { 400 };
            let body = serde_json::to_vec(&agent_reply(state, next)).unwrap_or_else(|_| b"{}".to_vec());
            write_response(&mut stream, code, "application/json; charset=utf-8", &body, false)
        }
        ("POST", "/agent/param") => {
            let next = agent_set_param(state, &request.body);
            let code = if next.get("ok").and_then(Value::as_bool) == Some(true) { 200 } else { 400 };
            let body = serde_json::to_vec(&next).unwrap_or_else(|_| b"{}".to_vec());
            write_response(&mut stream, code, "application/json; charset=utf-8", &body, false)
        }
        ("POST", "/agent/render") => {
            let next = agent_render(state, &request.body);
            let code = if next.get("ok").and_then(Value::as_bool) == Some(true) { 200 } else { 400 };
            let body = serde_json::to_vec(&next).unwrap_or_else(|_| b"{}".to_vec());
            write_response(&mut stream, code, "application/json; charset=utf-8", &body, false)
        }
        ("GET" | "HEAD", path) if path.starts_with("/agent/view/") => {
            serve_agent_view(&mut stream, state, path, head_only)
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
        ("GET" | "HEAD", other) if other.starts_with("/vendor/") || other.starts_with("/samples/") => {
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
    let script = payload
        .get("script")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| state.lock().expect("web state").script.clone());
    let name = state.lock().expect("web state").name.clone();
    let path = state.lock().expect("web state").script_path.clone();
    let loaded = evaluate_script(&name, &path, script.clone());
    let ok = loaded.status.get("ok").and_then(Value::as_bool) == Some(true);
    let review = review_note(ok);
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
        llm_note: "脚本由控制本软件的智能体提供。本进程只做 inspect 和四视图。".to_string(),
        review: if ok {
            review
        } else {
            format!("inspect 未通过，已拒绝。{}", status_error(&loaded))
        },
        critique: String::new(),
        retry_used: false,
        views: Default::default(),
    };
    let stored = timeline.lock().expect("timeline").push(round);
    if ok {
        store_state(state, loaded);
        let mut status = status_with_revision(&state.lock().expect("web state"));
        if let Some(object) = status.as_object_mut() {
            object.insert("script".to_string(), json!(script));
            object.insert("round".to_string(), round_json(&stored));
        }
        status
    } else {
        json!({
            "ok": false,
            "error": stored.error,
            "engine_ms": stored.engine_ms,
            "round": round_json(&stored),
        })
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
    let _ = (state, views);
    round.review = if round.ok {
        "四视图已保存。视觉判断由控制本软件的智能体完成。".to_string()
    } else {
        round.review
    };
    round.critique.clear();
    let stored = store(round);
    json!({ "ok": true, "round": round_json(&stored), "recapture": false })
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

    let loaded = if let Some(relative) = payload.get("path").and_then(Value::as_str) {
        if relative.contains("..") || relative.starts_with('/') {
            return json!({ "ok": false, "error": "脚本路径必须是仓库内的相对路径" });
        }
        let label = relative
            .rsplit('/')
            .nth(1)
            .or_else(|| relative.rsplit('/').next())
            .unwrap_or(relative);
        load_named(label, relative)
    } else {
        let mut next_script = payload
            .get("script")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or(script);
        if next_script.trim().is_empty() {
            return json!({ "ok": false, "error": "请先选择一个模型脚本" });
        }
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
        let next_name = payload
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&name)
            .to_string();
        let next_path = payload
            .get("script_path")
            .and_then(Value::as_str)
            .unwrap_or(&path)
            .to_string();
        let keep_baseline = payload.get("script").is_none() && payload.get("path").is_none();
        evaluate_script_with_baseline(
            &next_name,
            &next_path,
            next_script,
            if keep_baseline { Some(baseline) } else { None },
        )
    };

    let ok = loaded.status.get("ok").and_then(Value::as_bool) == Some(true);
    if ok {
        store_state(state, loaded);
        return status_with_revision(&state.lock().expect("web state"));
    }
    keep_last_good(state, loaded)
}

fn store_state(state: &Mutex<WebState>, mut loaded: WebState) {
    let mut guard = state.lock().expect("web state");
    loaded.revision = guard.revision + 1;
    *guard = loaded;
}

fn keep_last_good(state: &Mutex<WebState>, failed: WebState) -> Value {
    let mut guard = state.lock().expect("web state");
    let error = status_error(&failed);
    let location = parse_error_location(&error);
    let part = match_part_name(&error, &guard.status);
    if guard.glb.is_empty() {
        let mut status = failed.status.clone();
        if let Some(object) = status.as_object_mut() {
            object.insert("kept".to_string(), json!(false));
            object.insert("line".to_string(), json!(location.0));
            object.insert("column".to_string(), json!(location.1));
            object.insert("reason".to_string(), json!(location.2));
            object.insert("part".to_string(), json!(part));
        }
        return status;
    }
    guard.failed_script = failed.script.clone();
    let kept_revision = guard.revision;
    let mut status = guard.status.clone();
    if let Some(object) = status.as_object_mut() {
        object.insert("ok".to_string(), json!(false));
        object.insert("kept".to_string(), json!(true));
        object.insert("kept_revision".to_string(), json!(kept_revision));
        object.insert("error".to_string(), json!(error));
        object.insert("line".to_string(), json!(location.0));
        object.insert("column".to_string(), json!(location.1));
        object.insert("reason".to_string(), json!(location.2.clone()));
        object.insert("part".to_string(), json!(part));
        object.insert("script".to_string(), json!(failed.script));
        object.insert(
            "error_note".to_string(),
            json!("视口仍是上一次通过的模型。"),
        );
        object.insert("revision".to_string(), json!(guard.revision));
        object.insert("selector".to_string(), json!(guard.selector));
    }
    status
}

fn status_with_revision(state: &WebState) -> Value {
    let mut status = state.status.clone();
    if let Some(object) = status.as_object_mut() {
        object.insert("revision".to_string(), json!(state.revision));
        object.insert("selector".to_string(), json!(state.selector));
        if !state.failed_script.is_empty() {
            object.insert("failed_script".to_string(), json!(state.failed_script));
        }
    }
    status
}

fn parse_error_location(message: &str) -> (Option<u64>, Option<u64>, String) {
    let mut line = None;
    let mut column = None;
    let lower = message;
    if let Some(idx) = lower.find("line ") {
        let rest = &lower[idx + 5..];
        let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        line = digits.parse().ok();
        if let Some(col_idx) = rest.find("column ") {
            let col_rest = &rest[col_idx + 7..];
            let col_digits: String = col_rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
            column = col_digits.parse().ok();
        }
    }
    let reason = message
        .split_once(':')
        .map(|(_, rest)| rest.trim().to_string())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| message.trim().to_string());
    (line, column, reason)
}

fn match_part_name(message: &str, status: &Value) -> Option<String> {
    let nodes = status.pointer("/part_tree/nodes").and_then(Value::as_array)?;
    let mut names = Vec::new();
    collect_tree_names(nodes, &mut names);
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    names.into_iter().find(|name| !name.is_empty() && message.contains(name))
}

fn collect_tree_names(nodes: &[Value], names: &mut Vec<String>) {
    for node in nodes {
        if let Some(name) = node.get("name").and_then(Value::as_str) {
            names.push(name.to_string());
        }
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            collect_tree_names(children, names);
        }
    }
}

fn list_models() -> Value {
    let root = repo_root().join("models");
    let mut models = Vec::new();
    collect_scripts(&root, &root, &mut models);
    models.sort_by(|a, b| {
        a.get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .cmp(b.get("path").and_then(Value::as_str).unwrap_or(""))
    });
    json!({ "models": models })
}

fn list_assets() -> Value {
    let mut models = Vec::new();
    collect_model_assets(&repo_root().join("models"), &mut models);
    models.sort_by(|a, b| {
        a.get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .cmp(b.get("name").and_then(Value::as_str).unwrap_or(""))
    });
    let mut runs = list_runs();
    runs.sort_by(|a, b| {
        b.get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .cmp(a.get("id").and_then(Value::as_str).unwrap_or(""))
    });
    json!({ "models": models, "runs": runs })
}

fn collect_model_assets(dir: &Path, models: &mut Vec<Value>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_model_assets(&path, models);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "sculta" | "glb" | "gltf") {
            continue;
        }
        let Ok(relative) = path.strip_prefix(repo_root()) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        let trimmed = relative.strip_prefix("models/").unwrap_or(&relative);
        let file_name = Path::new(trimmed)
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or(trimmed);
        let parent_name = Path::new(trimmed)
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|value| value.to_str())
            .filter(|value| !value.is_empty());
        let name = if ext == "sculta" {
            parent_name.unwrap_or(file_name).to_string()
        } else if let Some(parent) = parent_name {
            format!("{parent}/{file_name}")
        } else {
            file_name.to_string()
        };
        models.push(json!({
            "path": relative,
            "name": name,
            "kind": ext,
            "group": "models",
        }));
    }
}

fn list_runs() -> Vec<Value> {
    let root = repo_root().join("logs/runs");
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut runs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        let script = path.join("script.txt");
        let mut glbs = Vec::new();
        if let Ok(files) = fs::read_dir(&path) {
            for file in files.flatten() {
                let file_path = file.path();
                let ext = file_path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ext != "glb" || !file_path.is_file() {
                    continue;
                }
                let file_name = file.file_name().to_string_lossy().to_string();
                glbs.push(format!("logs/runs/{id}/{file_name}"));
            }
        }
        glbs.sort();
        let glb = path.join("model.glb");
        if !script.is_file() && glbs.is_empty() {
            continue;
        }
        let script_rel = format!("logs/runs/{id}/script.txt");
        runs.push(json!({
            "id": id,
            "name": id,
            "path": format!("logs/runs/{id}"),
            "kind": "run",
            "group": "logs/runs",
            "script": if script.is_file() { json!(script_rel) } else { Value::Null },
            "glb": if glb.is_file() { json!(format!("logs/runs/{id}/model.glb")) } else { Value::Null },
            "glbs": glbs,
        }));
    }
    runs
}

fn serve_lab_file(stream: &mut TcpStream, raw_path: &str, head_only: bool) -> std::io::Result<()> {
    let Some(relative) = query_value(raw_path, "path") else {
        return write_response(
            stream,
            400,
            "text/plain; charset=utf-8",
            "缺少 path".as_bytes(),
            head_only,
        );
    };
    let Some(path) = allowed_lab_file(&relative) else {
        return write_response(
            stream,
            404,
            "text/plain; charset=utf-8",
            b"not found",
            head_only,
        );
    };
    let body = fs::read(&path)?;
    write_response(stream, 200, mime_for(&path), &body, head_only)
}

fn allowed_lab_file(relative: &str) -> Option<PathBuf> {
    if relative.contains("..") || relative.starts_with('/') || relative.contains('\\') {
        return None;
    }
    if !(relative.starts_with("models/") || relative.starts_with("logs/runs/")) {
        return None;
    }
    let root = fs::canonicalize(repo_root()).ok()?;
    let path = fs::canonicalize(repo_root().join(relative)).ok()?;
    if path.starts_with(&root) && path.is_file() {
        Some(path)
    } else {
        None
    }
}

fn query_value(raw_path: &str, key: &str) -> Option<String> {
    let query = raw_path.split_once('?')?.1;
    for pair in query.split('&') {
        let mut parts = pair.splitn(2, '=');
        if parts.next() == Some(key) {
            return Some(percent_decode(parts.next().unwrap_or("")));
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = &input[index + 1..index + 3];
            if let Ok(value) = u8::from_str_radix(hex, 16) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(if bytes[index] == b'+' { b' ' } else { bytes[index] });
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn collect_scripts(root: &Path, dir: &Path, models: &mut Vec<Value>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_scripts(root, &path, models);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("sculta") {
            continue;
        }
        let Ok(relative) = path.strip_prefix(repo_root()) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        let label = relative
            .strip_prefix("models/")
            .unwrap_or(&relative)
            .to_string();
        models.push(json!({ "path": relative, "name": label }));
    }
    let _ = root;
}

fn agent_state(state: &WebState) -> Value {
    json!({
        "ok": state.status.get("ok").cloned().unwrap_or(json!(false)),
        "revision": state.revision,
        "name": state.name,
        "script_path": state.script_path,
        "script": state.script,
        "inspect_text": state.status.get("inspect_text").cloned().unwrap_or(json!("")),
        "triangles": state.status.get("triangles").cloned().unwrap_or(json!(0)),
        "vertices": state.status.get("vertices").cloned().unwrap_or(json!(0)),
        "warnings": state.status.get("warnings").cloned().unwrap_or(json!([])),
        "params": state.status.get("params").cloned().unwrap_or(json!([])),
        "selector": state.selector,
        "error": state.status.get("error").cloned().unwrap_or(Value::Null),
        "unit": state.status.get("unit").cloned().unwrap_or(Value::Null),
        "part_tree": state.status.get("part_tree").cloned().unwrap_or(json!({ "nodes": [] })),
        "export_check": state.status.get("export_check").cloned().unwrap_or(Value::Null),
        "kept": state.status.get("kept").cloned().unwrap_or(json!(false)),
        "line": state.status.get("line").cloned().unwrap_or(Value::Null),
        "column": state.status.get("column").cloned().unwrap_or(Value::Null),
        "part": state.status.get("part").cloned().unwrap_or(Value::Null),
        "failed_script": if state.failed_script.is_empty() { Value::Null } else { json!(state.failed_script) },
        "views": {
            "front": "/agent/view/front.png",
            "right": "/agent/view/right.png",
            "top": "/agent/view/top.png",
            "iso": "/agent/view/iso.png"
        }
    })
}

fn agent_reply(state: &Mutex<WebState>, status: Value) -> Value {
    let guard = state.lock().expect("web state");
    let mut body = agent_state(&guard);
    if status.get("ok").and_then(Value::as_bool) != Some(true) {
        body["ok"] = json!(false);
        body["error"] = status.get("error").cloned().unwrap_or(json!("计算失败"));
    }
    body
}

fn agent_load_script(state: &Mutex<WebState>, body: &[u8]) -> Value {
    let payload: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let (name, path, script) = if let Some(relative) = payload.get("path").and_then(Value::as_str) {
        if relative.contains("..") || relative.starts_with('/') {
            return json!({ "ok": false, "error": "脚本路径必须是仓库内的相对路径" });
        }
        match load_script(relative) {
            Ok(script) => (relative.to_string(), relative.to_string(), script),
            Err(err) => return json!({ "ok": false, "error": err }),
        }
    } else if let Some(script) = payload.get("script").and_then(Value::as_str) {
        let guard = state.lock().expect("web state");
        (guard.name.clone(), guard.script_path.clone(), script.to_string())
    } else {
        return json!({ "ok": false, "error": "需要 script 或 path" });
    };
    let loaded = evaluate_script(&name, &path, script);
    let ok = loaded.status.get("ok").and_then(Value::as_bool) == Some(true);
    if ok {
        store_state(state, loaded);
        let status = state.lock().expect("web state").status.clone();
        return agent_reply(state, status);
    }
    let status = keep_last_good(state, loaded);
    agent_reply(state, status)
}

fn agent_set_param(state: &Mutex<WebState>, body: &[u8]) -> Value {
    let payload: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let Some(name) = payload.get("name").and_then(Value::as_str) else {
        return json!({ "ok": false, "error": "需要参数名" });
    };
    let Some(value) = payload.get("value").and_then(Value::as_f64) else {
        return json!({ "ok": false, "error": "需要数值" });
    };
    let status = recompute_from_body(state, &serde_json::to_vec(&json!({ "set": { name: value } })).unwrap_or_default());
    agent_reply(state, status)
}

fn agent_render(state: &Mutex<WebState>, body: &[u8]) -> Value {
    let payload: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let requested = payload
        .get("views")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec!["front".into(), "right".into(), "top".into(), "iso".into()]);
    let script = {
        let guard = state.lock().expect("web state");
        if guard.status.get("ok").and_then(Value::as_bool) != Some(true) {
            return json!({ "ok": false, "error": "当前脚本还没有通过 inspect" });
        }
        guard.script.clone()
    };
    let mut rendered = HashMap::new();
    for view in &requested {
        match render_view(&script, view) {
            Ok(png) => {
                rendered.insert(view.clone(), png);
            }
            Err(err) => return json!({ "ok": false, "error": err, "view": view }),
        }
    }
    {
        let mut guard = state.lock().expect("web state");
        for (view, png) in rendered {
            guard.views.insert(view, png);
        }
    }
    let guard = state.lock().expect("web state");
    let mut body = agent_state(&guard);
    body["rendered"] = json!(requested);
    body
}

fn serve_agent_view(
    stream: &mut TcpStream,
    state: &Mutex<WebState>,
    path: &str,
    head_only: bool,
) -> std::io::Result<()> {
    let name = path
        .trim_start_matches("/agent/view/")
        .strip_suffix(".png")
        .unwrap_or("");
    if !matches!(name, "front" | "right" | "top" | "iso") {
        return write_response(stream, 404, "text/plain; charset=utf-8", b"not found", head_only);
    }
    let cached = state.lock().expect("web state").views.get(name).cloned();
    let png = if let Some(png) = cached {
        Some(png)
    } else {
        let script = state.lock().expect("web state").script.clone();
        match render_view(&script, name) {
            Ok(png) => {
                state.lock().expect("web state").views.insert(name.to_string(), png.clone());
                Some(png)
            }
            Err(_) => None,
        }
    };
    match png {
        Some(bytes) => write_response(stream, 200, "image/png", &bytes, head_only),
        None => write_response(stream, 503, "text/plain; charset=utf-8", "视图尚未生成".as_bytes(), head_only),
    }
}

fn set_selector(state: &Mutex<WebState>, body: &[u8]) -> Value {
    let payload: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let selector = payload
        .get("selector")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    state.lock().expect("web state").selector = selector.clone();
    json!({ "ok": true, "selector": selector })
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
    if let Ok(path) = std::env::var("SCULTA_VIEWER_WEB") {
        return PathBuf::from(path);
    }
    let packaged = repo_root().join("viewer/web");
    if packaged.join("index.html").is_file() {
        return packaged;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web")
}

fn wasm_path() -> PathBuf {
    if let Ok(path) = std::env::var("SCULTA_WASM") {
        return PathBuf::from(path);
    }
    let root = repo_root();
    let packaged = [
        root.join("vendor/sculta/target/wasm32-unknown-unknown/wasm-release/sculta_wasm.wasm"),
        root.join("sculta.wasm"),
        root.join("sculta_wasm.wasm"),
    ];
    for candidate in packaged {
        if candidate.is_file() {
            return candidate;
        }
    }
    root.join("vendor/sculta/target/wasm32-unknown-unknown/wasm-release/sculta_wasm.wasm")
}

fn serve_wasm(stream: &mut TcpStream, head_only: bool) -> std::io::Result<()> {
    serve_known_file(stream, &wasm_path(), "application/wasm", head_only)
}

fn serve_engine_loader(stream: &mut TcpStream, head_only: bool) -> std::io::Result<()> {
    let root = repo_root();
    let candidates = [
        root.join("vendor/sculta/lib/edge.mjs"),
        root.join("sculta-edge.mjs"),
        root.join("edge.mjs"),
    ];
    let path = candidates
        .iter()
        .find(|candidate| candidate.is_file())
        .cloned()
        .unwrap_or_else(|| candidates[0].clone());
    serve_known_file(stream, &path, "text/javascript; charset=utf-8", head_only)
}

fn serve_known_file(
    stream: &mut TcpStream,
    path: &Path,
    content_type: &str,
    head_only: bool,
) -> std::io::Result<()> {
    match fs::read(path) {
        Ok(body) => write_response(stream, 200, content_type, &body, head_only),
        Err(_) => write_response(
            stream,
            503,
            "text/plain; charset=utf-8",
            "建模核心 WASM 尚未编译".as_bytes(),
            head_only,
        ),
    }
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
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "glb" => "model/gltf-binary",
        "gltf" => "model/gltf+json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "txt" | "sculta" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn normalize_dropped_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim().replace('\\', "/");
    let stripped = trimmed.trim_start_matches("./").trim_start_matches('/');
    if stripped.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for seg in stripped.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn handle_dropped_upload(dropped: &Mutex<DroppedStore>, raw_path: &str, body: Vec<u8>) -> Value {
    let Some(rel) = query_value(raw_path, "path").and_then(|p| normalize_dropped_path(&p)) else {
        return json!({ "ok": false, "error": "无效的文件路径" });
    };
    let reset = query_value(raw_path, "reset").as_deref() == Some("1");
    let bytes = body.len();
    let mut store = dropped.lock().expect("dropped store");
    if reset {
        store.clear();
    }
    store.insert(rel.clone(), body);
    json!({ "ok": true, "path": rel, "bytes": bytes })
}

fn serve_dropped_file(
    stream: &mut TcpStream,
    dropped: &Mutex<DroppedStore>,
    raw_path: &str,
    head_only: bool,
) -> std::io::Result<()> {
    let stripped = raw_path.strip_prefix("/dropped/").unwrap_or("");
    let decoded = percent_decode(stripped);
    let Some(rel) = normalize_dropped_path(&decoded) else {
        return write_response(stream, 404, "text/plain; charset=utf-8", b"not found", head_only);
    };
    let found = {
        let store = dropped.lock().expect("dropped store");
        store.get(&rel).cloned().or_else(|| {
            let lower = rel.to_ascii_lowercase();
            store
                .iter()
                .find(|(k, _)| k.to_ascii_lowercase() == lower)
                .map(|(_, v)| v.clone())
        })
    };
    match found {
        Some(bytes) => write_response(stream, 200, mime_for(Path::new(&rel)), &bytes, head_only),
        None => write_response(stream, 404, "text/plain; charset=utf-8", b"not found", head_only),
    }
}

fn collect_extracted_files(base: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "__MACOSX" || name == ".DS_Store" || name == ".git" || name == "node_modules" {
            continue;
        }
        if path.is_dir() {
            collect_extracted_files(base, &path, out);
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(base) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                if let Some(norm) = normalize_dropped_path(&rel_str) {
                    out.push((norm, path));
                }
            }
        }
    }
}

fn pick_dropped_entry(paths: &[String]) -> Option<(&'static str, String)> {
    let mut sorted = paths.to_vec();
    sorted.sort();
    let lower_name = |p: &str| {
        p.rsplit('/')
            .next()
            .unwrap_or(p)
            .to_ascii_lowercase()
    };
    if let Some(p) = sorted.iter().find(|p| lower_name(p) == "model.glb") {
        return Some(("glb", p.clone()));
    }
    if let Some(p) = sorted.iter().find(|p| lower_name(p).ends_with(".glb")) {
        return Some(("glb", p.clone()));
    }
    if let Some(p) = sorted.iter().find(|p| lower_name(p).ends_with(".gltf")) {
        return Some(("gltf", p.clone()));
    }
    if let Some(p) = sorted.iter().find(|p| lower_name(p) == "model.sculta") {
        return Some(("sculta", p.clone()));
    }
    if let Some(p) = sorted.iter().find(|p| lower_name(p).ends_with(".sculta")) {
        return Some(("sculta", p.clone()));
    }
    None
}

fn handle_dropped_zip(dropped: &Mutex<DroppedStore>, raw_path: &str, body: &[u8]) -> Value {
    if body.is_empty() {
        return json!({ "ok": false, "error": "ZIP 文件为空" });
    }
    let display_zip = query_value(raw_path, "name").unwrap_or_else(|| "archive.zip".to_string());
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_root = std::env::temp_dir().join(format!(
        "sculta-drop-{}-{}",
        std::process::id(),
        nonce
    ));
    let zip_path = tmp_root.join("upload.zip");
    let extract_dir = tmp_root.join("extracted");
    if let Err(err) = fs::create_dir_all(&extract_dir) {
        return json!({ "ok": false, "error": format!("创建临时目录失败：{err}") });
    }
    let result = (|| -> Result<Value, String> {
        fs::write(&zip_path, body).map_err(|e| format!("写入临时 ZIP 失败：{e}"))?;
        let extracted = if cfg!(target_os = "macos") {
            std::process::Command::new("/usr/bin/ditto")
                .args(["-x", "-k"])
                .arg(&zip_path)
                .arg(&extract_dir)
                .output()
        } else {
            std::process::Command::new("unzip")
                .args(["-qq", "-o"])
                .arg(&zip_path)
                .arg("-d")
                .arg(&extract_dir)
                .output()
        };
        let out = extracted.map_err(|e| format!("解压 ZIP 失败：{e}"))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(format!("ZIP 解压失败：{}", stderr.trim()));
        }
        let mut files = Vec::new();
        collect_extracted_files(&extract_dir, &extract_dir, &mut files);
        let rels: Vec<String> = files.iter().map(|(r, _)| r.clone()).collect();
        let Some((kind, entry)) = pick_dropped_entry(&rels) else {
            return Err(format!(
                "{display_zip} 里没有找到 .glb、.gltf 或 .sculta 文件"
            ));
        };
        let entry_name = entry.rsplit('/').next().unwrap_or(&entry).to_string();
        if kind == "sculta" {
            let (_, disk_path) = files
                .iter()
                .find(|(r, _)| r == &entry)
                .ok_or_else(|| "无法读取脚本文件".to_string())?;
            let script = fs::read_to_string(disk_path)
                .map_err(|e| format!("读取 {entry_name} 失败：{e}"))?;
            return Ok(json!({
                "ok": true,
                "kind": "sculta",
                "entry": entry,
                "name": entry_name,
                "script": script,
            }));
        }
        let mut next_store = DroppedStore::new();
        for (rel, disk_path) in files {
            if let Ok(bytes) = fs::read(&disk_path) {
                next_store.insert(rel, bytes);
            }
        }
        *dropped.lock().expect("dropped store") = next_store;
        Ok(json!({
            "ok": true,
            "kind": kind,
            "entry": entry,
            "name": entry_name,
        }))
    })();
    let _ = fs::remove_dir_all(&tmp_root);
    match result {
        Ok(val) => val,
        Err(msg) => json!({ "ok": false, "error": msg }),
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

fn server_identity() -> Value {
    let root = repo_root();
    let cwd = std::env::current_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    json!({
        "name": "Sculta Lab",
        "version": app_version(),
        "commit": build_commit(&root),
        "root": root.display().to_string(),
        "cwd": cwd,
    })
}

fn app_version() -> String {
    std::env::var("SCULTA_APP_VERSION").unwrap_or_else(|_| "0.4.1".to_string())
}

fn build_commit(root: &Path) -> String {
    if let Ok(value) = std::env::var("SCULTA_BUILD_COMMIT") {
        if !value.trim().is_empty() {
            return value;
        }
    }
    if let Ok(text) = fs::read_to_string(root.join("PACKAGE_ID")) {
        for line in text.lines() {
            if let Some(commit) = line.strip_prefix("viewer=") {
                return commit.trim().to_string();
            }
        }
    }
    let output = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(root)
        .output();
    output
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_dropped_path_rejects_traversal_and_normalizes_slashes() {
        assert_eq!(normalize_dropped_path("model.glb"), Some("model.glb".into()));
        assert_eq!(
            normalize_dropped_path("./sub\\textures/albedo.png"),
            Some("sub/textures/albedo.png".into())
        );
        assert_eq!(normalize_dropped_path("../secret.glb"), None);
        assert_eq!(normalize_dropped_path("a/../b.glb"), None);
        assert_eq!(normalize_dropped_path(""), None);
    }

    #[test]
    fn pick_dropped_entry_prefers_model_glb_then_glb_gltf_sculta() {
        let bundle = vec![
            "notes.md".into(),
            "script.txt".into(),
            "model.sculta".into(),
            "dir/model.glb".into(),
        ];
        assert_eq!(
            pick_dropped_entry(&bundle),
            Some(("glb", "dir/model.glb".into()))
        );

        let gltf_bundle = vec!["tex/base.png".into(), "scene.bin".into(), "asset.gltf".into()];
        assert_eq!(
            pick_dropped_entry(&gltf_bundle),
            Some(("gltf", "asset.gltf".into()))
        );

        let script_bundle = vec!["README.md".into(), "model.sculta".into()];
        assert_eq!(
            pick_dropped_entry(&script_bundle),
            Some(("sculta", "model.sculta".into()))
        );

        assert_eq!(pick_dropped_entry(&["readme.txt".into()]), None);
    }
}
