use crate::bridge::repo_root;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const REPO_URL: &str = "https://github.com/Xuen-zz/sculta-lab.git";

pub fn update_from_github() -> Value {
    match update_inner() {
        Ok(value) => value,
        Err(err) => json!({ "ok": false, "error": err }),
    }
}

fn update_inner() -> Result<Value, String> {
    let root = repo_root();
    let cache = update_cache_dir(&root);
    fetch_repo(&cache)?;
    let reference = choose_ref(&cache)?;
    checkout_ref(&cache, &reference)?;
    let commit = git_output(&cache, &["rev-parse", "HEAD"])?;

    let mut replaced = Vec::new();
    let web_src = cache.join("viewer/web");
    let web_dst = root.join("viewer/web");
    if web_src.join("index.html").is_file() {
        copy_dir_replace(&web_src, &web_dst)?;
        replaced.push("viewer/web".to_string());
    }

    let models_src = cache.join("models");
    let models_dst = root.join("models");
    fs::create_dir_all(&models_dst).map_err(|err| format!("无法创建 models：{err}"))?;
    let before = list_model_dirs(&models_dst);
    let pulled = list_model_dirs(&models_src);
    if models_src.is_dir() {
        merge_models(&models_src, &models_dst, &mut replaced)?;
    }
    let kept_user_models: Vec<String> = before
        .into_iter()
        .filter(|name| !pulled.iter().any(|item| item == name))
        .map(|name| format!("models/{name}"))
        .collect();

    Ok(json!({
        "ok": true,
        "repo": "https://github.com/Xuen-zz/sculta-lab",
        "ref": reference,
        "commit": commit.trim(),
        "replaced": replaced,
        "kept_user_models": kept_user_models,
        "unchanged": [
            "bin/sculta-viewer",
            "bin/game-sculta",
            "bin/sculta",
            "sculta.wasm",
            "vendor/sculta engine binaries"
        ],
        "note": "更新会拉取 GitHub 仓库并刷新查看器页面和仓库里的模型脚本。用户自己加的 models 目录会留下。已编译的程序和 WASM 要等安装新的应用包才会换成新构建。请重新载入页面。"
    }))
}

fn update_cache_dir(root: &Path) -> PathBuf {
    root.parent()
        .map(|parent| parent.join("update-src"))
        .unwrap_or_else(|| root.join(".update-src"))
}

fn fetch_repo(cache: &Path) -> Result<(), String> {
    if cache.join(".git").is_dir() {
        git(cache, &["remote", "set-url", "origin", REPO_URL])?;
        git(cache, &["fetch", "--tags", "--prune", "origin"])?;
        return Ok(());
    }
    if cache.exists() {
        fs::remove_dir_all(cache).map_err(|err| format!("无法清理更新缓存：{err}"))?;
    }
    if let Some(parent) = cache.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("无法创建更新目录：{err}"))?;
    }
    let status = Command::new("git")
        .args(["clone", "--", REPO_URL])
        .arg(cache)
        .status()
        .map_err(|err| format!("无法启动 git：{err}"))?;
    if !status.success() {
        return Err("git clone 失败。请确认这台 Mac 能访问 GitHub，并且已安装 git。".to_string());
    }
    git(cache, &["fetch", "--tags", "origin"])?;
    Ok(())
}

fn choose_ref(cache: &Path) -> Result<String, String> {
    let tags = git_output(cache, &["tag", "--list", "v*", "--sort=-v:refname"])?;
    if let Some(tag) = tags.lines().map(str::trim).find(|line| !line.is_empty()) {
        return Ok(tag.to_string());
    }
    Err("GitHub 仓库还没有 v* 发布标签。更新不会改用 main，以免覆盖当前应用文件。".to_string())
}

fn checkout_ref(cache: &Path, reference: &str) -> Result<(), String> {
    git(cache, &["checkout", "--force", reference])?;
    if reference.starts_with("origin/") {
        let _ = git(cache, &["reset", "--hard", reference]);
    }
    Ok(())
}

fn merge_models(src: &Path, dst: &Path, replaced: &mut Vec<String>) -> Result<(), String> {
    for entry in fs::read_dir(src).map_err(|err| format!("无法读取更新里的 models：{err}"))? {
        let entry = entry.map_err(|err| format!("无法读取模型目录：{err}"))?;
        let name = entry.file_name();
        let from = entry.path();
        let to = dst.join(&name);
        if from.is_dir() {
            copy_dir_replace(&from, &to)?;
            replaced.push(format!("models/{}", name.to_string_lossy()));
        } else if from.is_file() {
            fs::copy(&from, &to).map_err(|err| format!("无法复制 {}：{err}", from.display()))?;
            replaced.push(format!("models/{}", name.to_string_lossy()));
        }
    }
    Ok(())
}

fn copy_dir_replace(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|err| format!("无法创建 {}：{err}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|err| format!("无法读取 {}：{err}", src.display()))? {
        let entry = entry.map_err(|err| format!("无法读取目录项：{err}"))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_replace(&from, &to)?;
        } else if from.is_file() {
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|err| format!("无法创建目录：{err}"))?;
            }
            fs::copy(&from, &to).map_err(|err| format!("无法复制 {}：{err}", from.display()))?;
        }
    }
    Ok(())
}

fn list_model_dirs(models: &Path) -> Vec<String> {
    let mut names = Vec::new();
    let Ok(entries) = fs::read_dir(models) else {
        return names;
    };
    for entry in entries.flatten() {
        if entry.path().is_dir() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    names
}

fn git(dir: &Path, args: &[&str]) -> Result<(), String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|err| format!("无法运行 git：{err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "git {} 失败：{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn git_output(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|err| format!("无法运行 git：{err}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "git {} 失败：{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}
