use serde_json::{json, Value};

pub fn export_check(glb: &[u8], inspect_triangles: u64) -> Value {
    match read_glb(glb) {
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

fn read_glb(glb: &[u8]) -> Result<Value, String> {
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
    let parents = parent_map(&nodes);
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut glb_triangles = 0u64;
    let mut mesh_nodes = 0u64;
    let mut unnamed = 0u64;
    let mut uv_channels = Vec::new();
    let mut normals_missing = 0u64;
    let mut pivots = Vec::new();

    for (index, node) in nodes.iter().enumerate() {
        let name = node
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            unnamed += 1;
        }
        let origin = world_origin(&nodes, &parents, index);
        let scene = yup_point_to_scene(origin, scale);
        let extras_pivot = node
            .pointer("/extras/pivot")
            .cloned()
            .unwrap_or(Value::Null);
        pivots.push(json!({
            "name": if name.is_empty() { format!("node_{index}") } else { name.clone() },
            "scene_origin": scene,
            "gltf_origin_m": origin,
            "pivot": extras_pivot,
            "at_world_origin": scene.iter().all(|value| value.abs() < 1e-6),
        }));
        let Some(mesh_index) = node.get("mesh").and_then(Value::as_u64) else {
            continue;
        };
        mesh_nodes += 1;
        let Some(mesh) = meshes.get(mesh_index as usize) else {
            continue;
        };
        let primitives = mesh
            .get("primitives")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for primitive in primitives {
            if primitive.pointer("/attributes/NORMAL").is_none() {
                normals_missing += 1;
            }
            if let Some(attrs) = primitive.get("attributes").and_then(Value::as_object) {
                for key in attrs.keys() {
                    if key.starts_with("TEXCOORD_") && !uv_channels.contains(key) {
                        uv_channels.push(key.clone());
                    }
                }
            }
            glb_triangles += primitive_triangles(&gltf, &primitive);
            for point in read_positions(&gltf, blob, &primitive)? {
                let world = world_point(&nodes, &parents, index, point);
                let scene_point = yup_point_to_scene(world, scale);
                for axis in 0..3 {
                    min[axis] = min[axis].min(scene_point[axis]);
                    max[axis] = max[axis].max(scene_point[axis]);
                }
            }
        }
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
    Ok(json!({
        "ok": true,
        "source": "final GLB",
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
        "pivot_note": "bottom-center 只比较整体包围盒，不是节点原点。",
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

fn parent_map(nodes: &[Value]) -> std::collections::HashMap<usize, usize> {
    let mut parents = std::collections::HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            for child in children {
                if let Some(child_index) = child.as_u64() {
                    parents.insert(child_index as usize, index);
                }
            }
        }
    }
    parents
}

fn world_origin(
    nodes: &[Value],
    parents: &std::collections::HashMap<usize, usize>,
    index: usize,
) -> [f64; 3] {
    world_point(nodes, parents, index, [0.0, 0.0, 0.0])
}

fn world_point(
    nodes: &[Value],
    parents: &std::collections::HashMap<usize, usize>,
    index: usize,
    point: [f32; 3],
) -> [f64; 3] {
    let mut chain = vec![index];
    let mut current = index;
    while let Some(parent) = parents.get(&current) {
        chain.push(*parent);
        current = *parent;
    }
    let mut transformed = point;
    for node_index in chain {
        if let Some(node) = nodes.get(node_index) {
            transformed = apply_node_transform(node, transformed);
        }
    }
    [
        transformed[0] as f64,
        transformed[1] as f64,
        transformed[2] as f64,
    ]
}

fn apply_node_transform(node: &Value, point: [f32; 3]) -> [f32; 3] {
    let mut out = point;
    if let Some(scale) = node.get("scale").and_then(Value::as_array) {
        out[0] *= scale.first().and_then(Value::as_f64).unwrap_or(1.0) as f32;
        out[1] *= scale.get(1).and_then(Value::as_f64).unwrap_or(1.0) as f32;
        out[2] *= scale.get(2).and_then(Value::as_f64).unwrap_or(1.0) as f32;
    }
    if let Some(rotation) = node.get("rotation").and_then(Value::as_array) {
        let matrix = quat_matrix(
            rotation.first().and_then(Value::as_f64).unwrap_or(0.0) as f32,
            rotation.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32,
            rotation.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32,
            rotation.get(3).and_then(Value::as_f64).unwrap_or(1.0) as f32,
        );
        out = rotate(matrix, out);
    }
    if let Some(translation) = node.get("translation").and_then(Value::as_array) {
        out[0] += translation.first().and_then(Value::as_f64).unwrap_or(0.0) as f32;
        out[1] += translation.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        out[2] += translation.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    }
    out
}

fn quat_matrix(x: f32, y: f32, z: f32, w: f32) -> [[f32; 3]; 3] {
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

fn rotate(matrix: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        matrix[0][0] * v[0] + matrix[0][1] * v[1] + matrix[0][2] * v[2],
        matrix[1][0] * v[0] + matrix[1][1] * v[1] + matrix[1][2] * v[2],
        matrix[2][0] * v[0] + matrix[2][1] * v[1] + matrix[2][2] * v[2],
    ]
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
