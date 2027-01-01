use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct SceneMesh {
    pub parts: Vec<PartMesh>,
}

#[derive(Clone, Debug)]
pub struct PartMesh {
    pub name: String,
    pub positions: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

pub fn load_scene_glb(path: &Path, meters_from_scene: f64) -> Result<SceneMesh, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    parse_glb(&bytes, meters_from_scene)
}

pub fn parse_glb(bytes: &[u8], meters_from_scene: f64) -> Result<SceneMesh, String> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err("file is not a GLB".into());
    }
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let json_kind = &bytes[16..20];
    if json_kind != b"JSON" {
        return Err("GLB JSON chunk missing".into());
    }
    let json_start = 20;
    let json_end = json_start + json_len;
    if json_end > bytes.len() {
        return Err("GLB JSON chunk truncated".into());
    }
    let gltf: Value = serde_json::from_slice(&bytes[json_start..json_end])
        .map_err(|e| format!("GLB JSON parse failed: {e}"))?;
    let mut bin = &[][..];
    let mut cursor = json_end;
    if cursor + 8 <= bytes.len() {
        let bin_len = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap()) as usize;
        let kind = &bytes[cursor + 4..cursor + 8];
        if kind == b"BIN\0" {
            let start = cursor + 8;
            let end = start + bin_len;
            if end > bytes.len() {
                return Err("GLB BIN chunk truncated".into());
            }
            bin = &bytes[start..end];
            cursor = end;
        }
    }
    let _ = cursor;

    let nodes = gltf
        .get("nodes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let meshes = gltf
        .get("meshes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let accessors = gltf
        .get("accessors")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let views = gltf
        .get("bufferViews")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let scenes = gltf.get("scenes").and_then(|v| v.as_array());
    let scene_index = gltf.get("scene").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let roots: Vec<usize> = scenes
        .and_then(|s| s.get(scene_index))
        .and_then(|s| s.get("nodes"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|n| n.as_u64().map(|i| i as usize))
                .collect()
        })
        .unwrap_or_else(|| (0..nodes.len()).collect());

    let mut parts = Vec::new();
    let identity = Mat4::identity();
    for root in roots {
        walk_node(
            root,
            identity,
            &nodes,
            &meshes,
            &accessors,
            &views,
            bin,
            meters_from_scene,
            &mut parts,
        )?;
    }
    if parts.is_empty() {
        return Err("GLB contains no mesh parts".into());
    }
    Ok(SceneMesh { parts })
}

fn walk_node(
    index: usize,
    parent: Mat4,
    nodes: &[Value],
    meshes: &[Value],
    accessors: &[Value],
    views: &[Value],
    bin: &[u8],
    meters_from_scene: f64,
    parts: &mut Vec<PartMesh>,
) -> Result<(), String> {
    let node = nodes
        .get(index)
        .ok_or_else(|| format!("GLB node {index} missing"))?;
    let local = node_matrix(node);
    let world = parent.mul(local);
    if let Some(mesh_index) = node.get("mesh").and_then(|v| v.as_u64()) {
        let mesh = meshes
            .get(mesh_index as usize)
            .ok_or_else(|| format!("GLB mesh {mesh_index} missing"))?;
        let name = node
            .get("name")
            .and_then(|v| v.as_str())
            .or_else(|| mesh.get("name").and_then(|v| v.as_str()))
            .unwrap_or("part")
            .to_string();
        let mut positions = Vec::new();
        let mut triangles = Vec::new();
        if let Some(prims) = mesh.get("primitives").and_then(|v| v.as_array()) {
            for prim in prims {
                append_primitive(
                    prim,
                    accessors,
                    views,
                    bin,
                    world,
                    meters_from_scene,
                    &mut positions,
                    &mut triangles,
                )?;
            }
        }
        if !positions.is_empty() {
            parts.push(PartMesh {
                name,
                positions,
                triangles,
            });
        }
    }
    if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
        for child in children {
            if let Some(i) = child.as_u64() {
                walk_node(
                    i as usize,
                    world,
                    nodes,
                    meshes,
                    accessors,
                    views,
                    bin,
                    meters_from_scene,
                    parts,
                )?;
            }
        }
    }
    Ok(())
}

fn append_primitive(
    prim: &Value,
    accessors: &[Value],
    views: &[Value],
    bin: &[u8],
    world: Mat4,
    meters_from_scene: f64,
    positions: &mut Vec<[f64; 3]>,
    triangles: &mut Vec<[u32; 3]>,
) -> Result<(), String> {
    let pos_index = prim
        .get("attributes")
        .and_then(|a| a.get("POSITION"))
        .and_then(|v| v.as_u64())
        .ok_or_else(|| "primitive missing POSITION".to_string())? as usize;
    let local = read_vec3_accessor(pos_index, accessors, views, bin)?;
    let base = positions.len() as u32;
    let scale = if meters_from_scene.abs() < 1e-18 {
        1.0
    } else {
        1.0 / meters_from_scene
    };
    for p in &local {
        let w = world.transform_point(*p);
        // glTF is Y-up. Sculta wrote [x, z, -y] from the Z-up scene, then
        // scaled by meters_per_unit. Convert back to the scene frame and units.
        let scene = [w[0] * scale, -w[2] * scale, w[1] * scale];
        positions.push(scene);
    }
    if let Some(idx) = prim.get("indices").and_then(|v| v.as_u64()) {
        let indices = read_index_accessor(idx as usize, accessors, views, bin)?;
        for chunk in indices.chunks_exact(3) {
            triangles.push([base + chunk[0], base + chunk[1], base + chunk[2]]);
        }
    } else {
        let count = local.len() as u32;
        let mut i = 0;
        while i + 2 < count {
            triangles.push([base + i, base + i + 1, base + i + 2]);
            i += 3;
        }
    }
    Ok(())
}

fn read_vec3_accessor(
    index: usize,
    accessors: &[Value],
    views: &[Value],
    bin: &[u8],
) -> Result<Vec<[f64; 3]>, String> {
    let acc = accessors
        .get(index)
        .ok_or_else(|| format!("accessor {index} missing"))?;
    if acc.get("type").and_then(|v| v.as_str()) != Some("VEC3") {
        return Err("POSITION accessor is not VEC3".into());
    }
    if acc.get("componentType").and_then(|v| v.as_u64()) != Some(5126) {
        return Err("POSITION accessor is not float32".into());
    }
    let count = acc.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let view_index =
        acc.get("bufferView")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| "POSITION accessor has no bufferView".to_string())? as usize;
    let view = views
        .get(view_index)
        .ok_or_else(|| format!("bufferView {view_index} missing"))?;
    let view_off = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let acc_off = acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let stride = view
        .get("byteStride")
        .and_then(|v| v.as_u64())
        .unwrap_or(12) as usize;
    let start = view_off + acc_off;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = start + i * stride;
        if off + 12 > bin.len() {
            return Err("POSITION data truncated".into());
        }
        let x = f32::from_le_bytes(bin[off..off + 4].try_into().unwrap()) as f64;
        let y = f32::from_le_bytes(bin[off + 4..off + 8].try_into().unwrap()) as f64;
        let z = f32::from_le_bytes(bin[off + 8..off + 12].try_into().unwrap()) as f64;
        out.push([x, y, z]);
    }
    Ok(out)
}

fn read_index_accessor(
    index: usize,
    accessors: &[Value],
    views: &[Value],
    bin: &[u8],
) -> Result<Vec<u32>, String> {
    let acc = accessors
        .get(index)
        .ok_or_else(|| format!("index accessor {index} missing"))?;
    let count = acc.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let ctype = acc
        .get("componentType")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let view_index =
        acc.get("bufferView")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| "index accessor has no bufferView".to_string())? as usize;
    let view = views
        .get(view_index)
        .ok_or_else(|| format!("bufferView {view_index} missing"))?;
    let view_off = view.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let acc_off = acc.get("byteOffset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let start = view_off + acc_off;
    let mut out = Vec::with_capacity(count);
    match ctype {
        5121 => {
            for i in 0..count {
                let off = start + i;
                if off >= bin.len() {
                    return Err("index data truncated".into());
                }
                out.push(bin[off] as u32);
            }
        }
        5123 => {
            for i in 0..count {
                let off = start + i * 2;
                if off + 2 > bin.len() {
                    return Err("index data truncated".into());
                }
                out.push(u16::from_le_bytes(bin[off..off + 2].try_into().unwrap()) as u32);
            }
        }
        5125 => {
            for i in 0..count {
                let off = start + i * 4;
                if off + 4 > bin.len() {
                    return Err("index data truncated".into());
                }
                out.push(u32::from_le_bytes(bin[off..off + 4].try_into().unwrap()));
            }
        }
        other => return Err(format!("unsupported index component type {other}")),
    }
    Ok(out)
}

fn node_matrix(node: &Value) -> Mat4 {
    if let Some(m) = node.get("matrix").and_then(|v| v.as_array()) {
        if m.len() == 16 {
            let mut vals = [0.0; 16];
            for (i, v) in m.iter().enumerate() {
                vals[i] = v.as_f64().unwrap_or(0.0);
            }
            return Mat4 { m: vals };
        }
    }
    let t = read3(node.get("translation"), [0.0, 0.0, 0.0]);
    let s = read3(node.get("scale"), [1.0, 1.0, 1.0]);
    let r = node
        .get("rotation")
        .and_then(|v| v.as_array())
        .map(|a| {
            [
                a.first().and_then(|v| v.as_f64()).unwrap_or(0.0),
                a.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0),
                a.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0),
                a.get(3).and_then(|v| v.as_f64()).unwrap_or(1.0),
            ]
        })
        .unwrap_or([0.0, 0.0, 0.0, 1.0]);
    Mat4::from_trs(t, r, s)
}

fn read3(value: Option<&Value>, default: [f64; 3]) -> [f64; 3] {
    value
        .and_then(|v| v.as_array())
        .map(|a| {
            [
                a.first().and_then(|v| v.as_f64()).unwrap_or(default[0]),
                a.get(1).and_then(|v| v.as_f64()).unwrap_or(default[1]),
                a.get(2).and_then(|v| v.as_f64()).unwrap_or(default[2]),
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

    fn transform_point(self, p: [f64; 3]) -> [f64; 3] {
        [
            self.m[0] * p[0] + self.m[4] * p[1] + self.m[8] * p[2] + self.m[12],
            self.m[1] * p[0] + self.m[5] * p[1] + self.m[9] * p[2] + self.m[13],
            self.m[2] * p[0] + self.m[6] * p[1] + self.m[10] * p[2] + self.m[14],
        ]
    }

    fn from_trs(t: [f64; 3], q: [f64; 4], s: [f64; 3]) -> Self {
        let [x, y, z, w] = q;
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
                r00 * s[0],
                r10 * s[0],
                r20 * s[0],
                0.0,
                r01 * s[1],
                r11 * s[1],
                r21 * s[1],
                0.0,
                r02 * s[2],
                r12 * s[2],
                r22 * s[2],
                0.0,
                t[0],
                t[1],
                t[2],
                1.0,
            ],
        }
    }
}
