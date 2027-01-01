use serde_json::{json, Value};
use std::collections::HashMap;

const VIEW_NAMES: [&str; 4] = ["front", "right", "top", "iso"];

#[derive(Clone, Debug)]
pub struct Round {
    pub id: u64,
    pub prompt: String,
    pub script: String,
    pub ok: bool,
    pub error: String,
    pub inspect_text: String,
    pub engine_ms: f64,
    pub triangles: u64,
    pub vertices: u64,
    pub llm_note: String,
    pub review: String,
    pub critique: String,
    pub retry_used: bool,
    pub views: HashMap<String, Vec<u8>>,
}

#[derive(Default)]
pub struct Timeline {
    next_id: u64,
    rounds: Vec<Round>,
}

impl Timeline {
    pub fn push(&mut self, mut round: Round) -> Round {
        self.next_id += 1;
        round.id = self.next_id;
        self.rounds.push(round.clone());
        round
    }

    pub fn attach_views(&mut self, id: u64, views: HashMap<String, Vec<u8>>) -> Result<Round, String> {
        let round = self
            .rounds
            .iter_mut()
            .find(|round| round.id == id)
            .ok_or_else(|| format!("找不到第 {id} 轮"))?;
        if !round.ok {
            return Err("这一轮 inspect 未通过，不能保存四视图".to_string());
        }
        for name in VIEW_NAMES {
            let png = views
                .get(name)
                .ok_or_else(|| format!("缺少{name}视图"))?;
            if !png.starts_with(b"\x89PNG") {
                return Err(format!("{name} 不是 PNG"));
            }
        }
        round.views = views;
        Ok(round.clone())
    }

    pub fn replace(&mut self, round: Round) -> Result<Round, String> {
        let slot = self
            .rounds
            .iter_mut()
            .find(|item| item.id == round.id)
            .ok_or_else(|| format!("找不到第 {} 轮", round.id))?;
        *slot = round.clone();
        Ok(round)
    }

    pub fn view_png(&self, id: u64, name: &str) -> Option<Vec<u8>> {
        self.rounds
            .iter()
            .find(|round| round.id == id)
            .and_then(|round| round.views.get(name).cloned())
    }

    pub fn summary(&self) -> Value {
        json!({
            "rounds": self.rounds.iter().map(round_json).collect::<Vec<_>>(),
        })
    }
}

pub fn review_note(inspected: bool) -> String {
    if inspected {
        "inspect 已通过。视觉复查未能调用 VLM：当前环境没有可用的视觉模型。".to_string()
    } else {
        "inspect 未通过，已拒绝。未进入四视图和视觉复查。".to_string()
    }
}

pub fn round_json(round: &Round) -> Value {
    json!({
        "id": round.id,
        "prompt": round.prompt,
        "script": round.script,
        "ok": round.ok,
        "error": round.error,
        "inspect_text": round.inspect_text,
        "engine_ms": round.engine_ms,
        "triangles": round.triangles,
        "vertices": round.vertices,
        "llm_note": round.llm_note,
        "review": round.review,
        "critique": round.critique,
        "retry_used": round.retry_used,
        "views": VIEW_NAMES.iter().filter(|name| round.views.contains_key(**name)).copied().collect::<Vec<_>>(),
    })
}

pub fn decode_png_data_url(value: &str) -> Result<Vec<u8>, String> {
    let payload = value
        .strip_prefix("data:image/png;base64,")
        .ok_or_else(|| "视图不是 PNG data URL".to_string())?;
    decode_base64(payload)
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut values = Vec::new();
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' => continue,
            _ => return Err("视图 base64 无效".to_string()),
        };
        values.push(value);
    }
    let mut out = Vec::with_capacity(values.len() * 3 / 4);
    for chunk in values.chunks(4) {
        if chunk.len() < 2 {
            return Err("视图 base64 不完整".to_string());
        }
        out.push((chunk[0] << 2) | (chunk[1] >> 4));
        if chunk.len() > 2 {
            out.push((chunk[1] << 4) | (chunk[2] >> 2));
        }
        if chunk.len() > 3 {
            out.push((chunk[2] << 6) | chunk[3]);
        }
    }
    Ok(out)
}
