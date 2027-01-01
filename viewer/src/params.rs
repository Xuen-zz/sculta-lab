use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

pub fn parse_top_params(script: &str) -> Vec<Param> {
    let mut params = Vec::new();
    for line in script.lines() {
        let trimmed = strip_comment(line).trim();
        if trimmed.is_empty() || trimmed.starts_with("units(") {
            continue;
        }
        if is_geometry_boundary(trimmed) {
            break;
        }
        if let Some((name, value)) = parse_numeric_assignment(trimmed) {
            if name.starts_with('_') {
                continue;
            }
            params.push(with_range(name, value));
        }
    }
    params
}

pub fn merge_ranges(current: &[Param], baseline: &[Param]) -> Vec<Param> {
    current
        .iter()
        .map(|param| {
            if let Some(base) = baseline.iter().find(|item| item.name == param.name) {
                Param {
                    name: param.name.clone(),
                    value: param.value,
                    min: base.min.min(param.value),
                    max: base.max.max(param.value),
                    step: base.step,
                }
            } else {
                param.clone()
            }
        })
        .collect()
}

pub fn params_json(params: &[Param]) -> Value {
    Value::Array(
        params
            .iter()
            .map(|param| {
                json!({
                    "name": param.name,
                    "value": param.value,
                    "min": param.min,
                    "max": param.max,
                    "step": param.step,
                })
            })
            .collect(),
    )
}

pub fn set_param(script: &str, name: &str, value: f64) -> Result<String, String> {
    let mut found = false;
    let mut lines: Vec<String> = script.lines().map(str::to_string).collect();
    for line in &mut lines {
        let trimmed = strip_comment(line).trim();
        if is_geometry_boundary(trimmed) {
            break;
        }
        if let Some((found_name, _)) = parse_numeric_assignment(trimmed) {
            if found_name == name {
                *line = replace_assignment_value(line, name, value);
                found = true;
                break;
            }
        }
    }
    if !found {
        return Err(format!("脚本顶部没有数值变量 {name}"));
    }
    let mut out = lines.join("\n");
    if script.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

fn with_range(name: String, value: f64) -> Param {
    let span = value.abs().max(1.0) * 0.5;
    let mut min = value - span;
    let mut max = value + span;
    if value > 0.0 {
        min = min.max(value * 0.2);
    }
    if value < 0.0 {
        max = max.min(value * 0.2);
    }
    if (max - min).abs() < 1e-9 {
        min = value - 1.0;
        max = value + 1.0;
    }
    let step = if value.abs() >= 100.0 {
        1.0
    } else if value.abs() >= 10.0 {
        0.5
    } else {
        0.1
    };
    Param {
        name,
        value,
        min,
        max,
        step,
    }
}

fn is_geometry_boundary(trimmed: &str) -> bool {
    if trimmed.starts_with("def ") {
        return true;
    }
    let Some((_, rhs)) = trimmed.split_once('=') else {
        return false;
    };
    let rhs = rhs.trim();
    rhs.contains('|')
        || rhs.contains("box(")
        || rhs.contains("cyl(")
        || rhs.contains("extrude")
        || rhs.contains("revolve")
        || rhs.contains("fillet")
        || rhs.contains("torus(")
        || rhs.contains("pipe(")
}

fn parse_numeric_assignment(trimmed: &str) -> Option<(String, f64)> {
    let (name, rhs) = trimmed.split_once('=')?;
    let name = name.trim();
    if name.is_empty()
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        || name.chars().next()?.is_ascii_digit()
    {
        return None;
    }
    let rhs = rhs.trim();
    if rhs.is_empty() {
        return None;
    }
    let value = rhs.parse::<f64>().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some((name.to_string(), value))
}

fn replace_assignment_value(line: &str, name: &str, value: f64) -> String {
    let comment = line.find('#').map(|idx| &line[idx..]).unwrap_or("");
    let indent: String = line.chars().take_while(|ch| ch.is_whitespace()).collect();
    let rendered = if (value - value.round()).abs() < 1e-9 && !line.contains('.') {
        format!("{}", value.round() as i64)
    } else {
        let mut text = format!("{value:.4}");
        while text.contains('.') && text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.push('0');
        }
        text
    };
    if comment.is_empty() {
        format!("{indent}{name} = {rendered}")
    } else {
        format!("{indent}{name} = {rendered}  {comment}")
    }
}

fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(idx) => &line[..idx],
        None => line,
    }
}
