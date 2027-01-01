use serde_json::{json, Value};

pub fn from_glb_path(path: &std::path::Path, inspect_triangles: u64) -> Value {
    match std::fs::read(path) {
        Ok(bytes) => from_glb(&bytes, inspect_triangles),
        Err(err) => json!({
            "ok": false,
            "source": "final GLB",
            "error": format!("cannot read {}: {err}", path.display()),
        }),
    }
}

pub fn from_glb(glb: &[u8], inspect_triangles: u64) -> Value {
    match read(glb) {
        Ok(mut value) => {
            if let Some(object) = value.as_object_mut() {
                object.insert("inspect_triangles".into(), json!(inspect_triangles));
            }
            value
        }
        Err(err) => json!({ "ok": false, "source": "final GLB", "error": err }),
    }
}

fn read(glb: &[u8]) -> Result<Value, String> {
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
        "mm" => 1000.0,
        "cm" => 100.0,
        _ => 1.0,
    };
    let mut triangles = 0u64;
    let mut uv = Vec::new();
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let parents = parents(&nodes);
    for (index, node) in nodes.iter().enumerate() {
        let Some(mesh_index) = node.get("mesh").and_then(Value::as_u64) else {
            continue;
        };
        let Some(mesh) = meshes.get(mesh_index as usize) else {
            continue;
        };
        for primitive in mesh.get("primitives").and_then(Value::as_array).into_iter().flatten() {
            if let Some(attrs) = primitive.get("attributes").and_then(Value::as_object) {
                for key in attrs.keys() {
                    if key.starts_with("TEXCOORD_") && !uv.iter().any(|item| item == key) {
                        uv.push(key.clone());
                    }
                }
            }
            triangles += prim_tris(&gltf, primitive);
            for point in positions(&gltf, bin, primitive)? {
                let world = world_point(&nodes, &parents, index, point);
                let scene = [world[0] * scale, -world[2] * scale, world[1] * scale];
                for axis in 0..3 {
                    min[axis] = min[axis].min(scene[axis]);
                    max[axis] = max[axis].max(scene[axis]);
                }
            }
        }
    }
    if !min[0].is_finite() {
        min = [0.0; 3];
        max = [0.0; 3];
    }
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let materials = gltf.get("materials").and_then(Value::as_array).map(|v| v.len()).unwrap_or(0);
    let animations = gltf.get("animations").and_then(Value::as_array).map(|v| v.len()).unwrap_or(0);
    uv.sort();
    Ok(json!({
        "ok": true,
        "source": "final GLB",
        "unit": unit,
        "file_unit": "m",
        "sculta_yup": yup,
        "orientation": "scene (x, y, z) -> glTF (x, z, -y); front -Y -> glTF +Z",
        "bbox": { "min": min, "max": max, "size": size },
        "materials": materials,
        "uv_channels": uv,
        "glb_triangles": triangles,
        "animation_clips": animations,
        "hierarchy": hierarchy(&gltf),
    }))
}

fn hierarchy(gltf: &Value) -> Value {
    let nodes = array(gltf, "nodes");
    let roots = gltf
        .get("scenes")
        .and_then(Value::as_array)
        .and_then(|scenes| scenes.first())
        .and_then(|scene| scene.get("nodes"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let children: Vec<Value> = roots
        .iter()
        .filter_map(Value::as_u64)
        .filter_map(|index| node_json(&nodes, index as usize))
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

fn split(glb: &[u8]) -> Result<(Value, &[u8]), String> {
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
    gltf.get(key).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn parents(nodes: &[Value]) -> std::collections::HashMap<usize, usize> {
    let mut map = std::collections::HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            for child in children.iter().filter_map(Value::as_u64) {
                map.insert(child as usize, index);
            }
        }
    }
    map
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
    let mut out = point;
    for node_index in chain {
        if let Some(node) = nodes.get(node_index) {
            out = apply(node, out);
        }
    }
    [out[0] as f64, out[1] as f64, out[2] as f64]
}

fn apply(node: &Value, point: [f32; 3]) -> [f32; 3] {
    let mut out = point;
    if let Some(t) = node.get("translation").and_then(Value::as_array) {
        out[0] += num(t, 0);
        out[1] += num(t, 1);
        out[2] += num(t, 2);
    }
    out
}

fn num(values: &[Value], index: usize) -> f32 {
    values.get(index).and_then(Value::as_f64).unwrap_or(0.0) as f32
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
    let view_index = accessor.get("bufferView").and_then(Value::as_u64).ok_or("missing bufferView")? as usize;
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
