use serde_json::{json, Value};

pub fn export_check(glb: &[u8], inspect_triangles: u64, script: &str) -> Value {
    match read_glb(glb, script) {
        Ok(check) => {
            let mut value = check;
            if let Some(object) = value.as_object_mut() {
                object.insert("inspect_triangles".to_string(), json!(inspect_triangles));
                let glb_tris = object
                    .get("glb_triangles")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                object.insert(
                    "triangle_counts_differ".to_string(),
                    json!(inspect_triangles != 0 && inspect_triangles != glb_tris),
                );
            }
            value
        }
        Err(err) => json!({
            "ok": false,
            "error": err,
            "source": "final GLB",
        }),
    }
}

pub fn part_tree(glb: &[u8]) -> Value {
    match split_glb(glb) {
        Ok((gltf, _)) => tree_from_gltf(&gltf),
        Err(err) => json!({ "ok": false, "error": err, "nodes": [] }),
    }
}

fn read_glb(glb: &[u8], script: &str) -> Result<Value, String> {
    let (gltf, blob) = split_glb(glb)?;
    let nodes = gltf
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let meshes = gltf
        .get("meshes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let unit = gltf
        .pointer("/asset/extras/sculta_unit")
        .and_then(Value::as_str)
        .unwrap_or("m")
        .to_string();
    let yup = gltf
        .pointer("/asset/extras/sculta_yup")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let scale = unit_scale(&unit);
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut glb_triangles = 0u64;
    let mut mesh_nodes = 0u64;
    let mut unnamed = 0u64;
    let mut uv_channels = Vec::new();
    let mut normals_missing = 0u64;
    let mut pivots = Vec::new();

    let mut node_bounds: Vec<Option<([f64; 3], [f64; 3])>> = vec![None; nodes.len()];
    let mut node_origins = vec![[0.0; 3]; nodes.len()];
    for root in scene_roots(&gltf, nodes.len()) {
        walk_scene(
            root,
            identity_matrix(),
            &nodes,
            &meshes,
            &gltf,
            blob,
            scale,
            &mut min,
            &mut max,
            &mut glb_triangles,
            &mut mesh_nodes,
            &mut unnamed,
            &mut normals_missing,
            &mut uv_channels,
            &mut pivots,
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
        .map(|items| items.len())
        .unwrap_or(0);
    let animations = gltf
        .get("animations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let clip_names: Vec<String> = animations
        .iter()
        .enumerate()
        .map(|(index, clip)| {
            clip.get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
                .pipe_name(index)
        })
        .collect();
    let skins = gltf
        .get("skins")
        .and_then(Value::as_array)
        .map(|items| items.len())
        .unwrap_or(0);
    uv_channels.sort();
    let bottom_center = bottom_center(&min, &max, &size);
    let declared = if script.trim().is_empty() {
        gltf.pointer("/asset/extras/pivot")
            .and_then(Value::as_str)
            .map(|value| format!("# pivot {value}"))
            .unwrap_or_default()
    } else {
        script.to_string()
    };
    let pivot = pivot_report(&declared, &nodes, &node_origins, &node_bounds, &min, &max, &size);
    Ok(json!({
        "ok": true,
        "source": "final GLB world-space vertices",
        "unit": unit,
        "file_unit": "m",
        "sculta_yup": yup,
        "orientation": if yup {
            "文件是 Y-up、米。场景 (x, y, z) 写成 glTF (x, z, -y)。前方 -Y 对应 glTF +Z。"
        } else {
            "文件没有声明 sculta_yup。"
        },
        "bbox": { "min": min, "max": max, "size": size },
        "size": size,
        "pivot_at_bottom_center": bottom_center,
        "pivot_note": pivot.get("note").cloned().unwrap_or(Value::Null),
        "pivot": pivot,
        "node_pivots": pivots,
        "hierarchy": tree_from_gltf(&gltf),
        "materials": materials,
        "uv_channels": uv_channels,
        "uv_note": if uv_channels.is_empty() { "没有 UV 通道" } else { "已有 UV 通道" },
        "glb_triangles": glb_triangles,
        "mesh_nodes": mesh_nodes,
        "group_nodes": nodes.len() as u64 - mesh_nodes,
        "unnamed_nodes": unnamed,
        "normals_missing_primitives": normals_missing,
        "animation_clips": animations.len(),
        "animation_names": clip_names,
        "skins": skins,
        "animation_note": "剪辑数来自这份 GLB。Sculta 0.6.0 导出通常是 0。",
    }))
}

trait PipeName {
    fn pipe_name(self, index: usize) -> String;
}

impl PipeName for String {
    fn pipe_name(self, index: usize) -> String {
        if self.is_empty() {
            format!("clip_{}", index + 1)
        } else {
            self
        }
    }
}

fn tree_from_gltf(gltf: &Value) -> Value {
    let nodes = gltf
        .get("nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let scenes = gltf.get("scenes").and_then(Value::as_array);
    let scene_index = gltf.get("scene").and_then(Value::as_u64).unwrap_or(0) as usize;
    let roots: Vec<usize> = scenes
        .and_then(|items| items.get(scene_index))
        .and_then(|scene| scene.get("nodes"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_u64)
                .map(|index| index as usize)
                .collect()
        })
        .unwrap_or_else(|| (0..nodes.len()).collect());
    let children: Vec<Value> = roots
        .iter()
        .filter_map(|index| tree_node(&nodes, *index))
        .collect();
    json!({ "ok": true, "nodes": children })
}

fn tree_node(nodes: &[Value], index: usize) -> Option<Value> {
    let node = nodes.get(index)?;
    let name = node
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let kids = node
        .get("children")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_u64)
                .filter_map(|child| tree_node(nodes, child as usize))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Some(json!({
        "name": if name.is_empty() { format!("node_{index}") } else { name },
        "mesh": node.get("mesh").is_some(),
        "pivot": node.pointer("/extras/pivot").cloned().unwrap_or(Value::Null),
        "children": kids,
    }))
}

fn bottom_center(min: &[f64; 3], max: &[f64; 3], size: &[f64; 3]) -> bool {
    let cx = (min[0] + max[0]) * 0.5;
    let cy = (min[1] + max[1]) * 0.5;
    let z_tol = (size[2] * 0.01).max(1e-4);
    let xy_tol_x = (size[0] * 0.02).max(1e-4);
    let xy_tol_y = (size[1] * 0.02).max(1e-4);
    min[2].abs() <= z_tol && cx.abs() <= xy_tol_x && cy.abs() <= xy_tol_y
}

fn unit_scale(unit: &str) -> f64 {
    match unit {
        "m" => 1.0,
        "cm" => 100.0,
        "mm" => 1000.0,
        _ => 1.0,
    }
}

fn yup_point_to_scene(point: [f64; 3], scale: f64) -> [f64; 3] {
    [point[0] * scale, -point[2] * scale, point[1] * scale]
}

fn primitive_triangles(gltf: &Value, primitive: &Value) -> u64 {
    if let Some(index) = primitive.get("indices").and_then(Value::as_u64) {
        gltf.get("accessors")
            .and_then(Value::as_array)
            .and_then(|items| items.get(index as usize))
            .and_then(|acc| acc.get("count"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
            / 3
    } else {
        primitive
            .pointer("/attributes/POSITION")
            .and_then(Value::as_u64)
            .and_then(|index| {
                gltf.get("accessors")
                    .and_then(Value::as_array)
                    .and_then(|items| items.get(index as usize))
                    .and_then(|acc| acc.get("count"))
                    .and_then(Value::as_u64)
            })
            .unwrap_or(0)
            / 3
    }
}

fn split_glb(glb: &[u8]) -> Result<(Value, &[u8]), String> {
    if glb.len() < 20 || &glb[0..4] != b"glTF" {
        return Err("不是 GLB".to_string());
    }
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let json_start = 20;
    let json_end = json_start + json_len;
    if json_end > glb.len() {
        return Err("GLB JSON 不完整".to_string());
    }
    let gltf: Value = serde_json::from_slice(&glb[json_start..json_end])
        .map_err(|err| format!("GLB JSON 无法解析：{err}"))?;
    let mut blob = &[][..];
    let mut cursor = json_end;
    if cursor + 8 <= glb.len() {
        let bin_len = u32::from_le_bytes(glb[cursor..cursor + 4].try_into().unwrap()) as usize;
        if &glb[cursor + 4..cursor + 8] == b"BIN\0" {
            let start = cursor + 8;
            let end = start + bin_len;
            if end > glb.len() {
                return Err("GLB BIN 不完整".to_string());
            }
            blob = &glb[start..end];
            cursor = end;
        }
    }
    let _ = cursor;
    Ok((gltf, blob))
}

fn read_positions(gltf: &Value, blob: &[u8], primitive: &Value) -> Result<Vec<[f32; 3]>, String> {
    let index = primitive
        .pointer("/attributes/POSITION")
        .and_then(Value::as_u64)
        .ok_or_else(|| "primitive 缺少 POSITION".to_string())? as usize;
    let accessor = gltf
        .get("accessors")
        .and_then(Value::as_array)
        .and_then(|items| items.get(index))
        .ok_or_else(|| "POSITION accessor 无效".to_string())?;
    let count = accessor.get("count").and_then(Value::as_u64).unwrap_or(0) as usize;
    let view_index = accessor
        .get("bufferView")
        .and_then(Value::as_u64)
        .ok_or_else(|| "POSITION 缺少 bufferView".to_string())? as usize;
    let view = gltf
        .get("bufferViews")
        .and_then(Value::as_array)
        .and_then(|items| items.get(view_index))
        .ok_or_else(|| "bufferView 无效".to_string())?;
    let view_offset = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let acc_offset = accessor.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let stride = view
        .get("byteStride")
        .and_then(Value::as_u64)
        .unwrap_or(12) as usize;
    let start = view_offset + acc_offset;
    let mut points = Vec::with_capacity(count);
    for i in 0..count {
        let offset = start + i * stride;
        if offset + 12 > blob.len() {
            return Err("POSITION 数据越界".to_string());
        }
        points.push([
            f32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap()),
            f32::from_le_bytes(blob[offset + 4..offset + 8].try_into().unwrap()),
            f32::from_le_bytes(blob[offset + 8..offset + 12].try_into().unwrap()),
        ]);
    }
    Ok(points)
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
    (0..node_count).collect()
}

fn identity_matrix() -> [f64; 16] {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

fn mul_matrix(left: [f64; 16], right: [f64; 16]) -> [f64; 16] {
    let mut out = [0.0; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[col * 4 + row] = left[row] * right[col * 4]
                + left[4 + row] * right[col * 4 + 1]
                + left[8 + row] * right[col * 4 + 2]
                + left[12 + row] * right[col * 4 + 3];
        }
    }
    out
}

fn transform_matrix(matrix: [f64; 16], point: [f64; 3]) -> [f64; 3] {
    [
        matrix[0] * point[0] + matrix[4] * point[1] + matrix[8] * point[2] + matrix[12],
        matrix[1] * point[0] + matrix[5] * point[1] + matrix[9] * point[2] + matrix[13],
        matrix[2] * point[0] + matrix[6] * point[1] + matrix[10] * point[2] + matrix[14],
    ]
}

fn node_matrix(node: &Value) -> [f64; 16] {
    if let Some(values) = node.get("matrix").and_then(Value::as_array) {
        if values.len() == 16 {
            let mut matrix = [0.0; 16];
            for (index, value) in values.iter().enumerate() {
                matrix[index] = value.as_f64().unwrap_or(0.0);
            }
            return matrix;
        }
    }
    let translation = read_vec3(node.get("translation"), [0.0, 0.0, 0.0]);
    let scale = read_vec3(node.get("scale"), [1.0, 1.0, 1.0]);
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
    trs_matrix(translation, rotation, scale)
}

fn read_vec3(value: Option<&Value>, default: [f64; 3]) -> [f64; 3] {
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

fn trs_matrix(translation: [f64; 3], rotation: [f64; 4], scale: [f64; 3]) -> [f64; 16] {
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
    [
        (1.0 - 2.0 * (yy + zz)) * scale[0],
        (2.0 * (xy + wz)) * scale[0],
        (2.0 * (xz - wy)) * scale[0],
        0.0,
        (2.0 * (xy - wz)) * scale[1],
        (1.0 - 2.0 * (xx + zz)) * scale[1],
        (2.0 * (yz + wx)) * scale[1],
        0.0,
        (2.0 * (xz + wy)) * scale[2],
        (2.0 * (yz - wx)) * scale[2],
        (1.0 - 2.0 * (xx + yy)) * scale[2],
        0.0,
        translation[0],
        translation[1],
        translation[2],
        1.0,
    ]
}

#[allow(clippy::too_many_arguments)]
fn walk_scene(
    index: usize,
    parent: [f64; 16],
    nodes: &[Value],
    meshes: &[Value],
    gltf: &Value,
    blob: &[u8],
    scale: f64,
    min: &mut [f64; 3],
    max: &mut [f64; 3],
    glb_triangles: &mut u64,
    mesh_nodes: &mut u64,
    unnamed: &mut u64,
    normals_missing: &mut u64,
    uv_channels: &mut Vec<String>,
    pivots: &mut Vec<Value>,
    node_bounds: &mut [Option<([f64; 3], [f64; 3])>],
    node_origins: &mut [[f64; 3]],
) -> Result<(), String> {
    let node = nodes
        .get(index)
        .ok_or_else(|| format!("GLB 节点 {index} 缺失"))?;
    let world = mul_matrix(parent, node_matrix(node));
    let origin = transform_matrix(world, [0.0, 0.0, 0.0]);
    let scene_origin = yup_point_to_scene(origin, scale);
    if let Some(slot) = node_origins.get_mut(index) {
        *slot = scene_origin;
    }
    let name = node
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if name.is_empty() {
        *unnamed += 1;
    }
    pivots.push(json!({
        "name": if name.is_empty() { format!("node_{index}") } else { name.clone() },
        "scene_origin": scene_origin,
        "gltf_origin_m": origin,
        "pivot": node.pointer("/extras/pivot").cloned().unwrap_or(Value::Null),
        "at_world_origin": scene_origin.iter().all(|value| value.abs() < 1e-6),
    }));
    if let Some(mesh_index) = node.get("mesh").and_then(Value::as_u64) {
        *mesh_nodes += 1;
        if let Some(mesh) = meshes.get(mesh_index as usize) {
            let mut local_min = [f64::INFINITY; 3];
            let mut local_max = [f64::NEG_INFINITY; 3];
            if let Some(primitives) = mesh.get("primitives").and_then(Value::as_array) {
                for primitive in primitives {
                    if primitive.pointer("/attributes/NORMAL").is_none() {
                        *normals_missing += 1;
                    }
                    if let Some(attrs) = primitive.get("attributes").and_then(Value::as_object) {
                        for key in attrs.keys() {
                            if key.starts_with("TEXCOORD_") && !uv_channels.contains(key) {
                                uv_channels.push(key.clone());
                            }
                        }
                    }
                    *glb_triangles += primitive_triangles(gltf, primitive);
                    for point in read_positions(gltf, blob, primitive)? {
                        let world_point = transform_matrix(
                            world,
                            [point[0] as f64, point[1] as f64, point[2] as f64],
                        );
                        let scene_point = yup_point_to_scene(world_point, scale);
                        for axis in 0..3 {
                            min[axis] = min[axis].min(scene_point[axis]);
                            max[axis] = max[axis].max(scene_point[axis]);
                            local_min[axis] = local_min[axis].min(scene_point[axis]);
                            local_max[axis] = local_max[axis].max(scene_point[axis]);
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
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children.iter().filter_map(Value::as_u64) {
            walk_scene(
                child as usize,
                world,
                nodes,
                meshes,
                gltf,
                blob,
                scale,
                min,
                max,
                glb_triangles,
                mesh_nodes,
                unnamed,
                normals_missing,
                uv_channels,
                pivots,
                node_bounds,
                node_origins,
            )?;
        }
    }
    Ok(())
}

fn pivot_report(
    script: &str,
    nodes: &[Value],
    origins: &[[f64; 3]],
    bounds: &[Option<([f64; 3], [f64; 3])>],
    min: &[f64; 3],
    max: &[f64; 3],
    size: &[f64; 3],
) -> Value {
    let mut mode = "bottom_center".to_string();
    let mut target = String::new();
    let mut expected = [0.0, 0.0, 0.0];
    let mut declared = false;
    for raw in script.lines() {
        let line = raw.trim().trim_start_matches('#').trim();
        let Some(body) = line.strip_prefix("pivot") else {
            continue;
        };
        let body = body.trim().trim_start_matches(':').trim();
        declared = true;
        if body.starts_with("ground") {
            mode = "ground".into();
            target = body
                .trim_start_matches("ground")
                .trim()
                .trim_start_matches('=')
                .trim()
                .trim_matches('"')
                .to_string();
        } else if body.starts_with("joint") {
            mode = "joint".into();
            let rest = body.trim_start_matches("joint").trim().trim_start_matches('=');
            target = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches('"')
                .to_string();
            if let Some(at) = rest.find("at=") {
                let nums: Vec<f64> = rest[at + 3..]
                    .trim()
                    .trim_start_matches('(')
                    .trim_end_matches(')')
                    .split(',')
                    .filter_map(|item| item.trim().parse().ok())
                    .collect();
                if nums.len() == 3 {
                    expected = [nums[0], nums[1], nums[2]];
                }
            }
        } else {
            mode = "bottom_center".into();
        }
        break;
    }
    let tol = size[0].max(size[1]).max(size[2]).max(1.0) * 0.01;
    let (ok, actual, note) = if mode == "ground" {
        match nodes.iter().position(|node| node.get("name").and_then(Value::as_str) == Some(target.as_str())) {
            Some(index) => {
                let (gmin, gmax) = subtree_bounds(nodes, bounds, index).unwrap_or((*min, *max));
                let actual = [(gmin[0] + gmax[0]) * 0.5, (gmin[1] + gmax[1]) * 0.5, gmin[2]];
                expected = [actual[0], actual[1], 0.0];
                (
                    (actual[2] - expected[2]).abs() <= tol,
                    actual,
                    format!("接地组 {target} 的最低点应在 Z = 0"),
                )
            }
            None => (false, [0.0; 3], format!("找不到接地组 {target}")),
        }
    } else if mode == "joint" {
        match nodes.iter().position(|node| node.get("name").and_then(Value::as_str) == Some(target.as_str())) {
            Some(index) => {
                let actual = origins.get(index).copied().unwrap_or([0.0; 3]);
                (
                    (0..3).all(|axis| (actual[axis] - expected[axis]).abs() <= tol),
                    actual,
                    format!("关节 {target} 应位于声明位置"),
                )
            }
            None => (false, [0.0; 3], format!("找不到关节 {target}")),
        }
    } else {
        let actual = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5, min[2]];
        expected = [0.0, 0.0, 0.0];
        (
            actual[0].abs() <= tol.max(size[0] * 0.02)
                && actual[1].abs() <= tol.max(size[1] * 0.02)
                && actual[2].abs() <= tol.max(size[2] * 0.01),
            actual,
            "整体底部中心应落在原点".to_string(),
        )
    };
    let warning = if ok {
        Value::Null
    } else {
        json!(format!(
            "{note}；期望 ({:.4}, {:.4}, {:.4})，实际 ({:.4}, {:.4}, {:.4})",
            expected[0], expected[1], expected[2], actual[0], actual[1], actual[2]
        ))
    };
    json!({
        "declared": declared,
        "mode": mode,
        "ok": ok,
        "expected": expected,
        "actual": actual,
        "note": note,
        "warning": warning,
    })
}

fn subtree_bounds(
    nodes: &[Value],
    bounds: &[Option<([f64; 3], [f64; 3])>],
    index: usize,
) -> Option<([f64; 3], [f64; 3])> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut found = false;
    fn visit(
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
        if let Some(children) = nodes
            .get(index)
            .and_then(|node| node.get("children"))
            .and_then(Value::as_array)
        {
            for child in children.iter().filter_map(Value::as_u64) {
                visit(nodes, bounds, child as usize, min, max, found);
            }
        }
    }
    visit(nodes, bounds, index, &mut min, &mut max, &mut found);
    found.then_some((min, max))
}
