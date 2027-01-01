use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub url: String,
    pub key: String,
    pub model: String,
    pub source: String,
}

pub fn llm_endpoint() -> Option<Endpoint> {
    endpoint(
        "SCULTA_LLM_URL",
        "SCULTA_LLM_KEY",
        "SCULTA_LLM_MODEL",
        None,
    )
    .or_else(|| {
        endpoint(
            "OPENAI_BASE_URL",
            "OPENAI_API_KEY",
            "OPENAI_MODEL",
            Some("https://api.openai.com/v1"),
        )
    })
    .or_else(|| {
        endpoint(
            "XAI_BASE_URL",
            "XAI_API_KEY",
            "XAI_MODEL",
            Some("https://api.x.ai/v1"),
        )
    })
}

pub fn vlm_endpoint() -> Option<Endpoint> {
    endpoint(
        "SCULTA_VLM_URL",
        "SCULTA_VLM_KEY",
        "SCULTA_VLM_MODEL",
        None,
    )
    .or_else(|| {
        endpoint(
            "OPENAI_BASE_URL",
            "OPENAI_API_KEY",
            "OPENAI_VLM_MODEL",
            Some("https://api.openai.com/v1"),
        )
    })
    .or_else(|| {
        endpoint(
            "XAI_BASE_URL",
            "XAI_API_KEY",
            "XAI_VLM_MODEL",
            Some("https://api.x.ai/v1"),
        )
    })
}

pub fn config_json() -> Value {
    let llm = llm_endpoint();
    let vlm = vlm_endpoint();
    json!({
        "llm_ready": llm.is_some(),
        "vlm_ready": vlm.is_some(),
        "llm_source": llm.as_ref().map(|item| item.source.clone()),
        "vlm_source": vlm.as_ref().map(|item| item.source.clone()),
        "reads": [
            "SCULTA_LLM_URL",
            "SCULTA_LLM_KEY",
            "SCULTA_LLM_MODEL",
            "SCULTA_VLM_URL",
            "SCULTA_VLM_KEY",
            "SCULTA_VLM_MODEL",
            "OPENAI_API_KEY",
            "OPENAI_BASE_URL",
            "OPENAI_MODEL",
            "OPENAI_VLM_MODEL",
            "XAI_API_KEY",
            "XAI_BASE_URL",
            "XAI_MODEL",
            "XAI_VLM_MODEL"
        ],
        "message": config_message(llm.is_some(), vlm.is_some()),
    })
}

pub fn config_message(llm_ready: bool, vlm_ready: bool) -> String {
    let mut parts = Vec::new();
    if llm_ready {
        parts.push("语言模型已配置，可以根据提示词生成脚本。".to_string());
    } else {
        parts.push(
            "生成脚本需要环境变量。请设置 SCULTA_LLM_URL、SCULTA_LLM_KEY 和 SCULTA_LLM_MODEL，或设置 OPENAI_API_KEY 与 OPENAI_MODEL，或设置 XAI_API_KEY 与 XAI_MODEL。当前没有可用的语言模型，未生成脚本。"
                .to_string(),
        );
    }
    if vlm_ready {
        parts.push("视觉模型已配置，可以复查四视图。".to_string());
    } else {
        parts.push(
            "视觉复查需要环境变量。请设置 SCULTA_VLM_URL、SCULTA_VLM_KEY 和 SCULTA_VLM_MODEL，或设置 OPENAI_API_KEY 与 OPENAI_VLM_MODEL，或设置 XAI_API_KEY 与 XAI_VLM_MODEL。当前没有可用的视觉模型。"
                .to_string(),
        );
    }
    parts.join(" ")
}

pub fn generate_script(prompt: &str, current_script: &str) -> Result<String, String> {
    let endpoint = llm_endpoint().ok_or_else(|| config_message(false, vlm_endpoint().is_some()))?;
    let content = chat(
        &endpoint,
        "你在为 Sculta 写建模脚本。只输出脚本本身，不要解释，不要使用 Markdown 代码块。单位用毫米，Z 向上。每个零件赋给一个名字。",
        &format!(
            "提示词：\n{prompt}\n\n当前脚本，仅供参考：\n{current_script}"
        ),
        None,
    )?;
    let script = strip_fence(&content);
    if script.trim().is_empty() {
        return Err("语言模型没有返回脚本".to_string());
    }
    Ok(script)
}

pub fn rewrite_script(prompt: &str, script: &str, reason: &str) -> Result<String, String> {
    let endpoint = llm_endpoint().ok_or_else(|| "没有可用的语言模型，不能改写脚本。".to_string())?;
    let content = chat(
        &endpoint,
        "你在修改一份 Sculta 脚本。只输出修改后的完整脚本，不要解释，不要使用 Markdown 代码块。",
        &format!("提示词：\n{prompt}\n\n需要处理的问题：\n{reason}\n\n当前脚本：\n{script}"),
        None,
    )?;
    let script = strip_fence(&content);
    if script.trim().is_empty() {
        return Err("语言模型没有返回改写后的脚本".to_string());
    }
    Ok(script)
}

pub fn review_views(prompt: &str, views: &HashMap<String, Vec<u8>>) -> Result<(bool, String), String> {
    let endpoint = vlm_endpoint().ok_or_else(|| {
        "视觉复查未能调用 VLM：当前环境没有可用的视觉模型。".to_string()
    })?;
    let mut images = Vec::new();
    for name in ["front", "right", "top", "iso"] {
        let png = views
            .get(name)
            .ok_or_else(|| format!("缺少{name}视图"))?;
        images.push((name.to_string(), encode_base64(png)));
    }
    let content = chat(
        &endpoint,
        "你在复查 Sculta 模型的四视图。只输出 JSON：{\"verdict\":\"pass\" 或 \"revise\",\"critique\":\"...\"}。",
        &format!("提示词：\n{prompt}\n请根据前视、右视、顶视和 ISO 判断模型是否符合提示词。"),
        Some(&images),
    )?;
    if let Ok(value) = serde_json::from_str::<Value>(strip_fence(&content).trim()) {
        let verdict = value
            .get("verdict")
            .and_then(Value::as_str)
            .unwrap_or("revise");
        let critique = value
            .get("critique")
            .and_then(Value::as_str)
            .unwrap_or(content.trim())
            .to_string();
        return Ok((verdict == "revise", critique));
    }
    Ok((true, content))
}

fn endpoint(
    url_key: &str,
    key_key: &str,
    model_key: &str,
    default_url: Option<&str>,
) -> Option<Endpoint> {
    let key = nonempty(key_key)?;
    let model = nonempty(model_key)?;
    let url = nonempty(url_key).or_else(|| default_url.map(str::to_string))?;
    Some(Endpoint {
        url,
        key,
        model,
        source: format!("{key_key}+{model_key}"),
    })
}

fn nonempty(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn chat(
    endpoint: &Endpoint,
    system: &str,
    user: &str,
    images: Option<&[(String, String)]>,
) -> Result<String, String> {
    let user_content = if let Some(images) = images {
        let mut parts = vec![json!({"type": "text", "text": user})];
        for (name, data) in images {
            parts.push(json!({
                "type": "text",
                "text": name,
            }));
            parts.push(json!({
                "type": "image_url",
                "image_url": { "url": format!("data:image/png;base64,{data}") }
            }));
        }
        Value::Array(parts)
    } else {
        Value::String(user.to_string())
    };
    let body = json!({
        "model": endpoint.model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user_content}
        ]
    });
    let response = post_json(&chat_url(&endpoint.url), &endpoint.key, &body)?;
    response
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| "模型响应里没有文本".to_string())
}

fn chat_url(base: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/chat/completions")
    }
}

fn post_json(url: &str, key: &str, body: &Value) -> Result<Value, String> {
    let dir = temp_dir();
    fs::create_dir_all(&dir).map_err(|err| format!("无法创建临时目录：{err}"))?;
    let body_path = dir.join("body.json");
    let header_path = dir.join("header.txt");
    let result = (|| {
        fs::write(&body_path, body.to_string()).map_err(|err| format!("无法写入请求：{err}"))?;
        let mut header = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&header_path)
            .map_err(|err| format!("无法写入请求头：{err}"))?;
        writeln!(header, "Authorization: Bearer {key}")
            .map_err(|err| format!("无法写入请求头：{err}"))?;
        let output = Command::new("curl")
            .args([
                "-sS",
                "--max-time",
                "120",
                "-H",
                &format!("@{}", header_path.display()),
                "-H",
                "Content-Type: application/json",
                "--data",
                &format!("@{}", body_path.display()),
                url,
            ])
            .output()
            .map_err(|err| format!("无法启动 curl：{err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("模型请求失败：{}", stderr.trim()));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str(text.trim()).map_err(|_| "模型响应不是 JSON".to_string())
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

fn strip_fence(text: &str) -> String {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed.to_string();
    };
    let rest = rest
        .strip_prefix("sculta")
        .or_else(|| rest.strip_prefix("json"))
        .unwrap_or(rest)
        .trim_start_matches('\n');
    rest.strip_suffix("```").unwrap_or(rest).trim().to_string()
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 63) as usize] as char);
        out.push(TABLE[((triple >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn temp_dir() -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|item| item.as_nanos())
        .unwrap_or(0);
    env::temp_dir().join(format!("sculta-model-{nanos}"))
}
