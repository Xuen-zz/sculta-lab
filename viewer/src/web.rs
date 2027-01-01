use crate::bridge::{evaluate, load_script, prepare_script, repo_root, EvalErr, EvalOk};
use crate::faces::face_map;
use crate::params::{merge_ranges, params_json, parse_top_params, set_param, Param};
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
    selector: String,
    revision: u64,
    views: HashMap<String, Vec<u8>>,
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
            selector: String::new(),
            revision: 1,
            views: HashMap::new(),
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
                selector: String::new(),
                revision: 0,
                views: HashMap::new(),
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
            selector: String::new(),
            revision: 0,
            views: HashMap::new(),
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

    store_state(state, loaded);
    status_with_revision(&state.lock().expect("web state"))
}

fn store_state(state: &Mutex<WebState>, mut loaded: WebState) {
    let mut guard = state.lock().expect("web state");
    loaded.revision = guard.revision + 1;
    *guard = loaded;
}

fn status_with_revision(state: &WebState) -> Value {
    let mut status = state.status.clone();
    if let Some(object) = status.as_object_mut() {
        object.insert("revision".to_string(), json!(state.revision));
        object.insert("selector".to_string(), json!(state.selector));
    }
    status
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
    let error = status_error(&loaded);
    if ok {
        store_state(state, loaded);
        let status = state.lock().expect("web state").status.clone();
        return agent_reply(state, status);
    }
    agent_reply(state, json!({ "ok": false, "error": error }))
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
    match path.extension().and_then(|ext| ext.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "glb" => "model/gltf-binary",
        "wasm" => "application/wasm",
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
