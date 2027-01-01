use crate::paths::sculta_bin;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub struct EngineRun {
    pub output: Output,
}

pub fn eval_scene(script: &Path, glb: &Path, preview: &Path) -> Result<EngineRun, String> {
    let bin = sculta_bin();
    if !bin.is_file() {
        return Err(format!(
            "pinned sculta binary not found at {}. Build vendor/sculta first.",
            bin.display()
        ));
    }
    let output = Command::new(&bin)
        .args([
            "eval", "--strict", "--scene", "--json", "--view", "quad", "--size", "1024", "--out",
        ])
        .arg(glb)
        .arg("--render")
        .arg(preview)
        .arg(script)
        .output()
        .map_err(|e| format!("failed to run {}: {e}", bin.display()))?;
    Ok(EngineRun { output })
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

pub fn display_path(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| PathBuf::from(path))
        .display()
        .to_string()
}
