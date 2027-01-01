use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug)]
struct BBox {
    min: [f64; 3],
    max: [f64; 3],
}

impl BBox {
    fn center(&self) -> [f64; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }

    fn translate(&mut self, delta: [f64; 3]) {
        for axis in 0..3 {
            self.min[axis] += delta[axis];
            self.max[axis] += delta[axis];
        }
    }

    fn face_value(&self, face: Face) -> f64 {
        match face {
            Face::Left => self.min[0],
            Face::Right => self.max[0],
            Face::Front => self.min[1],
            Face::Back => self.max[1],
            Face::Bottom => self.min[2],
            Face::Top => self.max[2],
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Face {
    Top,
    Bottom,
    Front,
    Back,
    Left,
    Right,
}

impl Face {
    fn parse(name: &str) -> Result<Self, String> {
        match name {
            "top" => Ok(Self::Top),
            "bottom" => Ok(Self::Bottom),
            "front" => Ok(Self::Front),
            "back" => Ok(Self::Back),
            "left" => Ok(Self::Left),
            "right" => Ok(Self::Right),
            other => Err(format!("未知面名 {other}")),
        }
    }

    fn axis(self) -> usize {
        match self {
            Self::Left | Self::Right => 0,
            Self::Front | Self::Back => 1,
            Self::Bottom | Self::Top => 2,
        }
    }

    fn outward(self) -> f64 {
        match self {
            Self::Right | Self::Back | Self::Top => 1.0,
            Self::Left | Self::Front | Self::Bottom => -1.0,
        }
    }
}

#[derive(Clone, Debug)]
enum Helper {
    AlignFace {
        moving: String,
        target: String,
        moving_face: Face,
        target_face: Face,
        gap: f64,
    },
    AlignAxis {
        moving: String,
        target: String,
        axis: usize,
    },
    StackOn {
        moving: String,
        target: String,
        gap: f64,
    },
}

pub fn has_helpers(script: &str) -> bool {
    script.lines().any(|line| parse_helper(line).is_some())
}

pub fn strip_helpers(script: &str) -> String {
    let mut out = String::new();
    for line in script.lines() {
        if parse_helper(line).is_some() {
            out.push_str("# phase3 helper stripped\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

pub fn rewrite_helpers(script: &str, parts: &Value) -> Result<String, String> {
    let mut boxes = boxes_from_parts(parts)?;
    let mut generated = Vec::new();
    for line in script.lines() {
        let Some(helper) = parse_helper(line) else {
            continue;
        };
        let (moving, delta) = apply_helper(&helper, &boxes)?;
        let bbox = boxes
            .get_mut(&moving)
            .ok_or_else(|| format!("找不到零件 {moving}"))?;
        bbox.translate(delta);
        generated.push(format!(
            "{moving} = {moving} | move({:.6}, {:.6}, {:.6})",
            delta[0], delta[1], delta[2]
        ));
    }
    let mut out = strip_helpers(script);
    if !generated.is_empty() {
        out.push_str("\n# phase3 assembly rewrite\n");
        for line in generated {
            out.push_str(&line);
            out.push('\n');
        }
    }
    Ok(out)
}

fn apply_helper(
    helper: &Helper,
    boxes: &HashMap<String, BBox>,
) -> Result<(String, [f64; 3]), String> {
    match helper {
        Helper::AlignFace {
            moving,
            target,
            moving_face,
            target_face,
            gap,
        } => {
            let moving_box = boxes
                .get(moving)
                .ok_or_else(|| format!("align_face 找不到零件 {moving}"))?;
            let target_box = boxes
                .get(target)
                .ok_or_else(|| format!("align_face 找不到零件 {target}"))?;
            let axis = target_face.axis();
            if moving_face.axis() != axis {
                return Err("align_face 的两个面必须平行于同一坐标轴".to_string());
            }
            let mut delta = [0.0; 3];
            let target_plane = target_box.face_value(*target_face) + target_face.outward() * gap;
            delta[axis] = target_plane - moving_box.face_value(*moving_face);
            let moving_center = moving_box.center();
            let target_center = target_box.center();
            for other in 0..3 {
                if other != axis {
                    delta[other] = target_center[other] - moving_center[other];
                }
            }
            Ok((moving.clone(), delta))
        }
        Helper::AlignAxis {
            moving,
            target,
            axis,
        } => {
            let moving_box = boxes
                .get(moving)
                .ok_or_else(|| format!("align_axis 找不到零件 {moving}"))?;
            let target_box = boxes
                .get(target)
                .ok_or_else(|| format!("align_axis 找不到零件 {target}"))?;
            let mut delta = [0.0; 3];
            let moving_center = moving_box.center();
            let target_center = target_box.center();
            for other in 0..3 {
                if other != *axis {
                    delta[other] = target_center[other] - moving_center[other];
                }
            }
            Ok((moving.clone(), delta))
        }
        Helper::StackOn {
            moving,
            target,
            gap,
        } => {
            let moving_box = boxes
                .get(moving)
                .ok_or_else(|| format!("stack_on 找不到零件 {moving}"))?;
            let target_box = boxes
                .get(target)
                .ok_or_else(|| format!("stack_on 找不到零件 {target}"))?;
            let mut delta = [0.0; 3];
            delta[2] = (target_box.max[2] + gap) - moving_box.min[2];
            let moving_center = moving_box.center();
            let target_center = target_box.center();
            delta[0] = target_center[0] - moving_center[0];
            delta[1] = target_center[1] - moving_center[1];
            Ok((moving.clone(), delta))
        }
    }
}

fn boxes_from_parts(parts: &Value) -> Result<HashMap<String, BBox>, String> {
    let map = parts
        .as_object()
        .ok_or_else(|| "eval 结果里没有零件包围盒".to_string())?;
    let mut boxes = HashMap::new();
    for (name, part) in map {
        let min = vec3(part.get("bbox_min"))?;
        let max = vec3(part.get("bbox_max"))?;
        boxes.insert(name.clone(), BBox { min, max });
    }
    Ok(boxes)
}

fn vec3(value: Option<&Value>) -> Result<[f64; 3], String> {
    let items = value
        .and_then(Value::as_array)
        .ok_or_else(|| "包围盒缺少数组".to_string())?;
    if items.len() != 3 {
        return Err("包围盒不是三维".to_string());
    }
    Ok([
        items[0].as_f64().unwrap_or(0.0),
        items[1].as_f64().unwrap_or(0.0),
        items[2].as_f64().unwrap_or(0.0),
    ])
}

fn parse_helper(line: &str) -> Option<Helper> {
    let trimmed = strip_comment(line).trim();
    if trimmed.is_empty() {
        return None;
    }
    let (name, args) = split_call(trimmed)?;
    match name {
        "align_face" => parse_align_face(&args).ok(),
        "align_axis" => parse_align_axis(&args).ok(),
        "stack_on" => parse_stack_on(&args).ok(),
        _ => None,
    }
}

pub fn helper_error(script: &str) -> Option<String> {
    for line in script.lines() {
        let trimmed = strip_comment(line).trim();
        let Some((name, args)) = split_call(trimmed) else {
            continue;
        };
        let parsed = match name {
            "align_face" => parse_align_face(&args).map(|_| ()),
            "align_axis" => parse_align_axis(&args).map(|_| ()),
            "stack_on" => parse_stack_on(&args).map(|_| ()),
            _ => continue,
        };
        if let Err(err) = parsed {
            return Some(err);
        }
    }
    None
}

fn parse_align_face(args: &[String]) -> Result<Helper, String> {
    if args.len() < 4 {
        return Err("align_face 需要 moving, target, moving_face, target_face".to_string());
    }
    Ok(Helper::AlignFace {
        moving: args[0].clone(),
        target: args[1].clone(),
        moving_face: Face::parse(&args[2])?,
        target_face: Face::parse(&args[3])?,
        gap: named_number(args, "gap").unwrap_or(0.0),
    })
}

fn parse_align_axis(args: &[String]) -> Result<Helper, String> {
    if args.len() < 2 {
        return Err("align_axis 需要 moving, target".to_string());
    }
    let axis = named_text(args, "axis").unwrap_or_else(|| "z".to_string());
    let axis = match axis.as_str() {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        other => return Err(format!("align_axis 不支持轴 {other}")),
    };
    Ok(Helper::AlignAxis {
        moving: args[0].clone(),
        target: args[1].clone(),
        axis,
    })
}

fn parse_stack_on(args: &[String]) -> Result<Helper, String> {
    if args.len() < 2 {
        return Err("stack_on 需要 moving, target".to_string());
    }
    Ok(Helper::StackOn {
        moving: args[0].clone(),
        target: args[1].clone(),
        gap: named_number(args, "gap").unwrap_or(0.0),
    })
}

fn split_call(line: &str) -> Option<(&str, Vec<String>)> {
    let open = line.find('(')?;
    let close = line.rfind(')')?;
    if close <= open || !line[close + 1..].trim().is_empty() {
        return None;
    }
    let name = line[..open].trim();
    if name.is_empty() || name.contains(' ') || name.contains('=') {
        return None;
    }
    let args = line[open + 1..close]
        .split(',')
        .map(|item| item.trim().trim_matches('"').to_string())
        .filter(|item| !item.is_empty())
        .collect();
    Some((name, args))
}

fn named_number(args: &[String], key: &str) -> Option<f64> {
    named_text(args, key)?.parse().ok()
}

fn named_text(args: &[String], key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    args.iter()
        .find(|arg| arg.starts_with(&prefix))
        .map(|arg| arg[prefix.len()..].trim().to_string())
}

fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(idx) => &line[..idx],
        None => line,
    }
}
