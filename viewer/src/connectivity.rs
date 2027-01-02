use serde_json::{json, Value};
use std::collections::HashMap;

pub fn floating_warnings(script: &str, parts: &Value, glb: &[u8], unit: &str) -> Vec<Value> {
    let Some(map) = parts.as_object() else {
        return Vec::new();
    };
    let declared = declared_floating(script);
    let tol = if unit == "m" { 0.0005 } else { 0.5 };
    let mut boxes = Vec::new();
    if let Ok(bounds) = crate::faces::mesh_bounds(glb, unit) {
        for bound in bounds {
            let volume = (bound.max[0] - bound.min[0]).abs()
                * (bound.max[1] - bound.min[1]).abs()
                * (bound.max[2] - bound.min[2]).abs();
            boxes.push((bound.name, bound.min, bound.max, 1, volume));
        }
    }
    if boxes.is_empty() {
        for (name, part) in map {
            let min = read_vec(part.get("bbox_min"));
            let max = read_vec(part.get("bbox_max"));
            let components = part.get("components").and_then(Value::as_u64).unwrap_or(1);
            let volume = part.get("volume").and_then(Value::as_f64).unwrap_or(0.0);
            boxes.push((name.clone(), min, max, components, volume));
        }
    }

    let mut warnings = Vec::new();
    for (name, part) in map {
        let components = part.get("components").and_then(Value::as_u64).unwrap_or(1);
        if components > 1 && !is_declared(&declared, name) {
            let min = read_vec(part.get("bbox_min"));
            let max = read_vec(part.get("bbox_max"));
            warnings.push(warning(
                name,
                center(min, max),
                &format!("零件 {name} 含有 {components} 个未声明的分离壳体"),
            ));
        }
    }

    if boxes.len() < 2 {
        return warnings;
    }

    let mut parent: Vec<usize> = (0..boxes.len()).collect();
    for i in 0..boxes.len() {
        for j in (i + 1)..boxes.len() {
            if aabb_gap(boxes[i].1, boxes[i].2, boxes[j].1, boxes[j].2) <= tol {
                union(&mut parent, i, j);
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for index in 0..boxes.len() {
        groups.entry(find(&mut parent, index)).or_default().push(index);
    }
    let main = groups
        .values()
        .max_by(|a, b| {
            let volume = |group: &Vec<usize>| group.iter().map(|index| boxes[*index].4).sum::<f64>();
            volume(a)
                .partial_cmp(&volume(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .cloned()
        .unwrap_or_default();
    for group in groups.values() {
        if group.len() == main.len() && group.iter().all(|index| main.contains(index)) {
            continue;
        }
        for index in group {
            let (name, min, max, _, _) = &boxes[*index];
            if is_declared(&declared, name) {
                continue;
            }
            warnings.push(warning(
                name,
                center(*min, *max),
                &format!("未声明的漂浮壳体 {name}"),
            ));
        }
    }
    warnings
}

fn warning(part: &str, xyz: [f64; 3], message: &str) -> Value {
    json!({
        "part": part,
        "x": xyz[0],
        "y": xyz[1],
        "z": xyz[2],
        "message": message,
    })
}

pub fn strip_float_intents(script: &str) -> String {
    let mut out = String::new();
    for line in script.lines() {
        let stripped = line
            .replace("| intent(\"floating\")", "")
            .replace("| intent(\"float\")", "")
            .replace("intent(\"floating\") |", "")
            .replace("intent(\"float\") |", "")
            .replace("intent(\"floating\")", "")
            .replace("intent(\"float\")", "");
        out.push_str(&stripped);
        out.push('\n');
    }
    out
}

fn declared_floating(script: &str) -> HashMap<String, bool> {
    let mut declared = HashMap::new();
    let mut current: Option<String> = None;
    for line in script.lines() {
        let trimmed = strip_comment(line).trim();
        if let Some((name, _)) = trimmed.split_once('=') {
            let name = name.trim();
            if !name.is_empty() && !name.contains(' ') {
                current = Some(name.to_string());
            }
        }
        if let Some(name) = inst_name(trimmed) {
            current = Some(name);
        }
        let marks_float = line.contains("intent(\"floating\")")
            || line.contains("intent(\"float\")")
            || line.contains("# floating")
            || line.contains("# float");
        if marks_float {
            if let Some(name) = &current {
                declared.insert(name.clone(), true);
            }
        }
    }
    declared
}

fn inst_name(line: &str) -> Option<String> {
    let key = "name=\"";
    let start = line.find(key)? + key.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    let name = rest[..end].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn is_declared(declared: &HashMap<String, bool>, name: &str) -> bool {
    if declared.contains_key(name) {
        return true;
    }
    declared.keys().any(|prefix| {
        name.starts_with(prefix)
            && name.as_bytes().get(prefix.len()) == Some(&b'_')
            && name[prefix.len() + 1..].chars().all(|ch| ch.is_ascii_digit())
    })
}

fn read_vec(value: Option<&Value>) -> [f64; 3] {
    let items = value.and_then(Value::as_array);
    [
        items.and_then(|v| v.first()).and_then(Value::as_f64).unwrap_or(0.0),
        items.and_then(|v| v.get(1)).and_then(Value::as_f64).unwrap_or(0.0),
        items.and_then(|v| v.get(2)).and_then(Value::as_f64).unwrap_or(0.0),
    ]
}

fn center(min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ]
}

fn aabb_gap(amin: [f64; 3], amax: [f64; 3], bmin: [f64; 3], bmax: [f64; 3]) -> f64 {
    let mut gap = 0.0;
    for axis in 0..3 {
        if amax[axis] < bmin[axis] {
            gap += (bmin[axis] - amax[axis]).powi(2);
        } else if bmax[axis] < amin[axis] {
            gap += (amin[axis] - bmax[axis]).powi(2);
        }
    }
    gap.sqrt()
}

fn find(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let ra = find(parent, a);
    let rb = find(parent, b);
    if ra != rb {
        parent[rb] = ra;
    }
}

fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(idx) => &line[..idx],
        None => line,
    }
}
