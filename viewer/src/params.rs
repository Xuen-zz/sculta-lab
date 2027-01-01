use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub label: String,
    pub unit: String,
    pub group: String,
    pub declared: bool,
}

pub fn script_has_declarations(script: &str) -> bool {
    script.lines().any(|line| declaration_comment(line).is_some())
}

pub fn parse_top_params(script: &str) -> Vec<Param> {
    if script_has_declarations(script) {
        parse_declared_params(script)
    } else {
        parse_undeclared_top_params(script)
    }
}

fn parse_undeclared_top_params(script: &str) -> Vec<Param> {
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

fn parse_declared_params(script: &str) -> Vec<Param> {
    let mut params = Vec::new();
    for line in script.lines() {
        let Some(decl) = declaration_comment(line) else {
            continue;
        };
        let trimmed = strip_comment(line).trim();
        let Some((name, value)) = parse_numeric_assignment(trimmed) else {
            continue;
        };
        if name.starts_with('_') {
            continue;
        }
        let mut param = with_range(name.clone(), value);
        param.declared = true;
        param.label = decl.label.unwrap_or(name);
        param.unit = decl.unit.unwrap_or_default();
        param.group = decl.group.unwrap_or_else(|| "参数".to_string());
        if let Some(min) = decl.min {
            param.min = min;
        }
        if let Some(max) = decl.max {
            param.max = max;
        }
        if let Some(step) = decl.step {
            param.step = step;
        }
        if param.max < param.min {
            std::mem::swap(&mut param.min, &mut param.max);
        }
        params.push(param);
    }
    params
}

pub fn merge_ranges(current: &[Param], baseline: &[Param]) -> Vec<Param> {
    current
        .iter()
        .map(|param| {
            if param.declared {
                return param.clone();
            }
            if let Some(base) = baseline.iter().find(|item| item.name == param.name) {
                Param {
                    name: param.name.clone(),
                    value: param.value,
                    min: base.min.min(param.value),
                    max: base.max.max(param.value),
                    step: base.step,
                    label: param.label.clone(),
                    unit: param.unit.clone(),
                    group: param.group.clone(),
                    declared: false,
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
                    "label": param.label,
                    "unit": param.unit,
                    "group": param.group,
                    "declared": param.declared,
                })
            })
            .collect(),
    )
}

pub fn set_param(script: &str, name: &str, value: f64) -> Result<String, String> {
    let declared_only = script_has_declarations(script);
    if declared_only {
        let declared = parse_declared_params(script);
        let Some(param) = declared.iter().find(|item| item.name == name) else {
            return Err(format!("{name} 不是已声明的参数"));
        };
        if value < param.min || value > param.max {
            return Err(format!(
                "{name} 超出声明范围 {} 到 {}",
                param.min, param.max
            ));
        }
    }

    let mut found = false;
    let mut lines: Vec<String> = script.lines().map(str::to_string).collect();
    for line in &mut lines {
        let trimmed = strip_comment(line).trim();
        if !declared_only && is_geometry_boundary(trimmed) {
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
        return Err(if declared_only {
            format!("脚本里没有已声明参数 {name}")
        } else {
            format!("脚本顶部没有数值变量 {name}")
        });
    }
    let mut out = lines.join("\n");
    if script.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

struct Declaration {
    label: Option<String>,
    unit: Option<String>,
    group: Option<String>,
    min: Option<f64>,
    max: Option<f64>,
    step: Option<f64>,
}

fn declaration_comment(line: &str) -> Option<Declaration> {
    let comment = comment_text(line)?;
    let trimmed = comment.trim();
    let rest = trimmed.strip_prefix("param")?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let mut decl = Declaration {
        label: None,
        unit: None,
        group: None,
        min: None,
        max: None,
        step: None,
    };
    for (key, value) in parse_attrs(rest) {
        match key.as_str() {
            "label" => decl.label = Some(value),
            "unit" => decl.unit = Some(value),
            "group" => decl.group = Some(value),
            "min" => decl.min = value.parse().ok(),
            "max" => decl.max = value.parse().ok(),
            "step" => decl.step = value.parse().ok(),
            _ => {}
        }
    }
    Some(decl)
}

fn parse_attrs(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
            i += 1;
        }
        if start == i || i >= chars.len() || chars[i] != '=' {
            break;
        }
        let key: String = chars[start..i].iter().collect();
        i += 1;
        let value = if i < chars.len() && chars[i] == '"' {
            i += 1;
            let value_start = i;
            while i < chars.len() && chars[i] != '"' {
                i += 1;
            }
            let value: String = chars[value_start..i].iter().collect();
            if i < chars.len() {
                i += 1;
            }
            value
        } else {
            let value_start = i;
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            chars[value_start..i].iter().collect()
        };
        out.push((key, value));
    }
    out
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
        label: name.clone(),
        name,
        value,
        min,
        max,
        step,
        unit: String::new(),
        group: "未声明".to_string(),
        declared: false,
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
    let comment = comment_start(line)
        .map(|idx| &line[idx..])
        .unwrap_or("");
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
    match comment_start(line) {
        Some(idx) => &line[..idx],
        None => line,
    }
}

fn comment_text(line: &str) -> Option<&str> {
    comment_start(line).map(|idx| &line[idx + 1..])
}

fn comment_start(line: &str) -> Option<usize> {
    let mut in_string = false;
    let mut chars = line.char_indices();
    while let Some((idx, ch)) = chars.next() {
        if ch == '"' {
            in_string = !in_string;
        } else if ch == '#' && !in_string {
            return Some(idx);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_params_hide_undeclared_numbers() {
        let script = "units(\"mm\")\nw = 136.0  # param label=\"宽度\" unit=mm min=80 max=200 step=1 group=\"外形\"\nrear_x = 12.0\n";
        let params = parse_top_params(script);
        assert_eq!(params.len(), 1);
        assert_eq!(params[0].name, "w");
        assert_eq!(params[0].label, "宽度");
        assert_eq!(params[0].group, "外形");
        assert!(params[0].declared);
    }

    #[test]
    fn undeclared_scripts_keep_top_literals() {
        let script = "units(\"mm\")\nw = 10\nrear_x = 4\npart = box(1, 1, 1)\n";
        let params = parse_top_params(script);
        assert_eq!(params.len(), 2);
        assert!(!params[0].declared);
        assert_eq!(params[0].group, "未声明");
    }
}
