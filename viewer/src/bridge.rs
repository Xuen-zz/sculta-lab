use serde_json::Value;
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct EvalOk {
    pub glb: Vec<u8>,
    pub engine_ms: f64,
    pub triangles: u64,
    pub vertices: u64,
    pub inspect_text: String,
    pub parts: Value,
    pub warnings: Value,
    pub unit: String,
}

#[derive(Clone, Debug)]
pub struct EvalErr {
    pub engine_ms: f64,
    pub message: String,
}

fn looks_like_lab_root(path: &Path) -> bool {
    path.join("vendor/SCULTA_PIN.md").is_file()
        || (path.join("viewer/web/index.html").is_file()
            && path.join("models/vintage-camera/model.sculta").is_file())
}

fn compile_time_repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("viewer crate lives in the repo")
        .to_path_buf()
}

pub fn repo_root() -> PathBuf {
    if let Ok(root) = env::var("SCULTA_LAB_ROOT") {
        let path = PathBuf::from(root);
        if looks_like_lab_root(&path) {
            return path;
        }
    }

    let mut starts = Vec::new();
    if let Ok(cwd) = env::current_dir() {
        starts.push(cwd);
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            starts.push(dir.to_path_buf());
        }
    }
    for start in starts {
        let mut cur = start;
        loop {
            if looks_like_lab_root(&cur) {
                return cur;
            }
            if !cur.pop() {
                break;
            }
        }
    }

    compile_time_repo_root()
}

pub fn find_sculta() -> Result<PathBuf, String> {
    if let Ok(path) = env::var("SCULTA") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Ok(path);
        }
        return Err(format!("SCULTA 指向的文件不存在：{}", path.display()));
    }

    let root = repo_root();
    let candidates = [
        root.join("vendor/sculta/target/release/sculta"),
        root.join("bin/sculta"),
        root.join("sculta"),
    ];
    for candidate in &candidates {
        if candidate.is_file() {
            return Ok(candidate.clone());
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("sculta");
            if sibling.is_file() {
                return Ok(sibling);
            }
        }
    }
    Err(format!(
        "找不到 Sculta 可执行文件：{}。请先按 AGENTS.md 编译。",
        candidates[0].display()
    ))
}

pub fn load_script(relative: &str) -> Result<String, String> {
    let path = repo_root().join(relative);
    fs::read_to_string(&path).map_err(|err| format!("无法读取 {}：{err}", path.display()))
}

pub fn prepare_script(script: &str) -> Result<String, EvalErr> {
    if let Some(message) = crate::assembly::helper_error(script) {
        return Err(EvalErr {
            engine_ms: 0.0,
            message,
        });
    }
    let prepared = if crate::assembly::has_helpers(script) {
        let probe = crate::connectivity::strip_float_intents(&crate::assembly::strip_helpers(script));
        let parts = eval_parts(&probe)?;
        crate::assembly::rewrite_helpers(script, &parts).map_err(|message| EvalErr {
            engine_ms: 0.0,
            message,
        })?
    } else {
        script.to_string()
    };
    Ok(crate::connectivity::strip_float_intents(&prepared))
}

pub fn render_view(script: &str, view: &str) -> Result<Vec<u8>, String> {
    if !matches!(view, "front" | "right" | "top" | "iso") {
        return Err(format!("不支持的视图 {view}"));
    }
    let prepared = prepare_script(script).map_err(|err| err.message)?;
    let sculta = find_sculta()?;
    let work = temp_dir();
    fs::create_dir_all(&work).map_err(|err| format!("无法创建临时目录：{err}"))?;
    let png_path = work.join("view.png");
    let png_text = png_path.to_str().ok_or_else(|| "渲染路径无效".to_string())?;
    let eval = run_sculta(
        &sculta,
        &[
            "eval",
            "--strict",
            "--scene",
            "--view",
            view,
            "--size",
            "640",
            "--render",
            png_text,
            "-",
        ],
        Some(&prepared),
    );
    let result = match eval {
        Ok(output) if output.status == 0 && png_path.is_file() => {
            fs::read(&png_path).map_err(|err| format!("无法读取渲染图：{err}"))
        }
        Ok(output) => Err(join_output(&output.stdout, &output.stderr)),
        Err(err) => Err(err),
    };
    let _ = fs::remove_dir_all(&work);
    result
}

pub fn evaluate(script: &str) -> Result<EvalOk, EvalErr> {
    let prepared = prepare_script(script)?;
    let mut ok = evaluate_prepared(&prepared)?;
    let warnings = crate::connectivity::floating_warnings(script, &ok.parts, &ok.glb, &ok.unit);
    if !warnings.is_empty() {
        ok.inspect_text.push_str("\n连通性警告：");
        for warning in &warnings {
            if let Some(message) = warning.get("message").and_then(Value::as_str) {
                let x = warning.get("x").and_then(Value::as_f64).unwrap_or(0.0);
                let y = warning.get("y").and_then(Value::as_f64).unwrap_or(0.0);
                let z = warning.get("z").and_then(Value::as_f64).unwrap_or(0.0);
                ok.inspect_text
                    .push_str(&format!("\n{message} @ ({x:.2}, {y:.2}, {z:.2})"));
            }
        }
    }
    ok.warnings = Value::Array(warnings);
    Ok(ok)
}

fn eval_parts(script: &str) -> Result<Value, EvalErr> {
    let sculta = find_sculta().map_err(|message| EvalErr {
        engine_ms: 0.0,
        message,
    })?;
    let eval = run_sculta(
        &sculta,
        &["eval", "--strict", "--scene", "--json", "-"],
        Some(script),
    )
    .map_err(|message| EvalErr {
        engine_ms: 0.0,
        message,
    })?;
    let eval_json = parse_json(&eval.stdout);
    let engine_ms = eval_json
        .as_ref()
        .and_then(|value| value.get("elapsed_ms"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if eval.status != 0 {
        let text = eval_message(eval_json.as_ref(), &eval.stdout, &eval.stderr);
        return Err(EvalErr {
            engine_ms,
            message: text,
        });
    }
    Ok(eval_json
        .and_then(|value| value.get("parts").cloned())
        .unwrap_or(Value::Null))
}

fn unit_from_text(text: &str) -> String {
    text.split_whitespace()
        .find_map(|token| token.strip_prefix("unit="))
        .unwrap_or("mm")
        .to_string()
}

fn evaluate_prepared(script: &str) -> Result<EvalOk, EvalErr> {
    let sculta = find_sculta().map_err(|message| EvalErr {
        engine_ms: 0.0,
        message,
    })?;
    let work = temp_dir();
    fs::create_dir_all(&work).map_err(|err| EvalErr {
        engine_ms: 0.0,
        message: format!("无法创建临时目录：{err}"),
    })?;
    let glb_path = work.join("scene.glb");

    let eval = run_sculta(
        &sculta,
        &[
            "eval",
            "--strict",
            "--scene",
            "--json",
            "--out",
            glb_path.to_str().unwrap(),
            "-",
        ],
        Some(script),
    )
    .map_err(|message| EvalErr {
        engine_ms: 0.0,
        message,
    })?;

    let eval_json = parse_json(&eval.stdout);
    let engine_ms = eval_json
        .as_ref()
        .and_then(|value| value.get("elapsed_ms"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let eval_text = eval_message(eval_json.as_ref(), &eval.stdout, &eval.stderr);

    if eval.status != 0 || !glb_path.is_file() {
        let _ = fs::remove_dir_all(&work);
        return Err(EvalErr {
            engine_ms,
            message: if eval_text.trim().is_empty() {
                join_output(&eval.stdout, &eval.stderr)
            } else {
                eval_text
            },
        });
    }

    let inspect = run_sculta(
        &sculta,
        &["inspect", "--json", glb_path.to_str().unwrap()],
        None,
    )
    .map_err(|message| EvalErr {
        engine_ms,
        message,
    })?;
    let inspect_json = parse_json(&inspect.stdout);
    let inspect_text = inspect_json
        .as_ref()
        .and_then(|value| value.get("text"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| join_output(&inspect.stdout, &inspect.stderr));
    let invariants = inspect_json
        .as_ref()
        .and_then(|value| value.get("invariants"));
    let triangles = invariants
        .and_then(|value| value.get("tris"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let vertices = invariants
        .and_then(|value| value.get("verts"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let glb = fs::read(&glb_path).map_err(|err| EvalErr {
        engine_ms,
        message: format!("无法读取导出的 GLB：{err}\n{inspect_text}"),
    })?;
    let _ = fs::remove_dir_all(&work);

    if inspect.status != 0 {
        return Err(EvalErr {
            engine_ms,
            message: inspect_text,
        });
    }

    let parts = eval_json
        .as_ref()
        .and_then(|value| value.get("parts"))
        .cloned()
        .unwrap_or(Value::Null);
    let unit = unit_from_text(&eval_text);

    Ok(EvalOk {
        glb,
        engine_ms,
        triangles,
        vertices,
        inspect_text,
        parts,
        warnings: Value::Array(Vec::new()),
        unit,
    })
}

struct ProcOut {
    status: i32,
    stdout: String,
    stderr: String,
}

fn run_sculta(bin: &Path, args: &[&str], stdin: Option<&str>) -> Result<ProcOut, String> {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("无法启动 {}：{err}", bin.display()))?;

    if let Some(script) = stdin {
        if let Some(mut pipe) = child.stdin.take() {
            pipe.write_all(script.as_bytes())
                .map_err(|err| format!("无法写入脚本：{err}"))?;
        }
    }

    let output = child
        .wait_with_output()
        .map_err(|err| format!("等待 Sculta 失败：{err}"))?;
    Ok(ProcOut {
        status: output.status.code().unwrap_or(1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn eval_message(eval_json: Option<&Value>, stdout: &str, stderr: &str) -> String {
    for key in ["text", "error"] {
        if let Some(text) = eval_json.and_then(|value| value.get(key)).and_then(Value::as_str) {
            if !text.trim().is_empty() {
                return text.to_string();
            }
        }
    }
    join_output(stdout, stderr)
}

fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text.trim()).ok()
}

fn join_output(stdout: &str, stderr: &str) -> String {
    match (stdout.trim().is_empty(), stderr.trim().is_empty()) {
        (true, true) => String::new(),
        (false, true) => stdout.trim().to_string(),
        (true, false) => stderr.trim().to_string(),
        (false, false) => format!("{}\n{}", stdout.trim(), stderr.trim()),
    }
}

fn temp_dir() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    env::temp_dir().join(format!("sculta-viewer-{nanos}"))
}
