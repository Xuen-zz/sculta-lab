//! Blocking checks. Any `BlockingError` makes a build `ok: false` and fails `verify`.

use crate::error::BuildError;
use crate::export_check;
use crate::geometry::GeometryReport;
use crate::glb::SceneMesh;
use serde::Serialize;
use serde_json::Value;

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

#[derive(Debug, Clone, Serialize)]
pub struct BlockingError {
    pub code: &'static str,
    pub reason: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

impl BlockingError {
    pub fn new(code: &'static str, reason: impl Into<String>) -> Self {
        Self {
            code,
            reason: reason.into(),
            line: None,
            column: None,
        }
    }

    pub fn engine(err: BuildError) -> Self {
        Self {
            code: "engine_error",
            reason: err.reason,
            line: err.line,
            column: err.column,
        }
    }

    pub fn to_build_error(&self) -> BuildError {
        BuildError {
            line: self.line,
            column: self.column,
            reason: self.reason.clone(),
        }
    }
}

pub fn check_topology(
    report: &GeometryReport,
    allow_multi_part: bool,
    warnings: &mut Vec<String>,
    blocking: &mut Vec<BlockingError>,
) {
    let mut found = Vec::new();
    if report.connected_components != 1 {
        found.push((
            "disconnected_components",
            format!(
                "connected_components is {} (expected 1 unless allow_multi_part is true)",
                report.connected_components
            ),
        ));
    }
    if !report.floating_parts.is_empty() {
        found.push((
            "floating_parts",
            format!("floating_parts: {}", report.floating_parts.join(", ")),
        ));
    }
    for (code, reason) in found {
        if allow_multi_part {
            warnings.push(reason);
        } else {
            blocking.push(BlockingError::new(code, reason));
        }
    }
}

/// Rejects non-finite vertices and a bounding box with no volume.
pub fn check_bounds(scene: &SceneMesh, report: &GeometryReport) -> Option<BlockingError> {
    let non_finite = scene
        .parts
        .iter()
        .flat_map(|part| part.positions.iter())
        .any(|point| point.iter().any(|value| !value.is_finite()));
    if non_finite {
        return Some(BlockingError::new(
            "invalid_bounds",
            "mesh has NaN or infinite vertex positions",
        ));
    }
    let size = report.bbox.size;
    if size
        .iter()
        .any(|value| !value.is_finite() || *value <= 1e-9)
    {
        return Some(BlockingError::new(
            "invalid_bounds",
            format!(
                "bounding box has no volume: size is ({}, {}, {})",
                size[0], size[1], size[2]
            ),
        ));
    }
    None
}

/// Output expected from `--bake-textures`: `TEXCOORD_0` on every primitive, and
/// embedded base-color, metallic-roughness and occlusion maps on every material
/// the engine bakes. Glass and emissive materials are not baked by the engine.
pub fn check_textures(glb: &[u8]) -> Vec<BlockingError> {
    let (gltf, bin) = match export_check::split(glb) {
        Ok(parts) => parts,
        Err(err) => {
            return vec![BlockingError::new(
                "geometry_unreadable",
                format!("texture check cannot read GLB: {err}"),
            )]
        }
    };
    let mut blocking: Vec<BlockingError> = Vec::new();
    let mut add = |code: &'static str, reason: String| {
        if !blocking.iter().any(|item| item.reason == reason) {
            blocking.push(BlockingError::new(code, reason));
        }
    };
    let meshes = gltf.get("meshes").and_then(Value::as_array);
    for mesh in meshes.into_iter().flatten() {
        let name = mesh.get("name").and_then(Value::as_str).unwrap_or("part");
        let primitives = mesh.get("primitives").and_then(Value::as_array);
        for primitive in primitives.into_iter().flatten() {
            if !has_uv(&gltf, primitive) {
                add("missing_uv", format!("mesh '{name}' has no TEXCOORD_0 UVs"));
            }
            let material = primitive
                .get("material")
                .and_then(Value::as_u64)
                .and_then(|index| item(&gltf, "materials", index));
            let Some(material) = material else {
                add(
                    "missing_texture",
                    format!("mesh '{name}' has faces with no material, so no textures were baked for them; assign mat(...) or pbr(...)"),
                );
                continue;
            };
            if is_bake_exempt(material) {
                continue;
            }
            let missing: Vec<&str> = [
                (
                    "baseColorTexture",
                    "/pbrMetallicRoughness/baseColorTexture/index",
                ),
                (
                    "metallicRoughnessTexture",
                    "/pbrMetallicRoughness/metallicRoughnessTexture/index",
                ),
                ("occlusionTexture", "/occlusionTexture/index"),
            ]
            .into_iter()
            .filter(|(_, pointer)| !has_embedded_png(&gltf, bin, material, pointer))
            .map(|(slot, _)| slot)
            .collect();
            if !missing.is_empty() {
                let material_name = material.get("name").and_then(Value::as_str).unwrap_or("");
                add(
                    "missing_texture",
                    format!(
                        "material '{material_name}' on mesh '{name}' is missing {}",
                        missing.join(", ")
                    ),
                );
            }
        }
    }
    blocking
}

fn item<'a>(gltf: &'a Value, key: &str, index: u64) -> Option<&'a Value> {
    gltf.get(key)?.get(index as usize)
}

fn has_uv(gltf: &Value, primitive: &Value) -> bool {
    let accessor = |name: &str| {
        primitive
            .pointer(&format!("/attributes/{name}"))
            .and_then(Value::as_u64)
            .and_then(|index| item(gltf, "accessors", index))
    };
    let (Some(uv), Some(position)) = (accessor("TEXCOORD_0"), accessor("POSITION")) else {
        return false;
    };
    uv.get("type").and_then(Value::as_str) == Some("VEC2")
        && uv.get("count").and_then(Value::as_u64) == position.get("count").and_then(Value::as_u64)
}

fn is_bake_exempt(material: &Value) -> bool {
    let number = |pointer: &str| material.pointer(pointer).and_then(Value::as_f64);
    let translucent = number("/pbrMetallicRoughness/baseColorFactor/3").unwrap_or(1.0) < 0.999;
    let transmissive =
        number("/extensions/KHR_materials_transmission/transmissionFactor").unwrap_or(0.0) > 0.0;
    let emissive = material
        .get("emissiveFactor")
        .and_then(Value::as_array)
        .is_some_and(|factor| factor.iter().filter_map(Value::as_f64).any(|v| v > 0.0));
    translucent || transmissive || emissive
}

fn has_embedded_png(gltf: &Value, bin: &[u8], material: &Value, pointer: &str) -> bool {
    let image_bytes = || {
        let texture = item(gltf, "textures", material.pointer(pointer)?.as_u64()?)?;
        let image = item(gltf, "images", texture.get("source")?.as_u64()?)?;
        let view = item(gltf, "bufferViews", image.get("bufferView")?.as_u64()?)?;
        let start = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let length = view.get("byteLength")?.as_u64()? as usize;
        bin.get(start..start.checked_add(length)?)
    };
    image_bytes().is_some_and(|bytes| bytes.starts_with(PNG_MAGIC))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glb::PartMesh;
    use crate::receipt::BBox;
    use serde_json::json;

    fn report(components: u32, floating: &[&str], size: [f64; 3]) -> GeometryReport {
        GeometryReport {
            triangles: 1,
            vertices: 3,
            bbox: BBox {
                min: [0.0; 3],
                max: size,
                size,
            },
            pivot_at_bottom_center: true,
            weapon_pivot_ok: true,
            weapon_pivot_note: String::new(),
            connected_components: components,
            floating_parts: floating.iter().map(|name| name.to_string()).collect(),
        }
    }

    fn scene(point: [f64; 3]) -> SceneMesh {
        SceneMesh {
            parts: vec![PartMesh {
                name: "part".into(),
                positions: vec![point],
                triangles: Vec::new(),
            }],
        }
    }

    fn codes(items: &[BlockingError]) -> Vec<&str> {
        items.iter().map(|item| item.code).collect()
    }

    #[test]
    fn disconnected_and_floating_block_unless_multi_part_is_allowed() {
        let report = report(2, &["stray"], [1.0; 3]);
        let (mut warnings, mut blocking) = (Vec::new(), Vec::new());
        check_topology(&report, false, &mut warnings, &mut blocking);
        assert_eq!(
            codes(&blocking),
            ["disconnected_components", "floating_parts"]
        );
        assert!(warnings.is_empty());

        blocking.clear();
        check_topology(&report, true, &mut warnings, &mut blocking);
        assert!(blocking.is_empty());
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn non_finite_and_flat_bounds_block() {
        let solid = report(1, &[], [1.0, 1.0, 1.0]);
        assert!(check_bounds(&scene([0.0; 3]), &solid).is_none());
        let nan = check_bounds(&scene([f64::NAN, 0.0, 0.0]), &solid).unwrap();
        assert_eq!(nan.code, "invalid_bounds");
        let flat = report(1, &[], [1.0, 1.0, 0.0]);
        assert_eq!(
            check_bounds(&scene([0.0; 3]), &flat).unwrap().code,
            "invalid_bounds"
        );
    }

    fn glb(gltf: Value) -> Vec<u8> {
        let mut json = serde_json::to_vec(&gltf).unwrap();
        while json.len() % 4 != 0 {
            json.push(b' ');
        }
        let mut out = b"glTF".to_vec();
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&((12 + 8 + json.len() + 8 + 8) as u32).to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&json);
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(PNG_MAGIC);
        out
    }

    fn textured_material() -> Value {
        json!({
            "name": "paint",
            "pbrMetallicRoughness": {
                "baseColorTexture": { "index": 0 },
                "metallicRoughnessTexture": { "index": 0 }
            },
            "occlusionTexture": { "index": 0 }
        })
    }

    fn asset(attributes: Value, material: Option<Value>) -> Vec<u8> {
        let mut primitive = json!({ "attributes": attributes });
        let mut materials = Vec::new();
        if let Some(material) = material {
            primitive["material"] = json!(0);
            materials.push(material);
        }
        glb(json!({
            "meshes": [{ "name": "body", "primitives": [primitive] }],
            "materials": materials,
            "accessors": [
                { "type": "VEC3", "count": 3 },
                { "type": "VEC2", "count": 3 }
            ],
            "textures": [{ "source": 0 }],
            "images": [{ "bufferView": 0, "mimeType": "image/png" }],
            "bufferViews": [{ "byteOffset": 0, "byteLength": 8 }]
        }))
    }

    fn full() -> Value {
        json!({ "POSITION": 0, "TEXCOORD_0": 1 })
    }

    #[test]
    fn complete_uvs_and_maps_pass() {
        assert!(check_textures(&asset(full(), Some(textured_material()))).is_empty());
    }

    #[test]
    fn missing_uv_blocks() {
        let found = check_textures(&asset(json!({ "POSITION": 0 }), Some(textured_material())));
        assert_eq!(codes(&found), ["missing_uv"]);
    }

    #[test]
    fn unpainted_faces_and_missing_maps_block() {
        assert_eq!(
            codes(&check_textures(&asset(full(), None))),
            ["missing_texture"]
        );
        let mut material = textured_material();
        material.as_object_mut().unwrap().remove("occlusionTexture");
        let found = check_textures(&asset(full(), Some(material)));
        assert_eq!(codes(&found), ["missing_texture"]);
        assert!(found[0].reason.ends_with("is missing occlusionTexture"));
    }

    #[test]
    fn glass_and_emissive_materials_need_no_maps() {
        for material in [
            json!({ "pbrMetallicRoughness": { "baseColorFactor": [1.0, 1.0, 1.0, 0.4] } }),
            json!({ "extensions": { "KHR_materials_transmission": { "transmissionFactor": 0.7 } } }),
            json!({ "emissiveFactor": [0.8, 0.0, 0.0] }),
        ] {
            let found = check_textures(&asset(full(), Some(material.clone())));
            assert!(found.is_empty(), "{material}: {found:?}");
        }
    }
}
