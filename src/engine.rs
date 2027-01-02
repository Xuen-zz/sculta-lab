use crate::lint::{self, LintWarning};
use crate::paths::{repo_root, sculta_bin};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub struct EngineRun {
    pub output: Output,
    pub lint_warnings: Vec<LintWarning>,
    pub prelude_lines: u32,
}

pub fn eval_scene(
    script_path: &Path,
    script_text: &str,
    work_dir: &Path,
    glb: &Path,
    preview: &Path,
) -> Result<EngineRun, String> {
    let bin = sculta_bin();
    if !bin.is_file() {
        return Err(format!(
            "pinned sculta binary not found at {}. Build vendor/sculta first.",
            bin.display()
        ));
    }

    let lint_warnings = lint::lint_script_with_options(script_text, true);
    let prepared = prepare_eval_script(script_path, script_text, work_dir)?;

    let output = Command::new(&bin)
        .args([
            "eval",
            "--strict",
            "--scene",
            "--json",
            "--game-ready",
            "--align-root-base",
            "--bake-textures",
            "--view",
            "quad",
            "--size",
            "1024",
            "--out",
        ])
        .arg(glb)
        .arg("--render")
        .arg(preview)
        .arg(&prepared.path)
        .output()
        .map_err(|e| format!("failed to run {}: {e}", bin.display()))?;

    if prepared.ephemeral {
        let _ = std::fs::remove_file(&prepared.path);
    }

    Ok(EngineRun {
        output,
        lint_warnings,
        prelude_lines: prepared.prelude_lines,
    })
}

struct PreparedScript {
    path: PathBuf,
    prelude_lines: u32,
    ephemeral: bool,
}

fn prepare_eval_script(
    script_path: &Path,
    script_text: &str,
    work_dir: &Path,
) -> Result<PreparedScript, String> {
    let prelude_path = repo_root().join("assets/game_prelude.sculta");
    let prelude = std::fs::read_to_string(&prelude_path).map_err(|e| {
        format!(
            "cannot read game prelude {}: {e}",
            prelude_path.display()
        )
    })?;
    let prelude_lines = prelude.lines().count() as u32;
    let mut combined = prelude;
    if !combined.ends_with('\n') {
        combined.push('\n');
    }
    combined.push_str(script_text);
    if !combined.ends_with('\n') {
        combined.push('\n');
    }

    let sibling = script_path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty() && dir.is_dir() && script_path.is_file())
        .map(|dir| dir.join(format!(".game_sculta_eval_{}.sculta", std::process::id())));

    let (path, ephemeral) = if let Some(path) = sibling {
        (path, true)
    } else {
        (work_dir.join("eval.sculta"), false)
    };

    std::fs::write(&path, combined)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(PreparedScript {
        path,
        prelude_lines,
        ephemeral,
    })
}

pub fn remap_user_line(line: Option<u32>, prelude_lines: u32) -> Option<u32> {
    match line {
        Some(n) if n > prelude_lines => Some(n - prelude_lines),
        Some(_) => None,
        None => None,
    }
}

pub fn inspect_glb(glb: &Path) -> Result<Output, String> {
    let bin = sculta_bin();
    Command::new(&bin)
        .args(["inspect", "--json"])
        .arg(glb)
        .output()
        .map_err(|e| format!("failed to inspect {}: {e}", glb.display()))
}

pub fn engine_version() -> Result<String, String> {
    let bin = sculta_bin();
    let output = Command::new(&bin)
        .arg("--version")
        .output()
        .map_err(|e| format!("failed to run {}: {e}", bin.display()))?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn parse_json_stdout(stdout: &[u8]) -> Option<serde_json::Value> {
    let text = String::from_utf8_lossy(stdout);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    serde_json::from_str(trimmed).ok().or_else(|| {
        trimmed
            .lines()
            .rev()
            .find_map(|line| serde_json::from_str(line.trim()).ok())
    })
}
