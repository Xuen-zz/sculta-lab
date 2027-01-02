use serde_json::{json, Value};

pub fn from_glb_path(
    path: &std::path::Path,
    inspect_triangles: u64,
    source_size: Option<[f64; 3]>,
    script: &str,
) -> Value {
    match std::fs::read(path) {
        Ok(bytes) => from_glb(&bytes, inspect_triangles, source_size, script),
        Err(err) => json!({
            "ok": false,
            "source": "final GLB",
            "error": format!("cannot read {}: {err}", path.display()),
        }),
    }
}

pub fn from_glb(
    glb: &[u8],
    inspect_triangles: u64,
    source_size: Option<[f64; 3]>,
    script: &str,
) -> Value {
    match read(glb, source_size, script) {
        Ok(mut value) => {
            if let Some(object) = value.as_object_mut() {
                object.insert("inspect_triangles".into(), json!(inspect_triangles));
            }
            value
        }
        Err(err) => json!({ "ok": false, "source": "final GLB", "error": err }),
    }
}

fn read(glb: &[u8], source_size: Option<[f64; 3]>, script: &str) -> Result<Value, String> {
    let (gltf, bin) = split(glb)?;
    let nodes = array(&gltf, "nodes");
    let meshes = array(&gltf, "meshes");
    let unit = gltf
        .pointer("/asset/extras/sculta_unit")
        .and_then(Value::as_str)
        .unwrap_or("m")
        .to_string();
    let yup = gltf
        .pointer("/asset/extras/sculta_yup")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let scale = match unit.as_str() {
        "um" => 1_000_000.0,
        "mm" => 1000.0,
        "cm" => 100.0,
        "in" => 1.0 / 0.0254,
        "ft" => 1.0 / 0.3048,
        _ => 1.0,
    };
    let mut triangles = 0u64;
    let mut uv = Vec::new();
    let mut mesh_instances = 0u64;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut node_bounds: Vec<Option<([f64; 3], [f64; 3])>> = vec![None; nodes.len()];
    let mut node_origins = vec![[0.0; 3]; nodes.len()];
    let roots = scene_roots(&gltf, nodes.len());
    for root in roots {
        walk(
            root,
            Mat4::identity(),
            &nodes,
            &meshes,
            &gltf,
            bin,
            scale,
            &mut triangles,
            &mut uv,
            &mut mesh_instances,
            &mut min,
            &mut max,
            &mut node_bounds,
            &mut node_origins,
        )?;
    }
    if !min[0].is_finite() {
        min = [0.0; 3];
        max = [0.0; 3];
    }
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let materials = gltf
        .get("materials")
        .and_then(Value::as_array)
        .map(|v| v.len())
        .unwrap_or(0);
    let animations = gltf
        .get("animations")
        .and_then(Value::as_array)
        .map(|v| v.len())
        .unwrap_or(0);
    uv.sort();
    let compare = compare_sizes(source_size, size, &unit);
    let declared = if script.trim().is_empty() {
        gltf.pointer("/asset/extras/pivot")
            .and_then(Value::as_str)
            .map(|value| format!("# pivot {value}"))
            .unwrap_or_default()
    } else {
        script.to_string()
    };
    let pivot = pivot_check(&declared, &nodes, &node_origins, &node_bounds, &min, &max, &size);
    let ok = compare
        .get("match")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Ok(json!({
        "ok": ok,
        "source": "final GLB world-space vertices",
        "unit": unit,
        "file_unit": "m",
        "sculta_yup": yup,
        "orientation": "scene (x, y, z) -> glTF (x, z, -y); front -Y -> glTF +Z",
        "bbox": { "min": min, "max": max, "size": size },
        "size": size,
        "source_size": source_size,
        "size_compare": compare,
        "materials": materials,
        "uv_channels": uv,
        "glb_triangles": triangles,
        "mesh_instances": mesh_instances,
        "animation_clips": animations,
        "hierarchy": hierarchy(&gltf),
        "pivot": pivot,
    }))
}

fn compare_sizes(source_size: Option<[f64; 3]>, glb_size: [f64; 3], unit: &str) -> Value {
    let Some(source) = source_size else {
        return json!({
            "match": true,
            "compared": false,
            "note": "source scene size was not provided",
        });
    };
    let tol = size_tolerance(source, glb_size, unit);
    let delta = [
        (glb_size[0] - source[0]).abs(),
        (glb_size[1] - source[1]).abs(),
        (glb_size[2] - source[2]).abs(),
    ];
    let matches = delta.iter().all(|value| *value <= tol);
    json!({
        "match": matches,
        "compared": true,
        "source_size": source,
        "glb_size": glb_size,
        "delta": delta,
        "tolerance": tol,
        "note": if matches {
            "source scene size and exported GLB size agree within tolerance"
        } else {
            "source scene size and exported GLB size differ beyond tolerance"
        },
    })
}

fn size_tolerance(source: [f64; 3], glb: [f64; 3], unit: &str) -> f64 {
    let longest = source
        .iter()
        .chain(glb.iter())
        .copied()
        .fold(0.0_f64, f64::max);
    let floor = match unit {
        "mm" => 0.5,
        "cm" => 0.05,
        _ => 0.0005,
    };
    (longest * 0.001).max(floor)
}

#[derive(Clone, Debug)]
enum PivotDecl {
    BottomCenter,
    Ground(String),
    Joint { name: String, at: [f64; 3] },
}

fn parse_pivot(script: &str) -> Option<PivotDecl> {
    for raw in script.lines() {
        let line = raw.trim();
        let Some(rest) = line.strip_prefix('#') else {
            continue;
        };
        let text = rest.trim();
        let body = text
            .strip_prefix("pivot")
            .or_else(|| text.strip_prefix("asset pivot"))
            .map(str::trim)
            .unwrap_or("");
        if body.is_empty() {
            continue;
        }
        let body = body.trim_start_matches(':').trim();
        if body == "bottom_center" || body == "bottom-center" || body.starts_with("bottom_center") {
            return Some(PivotDecl::BottomCenter);
        }
        if let Some(name) = named_value(body, "ground") {
            return Some(PivotDecl::Ground(name));
        }
        if let Some(name) = named_value(body, "joint") {
            let at = parse_at(body).unwrap_or([0.0, 0.0, 0.0]);
            return Some(PivotDecl::Joint { name, at });
        }
    }
    None
}

fn named_value(body: &str, key: &str) -> Option<String> {
    let rest = body.strip_prefix(key)?.trim();
    let rest = rest.strip_prefix('=').unwrap_or(rest).trim();
    let rest = rest.trim_matches('"').trim_matches('\'');
    let name = rest
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches('"')
        .trim_matches('\'');
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn parse_at(body: &str) -> Option<[f64; 3]> {
    let start = body.find("at=")? + 3;
    let rest = body[start..].trim().trim_start_matches('(');
    let end = rest.find(')').unwrap_or(rest.len());
    let nums: Vec<f64> = rest[..end]
        .split(',')
        .filter_map(|item| item.trim().parse().ok())
        .collect();
    if nums.len() == 3 {
        Some([nums[0], nums[1], nums[2]])
    } else {
        None
    }
}

fn pivot_check(
    script: &str,
    nodes: &[Value],
    origins: &[[f64; 3]],
    bounds: &[Option<([f64; 3], [f64; 3])>],
    min: &[f64; 3],
    max: &[f64; 3],
    size: &[f64; 3],
) -> Value {
    let declared = parse_pivot(script);
    let mode = declared.clone().unwrap_or(PivotDecl::BottomCenter);
    let tol = (size[0].max(size[1]).max(size[2]) * 0.01).max(1e-4);
    let (ok, expected, actual, note) = match mode {
        PivotDecl::BottomCenter => {
            let actual = [
                (min[0] + max[0]) * 0.5,
                (min[1] + max[1]) * 0.5,
                min[2],
            ];
            let expected = [0.0, 0.0, 0.0];
            let ok = (actual[0] - expected[0]).abs() <= tol.max(size[0] * 0.02)
                && (actual[1] - expected[1]).abs() <= tol.max(size[1] * 0.02)
                && (actual[2] - expected[2]).abs() <= tol.max(size[2] * 0.01);
            (
                ok,
                expected,
                actual,
                "whole-model bottom center should sit at the origin".to_string(),
            )
        }
        PivotDecl::Ground(name) => match find_node(nodes, &name) {
            Some(index) => {
                let (gmin, gmax) = group_bounds(nodes, bounds, index).unwrap_or((*min, *max));
                let actual = [
                    (gmin[0] + gmax[0]) * 0.5,
                    (gmin[1] + gmax[1]) * 0.5,
                    gmin[2],
                ];
                let expected = [actual[0], actual[1], 0.0];
                let ok = (actual[2] - expected[2]).abs() <= tol;
                (
                    ok,
                    expected,
                    actual,
                    format!("ground-contact group '{name}' should touch Z = 0"),
                )
            }
            None => (
                false,
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
                format!("ground-contact group '{name}' was not found"),
            ),
        },
        PivotDecl::Joint { name, at } => match find_node(nodes, &name) {
            Some(index) => {
                let actual = origins.get(index).copied().unwrap_or([0.0; 3]);
                let ok = (0..3).all(|axis| (actual[axis] - at[axis]).abs() <= tol);
                (
                    ok,
                    at,
                    actual,
                    format!("joint '{name}' should sit at the declared position"),
                )
            }
            None => (
                false,
                at,
                [0.0, 0.0, 0.0],
                format!("joint '{name}' was not found"),
            ),
        },
    };
    let warning = if ok {
        Value::Null
    } else {
        json!(format!(
            "{note}; expected ({:.4}, {:.4}, {:.4}), actual ({:.4}, {:.4}, {:.4})",
            expected[0], expected[1], expected[2], actual[0], actual[1], actual[2]
        ))
    };
    json!({
        "declared": declared.is_some(),
        "mode": match &declared.clone().unwrap_or(PivotDecl::BottomCenter) {
            PivotDecl::BottomCenter => "bottom_center",
            PivotDecl::Ground(_) => "ground",
            PivotDecl::Joint { .. } => "joint",
        },
        "ok": ok,
        "expected": expected,
        "actual": actual,
        "note": note,
        "warning": warning,
    })
}

fn find_node(nodes: &[Value], name: &str) -> Option<usize> {
    nodes.iter().position(|node| {
        node.get("name").and_then(Value::as_str) == Some(name)
    })
}

fn group_bounds(
    nodes: &[Value],
    bounds: &[Option<([f64; 3], [f64; 3])>],
    index: usize,
) -> Option<([f64; 3], [f64; 3])> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut found = false;
    collect_bounds(nodes, bounds, index, &mut min, &mut max, &mut found);
    if found {
        Some((min, max))
    } else {
        None
    }
}

fn collect_bounds(
    nodes: &[Value],
    bounds: &[Option<([f64; 3], [f64; 3])>],
    index: usize,
    min: &mut [f64; 3],
    max: &mut [f64; 3],
    found: &mut bool,
) {
    if let Some(Some((bmin, bmax))) = bounds.get(index) {
        *found = true;
        for axis in 0..3 {
            min[axis] = min[axis].min(bmin[axis]);
            max[axis] = max[axis].max(bmax[axis]);
        }
    }
    let Some(node) = nodes.get(index) else {
        return;
    };
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children.iter().filter_map(Value::as_u64) {
            collect_bounds(nodes, bounds, child as usize, min, max, found);
        }
    }
}

fn scene_roots(gltf: &Value, node_count: usize) -> Vec<usize> {
    let scenes = gltf.get("scenes").and_then(Value::as_array);
    let scene_index = gltf.get("scene").and_then(Value::as_u64).unwrap_or(0) as usize;
    if let Some(nodes) = scenes
        .and_then(|items| items.get(scene_index))
        .and_then(|scene| scene.get("nodes"))
        .and_then(Value::as_array)
    {
        return nodes
            .iter()
            .filter_map(Value::as_u64)
            .map(|index| index as usize)
            .collect();
    }
    let mut child = vec![false; node_count];
    if let Some(nodes) = gltf.get("nodes").and_then(Value::as_array) {
        for node in nodes {
            if let Some(children) = node.get("children").and_then(Value::as_array) {
                for index in children.iter().filter_map(Value::as_u64) {
                    if let Some(slot) = child.get_mut(index as usize) {
                        *slot = true;
                    }
                }
            }
        }
    }
    (0..node_count).filter(|index| !child[*index]).collect()
}

#[allow(clippy::too_many_arguments)]
fn walk(
    index: usize,
    parent: Mat4,
    nodes: &[Value],
    meshes: &[Value],
    gltf: &Value,
    bin: &[u8],
    scale: f64,
    triangles: &mut u64,
    uv: &mut Vec<String>,
    mesh_instances: &mut u64,
    min: &mut [f64; 3],
    max: &mut [f64; 3],
    node_bounds: &mut [Option<([f64; 3], [f64; 3])>],
    node_origins: &mut [[f64; 3]],
) -> Result<(), String> {
    let node = nodes
        .get(index)
        .ok_or_else(|| format!("GLB node {index} missing"))?;
    let world = parent.mul(node_matrix(node));
    if let Some(origin) = node_origins.get_mut(index) {
        *origin = yup_to_scene(world.transform_point([0.0, 0.0, 0.0]), scale);
    }
    if let Some(mesh_index) = node.get("mesh").and_then(Value::as_u64) {
        *mesh_instances += 1;
        let mesh = meshes
            .get(mesh_index as usize)
            .ok_or_else(|| format!("GLB mesh {mesh_index} missing"))?;
        let mut local_min = [f64::INFINITY; 3];
        let mut local_max = [f64::NEG_INFINITY; 3];
        if let Some(primitives) = mesh.get("primitives").and_then(Value::as_array) {
            for primitive in primitives {
                if let Some(attrs) = primitive.get("attributes").and_then(Value::as_object) {
                    for key in attrs.keys() {
                        if key.starts_with("TEXCOORD_") && !uv.iter().any(|item| item == key) {
                            uv.push(key.clone());
                        }
                    }
                }
                *triangles += prim_tris(gltf, primitive);
                for point in positions(gltf, bin, primitive)? {
                    let world_point = world.transform_point([
                        point[0] as f64,
                        point[1] as f64,
                        point[2] as f64,
                    ]);
                    let scene = yup_to_scene(world_point, scale);
                    for axis in 0..3 {
                        min[axis] = min[axis].min(scene[axis]);
                        max[axis] = max[axis].max(scene[axis]);
                        local_min[axis] = local_min[axis].min(scene[axis]);
                        local_max[axis] = local_max[axis].max(scene[axis]);
                    }
                }
            }
        }
        if local_min[0].is_finite() {
            if let Some(slot) = node_bounds.get_mut(index) {
                *slot = Some((local_min, local_max));
            }
        }
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children.iter().filter_map(Value::as_u64) {
            walk(
                child as usize,
                world,
                nodes,
                meshes,
                gltf,
                bin,
                scale,
                triangles,
                uv,
                mesh_instances,
                min,
                max,
                node_bounds,
                node_origins,
            )?;
        }
    }
    Ok(())
}

fn yup_to_scene(point: [f64; 3], scale: f64) -> [f64; 3] {
    [point[0] * scale, -point[2] * scale, point[1] * scale]
}

fn node_matrix(node: &Value) -> Mat4 {
    if let Some(values) = node.get("matrix").and_then(Value::as_array) {
        if values.len() == 16 {
            let mut matrix = [0.0; 16];
            for (index, value) in values.iter().enumerate() {
                matrix[index] = value.as_f64().unwrap_or(0.0);
            }
            return Mat4 { m: matrix };
        }
    }
    let translation = read3(node.get("translation"), [0.0, 0.0, 0.0]);
    let scale = read3(node.get("scale"), [1.0, 1.0, 1.0]);
    let rotation = node
        .get("rotation")
        .and_then(Value::as_array)
        .map(|values| {
            [
                values.first().and_then(Value::as_f64).unwrap_or(0.0),
                values.get(1).and_then(Value::as_f64).unwrap_or(0.0),
                values.get(2).and_then(Value::as_f64).unwrap_or(0.0),
                values.get(3).and_then(Value::as_f64).unwrap_or(1.0),
            ]
        })
        .unwrap_or([0.0, 0.0, 0.0, 1.0]);
    Mat4::from_trs(translation, rotation, scale)
}

fn read3(value: Option<&Value>, default: [f64; 3]) -> [f64; 3] {
    value
        .and_then(Value::as_array)
        .map(|values| {
            [
                values.first().and_then(Value::as_f64).unwrap_or(default[0]),
                values.get(1).and_then(Value::as_f64).unwrap_or(default[1]),
                values.get(2).and_then(Value::as_f64).unwrap_or(default[2]),
            ]
        })
        .unwrap_or(default)
}

#[derive(Clone, Copy)]
struct Mat4 {
    m: [f64; 16],
}

impl Mat4 {
    fn identity() -> Self {
        Self {
            m: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    fn mul(self, other: Self) -> Self {
        let mut out = [0.0; 16];
        for col in 0..4 {
            for row in 0..4 {
                out[col * 4 + row] = self.m[row] * other.m[col * 4]
                    + self.m[4 + row] * other.m[col * 4 + 1]
                    + self.m[8 + row] * other.m[col * 4 + 2]
                    + self.m[12 + row] * other.m[col * 4 + 3];
            }
        }
        Self { m: out }
    }

    fn transform_point(self, point: [f64; 3]) -> [f64; 3] {
        [
            self.m[0] * point[0] + self.m[4] * point[1] + self.m[8] * point[2] + self.m[12],
            self.m[1] * point[0] + self.m[5] * point[1] + self.m[9] * point[2] + self.m[13],
            self.m[2] * point[0] + self.m[6] * point[1] + self.m[10] * point[2] + self.m[14],
        ]
    }

    fn from_trs(translation: [f64; 3], rotation: [f64; 4], scale: [f64; 3]) -> Self {
        let [x, y, z, w] = rotation;
        let xx = x * x;
        let yy = y * y;
        let zz = z * z;
        let xy = x * y;
        let xz = x * z;
        let yz = y * z;
        let wx = w * x;
        let wy = w * y;
        let wz = w * z;
        let r00 = 1.0 - 2.0 * (yy + zz);
        let r01 = 2.0 * (xy - wz);
        let r02 = 2.0 * (xz + wy);
        let r10 = 2.0 * (xy + wz);
        let r11 = 1.0 - 2.0 * (xx + zz);
        let r12 = 2.0 * (yz - wx);
        let r20 = 2.0 * (xz - wy);
        let r21 = 2.0 * (yz + wx);
        let r22 = 1.0 - 2.0 * (xx + yy);
        Self {
            m: [
                r00 * scale[0],
                r10 * scale[0],
                r20 * scale[0],
                0.0,
                r01 * scale[1],
                r11 * scale[1],
                r21 * scale[1],
                0.0,
                r02 * scale[2],
                r12 * scale[2],
                r22 * scale[2],
                0.0,
                translation[0],
                translation[1],
                translation[2],
                1.0,
            ],
        }
    }
}

fn hierarchy(gltf: &Value) -> Value {
    let nodes = array(gltf, "nodes");
    let roots = scene_roots(gltf, nodes.len());
    let children: Vec<Value> = roots
        .iter()
        .filter_map(|index| node_json(&nodes, *index))
        .collect();
    json!(children)
}

fn node_json(nodes: &[Value], index: usize) -> Option<Value> {
    let node = nodes.get(index)?;
    let kids: Vec<Value> = node
        .get("children")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .filter_map(|child| node_json(nodes, child as usize))
        .collect();
    Some(json!({
        "name": node.get("name").and_then(Value::as_str).unwrap_or(""),
        "mesh": node.get("mesh").is_some(),
        "children": kids,
    }))
}

fn prim_tris(gltf: &Value, primitive: &Value) -> u64 {
    let accessors = array(gltf, "accessors");
    if let Some(index) = primitive.get("indices").and_then(Value::as_u64) {
        return accessors
            .get(index as usize)
            .and_then(|acc| acc.get("count"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
            / 3;
    }
    primitive
        .pointer("/attributes/POSITION")
        .and_then(Value::as_u64)
        .and_then(|index| accessors.get(index as usize))
        .and_then(|acc| acc.get("count"))
        .and_then(Value::as_u64)
        .unwrap_or(0)
        / 3
}

pub(crate) fn split(glb: &[u8]) -> Result<(Value, &[u8]), String> {
    if glb.len() < 20 || &glb[0..4] != b"glTF" {
        return Err("not a GLB".into());
    }
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let end = 20 + json_len;
    if end > glb.len() {
        return Err("truncated GLB JSON".into());
    }
    let gltf = serde_json::from_slice(&glb[20..end]).map_err(|err| err.to_string())?;
    let mut bin = &[][..];
    if end + 8 <= glb.len() && &glb[end + 4..end + 8] == b"BIN\0" {
        let bin_len = u32::from_le_bytes(glb[end..end + 4].try_into().unwrap()) as usize;
        let start = end + 8;
        if start + bin_len <= glb.len() {
            bin = &glb[start..start + bin_len];
        }
    }
    Ok((gltf, bin))
}

fn array(gltf: &Value, key: &str) -> Vec<Value> {
    gltf.get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn positions(gltf: &Value, bin: &[u8], primitive: &Value) -> Result<Vec<[f32; 3]>, String> {
    let index = primitive
        .pointer("/attributes/POSITION")
        .and_then(Value::as_u64)
        .ok_or("missing POSITION")? as usize;
    let accessor = array(gltf, "accessors")
        .get(index)
        .cloned()
        .ok_or("bad POSITION accessor")?;
    let count = accessor.get("count").and_then(Value::as_u64).unwrap_or(0) as usize;
    let view_index = accessor
        .get("bufferView")
        .and_then(Value::as_u64)
        .ok_or("missing bufferView")? as usize;
    let view = array(gltf, "bufferViews")
        .get(view_index)
        .cloned()
        .ok_or("bad bufferView")?;
    let start = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize
        + accessor.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let stride = view.get("byteStride").and_then(Value::as_u64).unwrap_or(12) as usize;
    let mut points = Vec::with_capacity(count);
    for i in 0..count {
        let offset = start + i * stride;
        if offset + 12 > bin.len() {
            return Err("POSITION out of range".into());
        }
        points.push([
            f32::from_le_bytes(bin[offset..offset + 4].try_into().unwrap()),
            f32::from_le_bytes(bin[offset + 4..offset + 8].try_into().unwrap()),
            f32::from_le_bytes(bin[offset + 8..offset + 12].try_into().unwrap()),
        ]);
    }
    Ok(points)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_rotated_shared_mesh_keeps_world_height() {
        let glb = nested_rotated_glb();
        let check = from_glb(&glb, 0, Some([0.4, 0.813, 1.6]), "# pivot bottom_center\n");
        let size = check["bbox"]["size"].as_array().unwrap();
        let height = size[2].as_f64().unwrap();
        assert!(
            (height - 1.6).abs() < 1e-3,
            "world-space height should stay near 1.6, got {height}; check={check}"
        );
        assert_eq!(check["ok"], true);
        assert_eq!(check["size_compare"]["match"], true);
        assert_eq!(check["mesh_instances"], 3);
    }

    #[test]
    fn size_mismatch_fails_export_check() {
        let glb = nested_rotated_glb();
        let check = from_glb(&glb, 0, Some([0.4, 0.813, 2.213]), "");
        assert_eq!(check["ok"], false);
        assert_eq!(check["size_compare"]["match"], false);
        let delta = check["size_compare"]["delta"][2].as_f64().unwrap();
        assert!(delta > 0.5, "height delta should be reported, got {delta}");
    }

    #[test]
    fn joint_pivot_reports_expected_and_actual() {
        let glb = nested_rotated_glb();
        let check = from_glb(&glb, 0, Some([0.4, 0.813, 1.6]), "# pivot joint=yaw\n");
        assert_eq!(check["pivot"]["mode"], "joint");
        assert!(check["pivot"]["expected"].is_array());
        assert!(check["pivot"]["actual"].is_array());
    }

    fn nested_rotated_glb() -> Vec<u8> {
        // Base height is 1.6 m. The yaw pivot is rotated 90 deg about X so the
        // shared barrel lies horizontally. Translation-only read-back would add
        // the barrel length to the height and report about 2.213 m.
        let base = box_mesh([-0.2, 0.0, -0.2], [0.2, 1.6, 0.2]);
        let barrel = box_mesh([-0.05, 0.0, -0.05], [0.05, 0.613, 0.05]);
        let mut bin = Vec::new();
        let base_off = 0;
        bin.extend_from_slice(&base);
        let barrel_off = bin.len();
        bin.extend_from_slice(&barrel);
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let gltf = json!({
            "asset": { "version": "2.0", "extras": { "sculta_unit": "m", "sculta_yup": true } },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [
                { "name": "root", "children": [1, 2, 5, 6] },
                { "name": "base", "mesh": 0 },
                { "name": "yaw", "translation": [0.0, 1.55, 0.0], "rotation": [half, 0.0, 0.0, half], "children": [3] },
                { "name": "barrel", "mesh": 1 },
                { "name": "unused", "mesh": 1, "translation": [0.0, 4.0, 0.0] },
                { "name": "socket_a", "translation": [0.2, 0.5, 0.0] },
                { "name": "socket_b", "translation": [-0.2, 0.5, 0.0] },
                { "name": "barrel_copy", "mesh": 1, "translation": [0.15, 1.55, 0.0], "rotation": [half, 0.0, 0.0, half] }
            ],
            "meshes": [
                { "primitives": [{ "attributes": { "POSITION": 0 } }] },
                { "primitives": [{ "attributes": { "POSITION": 1 } }] }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 8, "type": "VEC3", "min": [-0.2, 0.0, -0.2], "max": [0.2, 1.6, 0.2] },
                { "bufferView": 1, "componentType": 5126, "count": 8, "type": "VEC3", "min": [-0.05, 0.0, -0.05], "max": [0.05, 0.613, 0.05] }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": base_off, "byteLength": base.len() },
                { "buffer": 0, "byteOffset": barrel_off, "byteLength": barrel.len() }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        // root children must include the second instance. Node 7 is parented below.
        let mut gltf = gltf;
        gltf["nodes"][0]["children"] = json!([1, 2, 5, 6, 7]);
        pack_glb(&gltf, &bin)
    }

    fn box_mesh(min: [f32; 3], max: [f32; 3]) -> Vec<u8> {
        let corners = [
            [min[0], min[1], min[2]],
            [max[0], min[1], min[2]],
            [max[0], max[1], min[2]],
            [min[0], max[1], min[2]],
            [min[0], min[1], max[2]],
            [max[0], min[1], max[2]],
            [max[0], max[1], max[2]],
            [min[0], max[1], max[2]],
        ];
        let mut out = Vec::new();
        for corner in corners {
            for value in corner {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        out
    }

    fn pack_glb(gltf: &Value, bin: &[u8]) -> Vec<u8> {
        let mut json = serde_json::to_vec(gltf).unwrap();
        while json.len() % 4 != 0 {
            json.push(b' ');
        }
        let mut bin = bin.to_vec();
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let total = 12 + 8 + json.len() + 8 + bin.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&json);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin);
        out
    }
}
