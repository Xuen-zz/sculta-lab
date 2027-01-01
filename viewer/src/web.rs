use crate::bridge::{evaluate, load_script, EvalErr, EvalOk};
use serde_json::json;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

const DEFAULT_ADDR: &str = "127.0.0.1:8765";
const CAMERA_SCRIPT: &str = "models/vintage-camera/model.sculta";

struct WebState {
    glb: Vec<u8>,
    status: serde_json::Value,
}

pub fn serve() {
    let addr = std::env::var("SCULTA_VIEWER_ADDR").unwrap_or_else(|_| DEFAULT_ADDR.to_string());
    let state = Arc::new(Mutex::new(load_camera()));
    let listener = TcpListener::bind(&addr).unwrap_or_else(|err| {
        panic!("无法在 {addr} 启动本地查看页：{err}");
    });
    println!("Sculta 本地查看页：http://{addr}/");
    println!("已载入脚本：{CAMERA_SCRIPT}");

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let state = Arc::clone(&state);
                thread::spawn(move || {
                    if let Err(err) = handle_client(stream, &state) {
                        eprintln!("请求处理失败：{err}");
                    }
                });
            }
            Err(err) => eprintln!("接受连接失败：{err}"),
        }
    }
}

fn load_camera() -> WebState {
    match load_script(CAMERA_SCRIPT) {
        Ok(script) => match evaluate(&script) {
            Ok(EvalOk {
                glb,
                engine_ms,
                triangles,
                vertices,
                inspect_text,
            }) => WebState {
                glb,
                status: json!({
                    "ok": true,
                    "name": "复古相机",
                    "script": CAMERA_SCRIPT,
                    "engine_ms": engine_ms,
                    "triangles": triangles,
                    "vertices": vertices,
                    "inspect_text": inspect_text,
                }),
            },
            Err(EvalErr { engine_ms, message }) => WebState {
                glb: Vec::new(),
                status: json!({
                    "ok": false,
                    "name": "复古相机",
                    "script": CAMERA_SCRIPT,
                    "engine_ms": engine_ms,
                    "error": message,
                }),
            },
        },
        Err(message) => WebState {
            glb: Vec::new(),
            status: json!({
                "ok": false,
                "name": "复古相机",
                "script": CAMERA_SCRIPT,
                "error": message,
            }),
        },
    }
}

fn handle_client(mut stream: TcpStream, state: &Mutex<WebState>) -> std::io::Result<()> {
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf)?;
    if n == 0 {
        return Ok(());
    }
    let request = String::from_utf8_lossy(&buf[..n]);
    let mut lines = request.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or("/");

    if method != "GET" && method != "HEAD" {
        return write_response(
            &mut stream,
            405,
            "text/plain; charset=utf-8",
            b"method not allowed",
            method == "HEAD",
        );
    }

    match path {
        "/" | "/index.html" => serve_file(&mut stream, web_root().join("index.html"), method == "HEAD"),
        "/app.js" => serve_file(&mut stream, web_root().join("app.js"), method == "HEAD"),
        "/favicon.ico" => write_response(&mut stream, 204, "image/x-icon", b"", method == "HEAD"),
        "/status.json" => {
            let body = {
                let guard = state.lock().expect("web state");
                serde_json::to_vec(&guard.status).unwrap_or_else(|_| b"{}".to_vec())
            };
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                &body,
                method == "HEAD",
            )
        }
        "/model.glb" => {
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
                    method == "HEAD",
                )
            } else {
                write_response(
                    &mut stream,
                    200,
                    "model/gltf-binary",
                    &body,
                    method == "HEAD",
                )
            }
        }
        other if other.starts_with("/vendor/") => {
            let rel = other.trim_start_matches('/');
            serve_file(&mut stream, web_root().join(rel), method == "HEAD")
        }
        _ => write_response(
            &mut stream,
            404,
            "text/plain; charset=utf-8",
            b"not found",
            method == "HEAD",
        ),
    }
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
