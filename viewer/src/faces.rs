use serde_json::{json, Value};
use std::collections::HashMap;

pub struct MeshBound {
    pub name: String,
    pub min: [f64; 3],
    pub max: [f64; 3],
}

pub fn mesh_bounds(glb: &[u8], unit: &str) -> Result<Vec<MeshBound>, String> {
    let (gltf, blob) = split_glb(glb)?;
    let nodes = gltf
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| "GLB 缺少 nodes".to_string())?;
    let meshes = gltf
        .get("meshes")
        .and_then(Value::as_array)
        .ok_or_else(|| "GLB 缺少 meshes".to_string())?;
    let parents = parent_map(nodes);
    let scale = match unit {
        "m" => 1.0,
        "cm" => 100.0,
        "mm" => 1000.0,
        _ => 1000.0,
    };
    let mut bounds = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let Some(mesh_index) = node.get("mesh").and_then(Value::as_u64) else {
            continue;
        };
        let mesh = meshes
            .get(mesh_index as usize)
            .ok_or_else(|| "GLB mesh 索引无效".to_string())?;
        let name = node
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| mesh.get("name").and_then(Value::as_str))
            .unwrap_or("part")
            .to_string();
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        let primitives = mesh
            .get("primitives")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for primitive in primitives {
            for point in read_positions(&gltf, blob, &primitive)? {
                let yup = world_point(nodes, &parents, index, point);
                let zup = [yup[0] as f64, -yup[2] as f64, yup[1] as f64];
                for axis in 0..3 {
                    let value = zup[axis] * scale;
                    min[axis] = min[axis].min(value);
                    max[axis] = max[axis].max(value);
                }
            }
        }
        if min[0].is_finite() {
            bounds.push(MeshBound { name, min, max });
        }
    }
    Ok(bounds)
}

fn world_point(
    nodes: &[Value],
    parents: &HashMap<usize, usize>,
    mut index: usize,
    mut point: [f32; 3],
) -> [f32; 3] {
    loop {
        point = apply_node_transform(&nodes[index], point);
        match parents.get(&index).copied() {
            Some(parent) => index = parent,
            None => break,
        }
    }
    point
}

fn apply_node_transform(node: &Value, point: [f32; 3]) -> [f32; 3] {
    if let Some(matrix) = node.get("matrix").and_then(Value::as_array) {
        if matrix.len() == 16 {
            let m = |i: usize| matrix[i].as_f64().unwrap_or(0.0) as f32;
            return [
                m(0) * point[0] + m(4) * point[1] + m(8) * point[2] + m(12),
                m(1) * point[0] + m(5) * point[1] + m(9) * point[2] + m(13),
                m(2) * point[0] + m(6) * point[1] + m(10) * point[2] + m(14),
            ];
        }
    }
    let mut local = point;
    if let Some(scale) = node.get("scale").and_then(Value::as_array) {
        if scale.len() == 3 {
            local[0] *= scale[0].as_f64().unwrap_or(1.0) as f32;
            local[1] *= scale[1].as_f64().unwrap_or(1.0) as f32;
            local[2] *= scale[2].as_f64().unwrap_or(1.0) as f32;
        }
    }
    local = rotate(node_rotation(node), local);
    if let Some(translation) = node.get("translation").and_then(Value::as_array) {
        if translation.len() == 3 {
            local[0] += translation[0].as_f64().unwrap_or(0.0) as f32;
            local[1] += translation[1].as_f64().unwrap_or(0.0) as f32;
            local[2] += translation[2].as_f64().unwrap_or(0.0) as f32;
        }
    }
    local
}

pub fn face_map(glb: &[u8], parts: &Value) -> Result<Value, String> {
    let (gltf, blob) = split_glb(glb)?;
    let nodes = gltf
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| "GLB 缺少 nodes".to_string())?;
    let meshes = gltf
        .get("meshes")
        .and_then(Value::as_array)
        .ok_or_else(|| "GLB 缺少 meshes".to_string())?;
    let parents = parent_map(nodes);
    let mut faces = Vec::new();

    for (node_index, node) in nodes.iter().enumerate() {
        let Some(mesh_index) = node.get("mesh").and_then(Value::as_u64) else {
            continue;
        };
        let mesh = meshes
            .get(mesh_index as usize)
            .ok_or_else(|| "GLB mesh 索引无效".to_string())?;
        let part = node
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| mesh.get("name").and_then(Value::as_str))
            .unwrap_or("part")
            .to_string();
        let group = group_path(nodes, &parents, node_index);
        let tags = part_tags(parts, &part);
        let rotation = node_rotation(node);
        let primitives = mesh
            .get("primitives")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut tri_base = 0usize;
        for primitive in primitives {
            let positions = read_positions(&gltf, blob, &primitive)?;
            let indices = read_indices(&gltf, blob, &primitive, positions.len())?;
            for (tri, chunk) in indices.chunks(3).enumerate() {
                if chunk.len() < 3 {
                    break;
                }
                let a = positions[chunk[0] as usize];
                let b = positions[chunk[1] as usize];
                let c = positions[chunk[2] as usize];
                let normal = rotate(rotation, triangle_normal(a, b, c));
                let zup = yup_to_zup(normal);
                let tag = refine_tag(classify(zup), &tags);
                let selector = format!("{part}.{tag}");
                faces.push(json!({
                    "node": part,
                    "tri": tri_base + tri,
                    "part": part,
                    "group": group,
                    "tag": tag,
                    "selector": selector,
                }));
            }
            tri_base += indices.len() / 3;
        }
    }

    Ok(json!({
        "up": "z",
        "front": "-y",
        "count": faces.len(),
        "faces": faces,
    }))
}

fn part_tags(parts: &Value, part: &str) -> HashMap<String, u64> {
    let mut tags = HashMap::new();
    let Some(entry) = parts.get(part) else {
        return tags;
    };
    if let Some(map) = entry.get("tags").and_then(Value::as_object) {
        for (key, value) in map {
            tags.insert(key.clone(), value.as_u64().unwrap_or(0));
        }
    }
    tags
}

fn refine_tag(tag: &str, tags: &HashMap<String, u64>) -> String {
    if tags.is_empty() || tags.contains_key(tag) {
        return tag.to_string();
    }
    if matches!(tag, "front" | "back" | "left" | "right") && tags.contains_key("side") {
        return "side".to_string();
    }
    for fallback in ["profile", "surface", "side", "cap", "bevel"] {
        if tags.contains_key(fallback) {
            return fallback.to_string();
        }
    }
    tag.to_string()
}

fn classify(normal: [f32; 3]) -> &'static str {
    let ax = normal[0].abs();
    let ay = normal[1].abs();
    let az = normal[2].abs();
    if az >= ax && az >= ay && az > 0.55 {
        if normal[2] >= 0.0 {
            "top"
        } else {
            "bottom"
        }
    } else if ay >= ax && ay > 0.55 {
        if normal[1] <= 0.0 {
            "front"
        } else {
            "back"
        }
    } else if ax > 0.55 {
        if normal[0] >= 0.0 {
            "right"
        } else {
            "left"
        }
    } else {
        "side"
    }
}

fn triangle_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let ux = b[0] - a[0];
    let uy = b[1] - a[1];
    let uz = b[2] - a[2];
    let vx = c[0] - a[0];
    let vy = c[1] - a[1];
    let vz = c[2] - a[2];
    let mut n = [
        uy * vz - uz * vy,
        uz * vx - ux * vz,
        ux * vy - uy * vx,
    ];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len > 1e-12 {
        n[0] /= len;
        n[1] /= len;
        n[2] /= len;
    }
    n
}

fn yup_to_zup(normal: [f32; 3]) -> [f32; 3] {
    // Export maps Z-up (x, y, z) to Y-up (x, z, -y). Inverse is (x, -z, y).
    [normal[0], -normal[2], normal[1]]
}

fn split_glb(glb: &[u8]) -> Result<(Value, &[u8]), String> {
    if glb.len() < 20 || &glb[0..4] != b"glTF" {
        return Err("不是有效的 GLB".to_string());
    }
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let json_start = 20;
    let json_end = json_start + json_len;
    if glb.len() < json_end {
        return Err("GLB JSON 块不完整".to_string());
    }
    let gltf: Value = serde_json::from_slice(&glb[json_start..json_end])
        .map_err(|err| format!("无法解析 GLB JSON：{err}"))?;
    let mut blob = &[][..];
    if glb.len() >= json_end + 8 {
        let bin_len = u32::from_le_bytes(glb[json_end..json_end + 4].try_into().unwrap()) as usize;
        let bin_start = json_end + 8;
        let bin_end = bin_start + bin_len;
        if glb.len() >= bin_end {
            blob = &glb[bin_start..bin_end];
        }
    }
    Ok((gltf, blob))
}

fn parent_map(nodes: &[Value]) -> HashMap<usize, usize> {
    let mut parents = HashMap::new();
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

fn group_path(nodes: &[Value], parents: &HashMap<usize, usize>, mut index: usize) -> String {
    let mut names = Vec::new();
    while let Some(parent) = parents.get(&index).copied() {
        if let Some(name) = nodes[parent].get("name").and_then(Value::as_str) {
            names.push(name.to_string());
        }
        index = parent;
    }
    names.reverse();
    names.join("/")
}

fn node_rotation(node: &Value) -> [[f32; 3]; 3] {
    if let Some(matrix) = node.get("matrix").and_then(Value::as_array) {
        if matrix.len() == 16 {
            let m = |i: usize| matrix[i].as_f64().unwrap_or(0.0) as f32;
            return [[m(0), m(4), m(8)], [m(1), m(5), m(9)], [m(2), m(6), m(10)]];
        }
    }
    if let Some(rotation) = node.get("rotation").and_then(Value::as_array) {
        if rotation.len() == 4 {
            let x = rotation[0].as_f64().unwrap_or(0.0) as f32;
            let y = rotation[1].as_f64().unwrap_or(0.0) as f32;
            let z = rotation[2].as_f64().unwrap_or(0.0) as f32;
            let w = rotation[3].as_f64().unwrap_or(1.0) as f32;
            return quat_matrix(x, y, z, w);
        }
    }
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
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
    let accessor = accessor(gltf, index)?;
    if accessor.get("componentType").and_then(Value::as_u64) != Some(5126)
        || accessor.get("type").and_then(Value::as_str) != Some("VEC3")
    {
        return Err("POSITION 不是 float VEC3".to_string());
    }
    let count = accessor.get("count").and_then(Value::as_u64).unwrap_or(0) as usize;
    let (bytes, stride) = accessor_bytes(gltf, blob, accessor, 12)?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = i * stride;
        out.push([
            read_f32(bytes, off)?,
            read_f32(bytes, off + 4)?,
            read_f32(bytes, off + 8)?,
        ]);
    }
    Ok(out)
}

fn read_indices(
    gltf: &Value,
    blob: &[u8],
    primitive: &Value,
    vertex_count: usize,
) -> Result<Vec<u32>, String> {
    let Some(index) = primitive.get("indices").and_then(Value::as_u64) else {
        return Ok((0..vertex_count as u32).collect());
    };
    let accessor = accessor(gltf, index as usize)?;
    let count = accessor.get("count").and_then(Value::as_u64).unwrap_or(0) as usize;
    let component = accessor
        .get("componentType")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let size = match component {
        5121 => 1,
        5123 => 2,
        5125 => 4,
        _ => return Err("不支持的索引类型".to_string()),
    };
    let (bytes, stride) = accessor_bytes(gltf, blob, accessor, size)?;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = i * stride;
        let value = match component {
            5121 => bytes.get(off).copied().unwrap_or(0) as u32,
            5123 => u16::from_le_bytes(
                bytes
                    .get(off..off + 2)
                    .ok_or_else(|| "索引越界".to_string())?
                    .try_into()
                    .unwrap(),
            ) as u32,
            _ => u32::from_le_bytes(
                bytes
                    .get(off..off + 4)
                    .ok_or_else(|| "索引越界".to_string())?
                    .try_into()
                    .unwrap(),
            ),
        };
        out.push(value);
    }
    Ok(out)
}

fn accessor(gltf: &Value, index: usize) -> Result<&Value, String> {
    gltf.get("accessors")
        .and_then(Value::as_array)
        .and_then(|items| items.get(index))
        .ok_or_else(|| "accessor 索引无效".to_string())
}

fn accessor_bytes<'a>(
    gltf: &Value,
    blob: &'a [u8],
    accessor: &Value,
    element_size: usize,
) -> Result<(&'a [u8], usize), String> {
    let view_index = accessor
        .get("bufferView")
        .and_then(Value::as_u64)
        .ok_or_else(|| "accessor 缺少 bufferView".to_string())? as usize;
    let view = gltf
        .get("bufferViews")
        .and_then(Value::as_array)
        .and_then(|items| items.get(view_index))
        .ok_or_else(|| "bufferView 索引无效".to_string())?;
    let view_off = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let acc_off = accessor
        .get("byteOffset")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let stride = view
        .get("byteStride")
        .and_then(Value::as_u64)
        .unwrap_or(element_size as u64) as usize;
    let start = view_off + acc_off;
    if start > blob.len() {
        return Err("buffer 越界".to_string());
    }
    Ok((&blob[start..], stride.max(element_size)))
}

fn read_f32(bytes: &[u8], offset: usize) -> Result<f32, String> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| "顶点数据越界".to_string())?;
    Ok(f32::from_le_bytes(slice.try_into().unwrap()))
}
