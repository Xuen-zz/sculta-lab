use crate::glb::{PartMesh, SceneMesh};
use crate::receipt::BBox;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct GeometryReport {
    pub triangles: u64,
    pub vertices: u64,
    pub bbox: BBox,
    pub pivot_at_bottom_center: bool,
    pub weapon_pivot_ok: bool,
    pub weapon_pivot_note: String,
    pub connected_components: u32,
    pub floating_parts: Vec<String>,
}

pub fn analyze(scene: &SceneMesh, contact_tol: f64) -> GeometryReport {
    let mut triangles = 0u64;
    let mut vertices = 0u64;
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for part in &scene.parts {
        triangles += part.triangles.len() as u64;
        vertices += part.positions.len() as u64;
        for p in &part.positions {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
    }
    if !min[0].is_finite() {
        min = [0.0; 3];
        max = [0.0; 3];
    }
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let bbox = BBox { min, max, size };
    let pivot = pivot_at_bottom_center(&bbox, contact_tol);
    let (weapon_pivot_ok, weapon_pivot_note) = weapon_pivot(scene, &bbox, contact_tol);

    let part_boxes: Vec<Aabb> = scene.parts.iter().map(part_aabb).collect();
    let n = scene.parts.len();
    let mut parent: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for j in (i + 1)..n {
            if parts_touch(
                &scene.parts[i],
                &part_boxes[i],
                &scene.parts[j],
                &part_boxes[j],
                contact_tol,
            ) {
                union(&mut parent, i, j);
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        groups.entry(find(&mut parent, i)).or_default().push(i);
    }

    // Assembly components come from the part-contact graph. Extra welded shells
    // inside one named part add to the count, because those shells do not share
    // vertices with the rest of that part.
    let mut extra_shells = 0u32;
    for i in 0..n {
        let shells = shell_count_for_parts(scene, &[i], contact_tol);
        if shells > 1 {
            extra_shells += shells - 1;
        }
    }
    let connected_components = if n == 0 {
        0
    } else {
        groups.len() as u32 + extra_shells
    };
    let mut largest_parts: HashSet<usize> = HashSet::new();
    let mut largest_size = 0usize;
    let mut largest_volume = -1.0;
    for members in groups.values() {
        let tri_count: usize = members
            .iter()
            .map(|&i| scene.parts[i].triangles.len())
            .sum();
        let volume: f64 = members
            .iter()
            .map(|&i| {
                let b = part_boxes[i];
                (b.max[0] - b.min[0]).max(0.0)
                    * (b.max[1] - b.min[1]).max(0.0)
                    * (b.max[2] - b.min[2]).max(0.0)
            })
            .sum();
        if tri_count > largest_size || (tri_count == largest_size && volume > largest_volume) {
            largest_size = tri_count;
            largest_volume = volume;
            largest_parts = members.iter().copied().collect();
        }
    }

    let mut floating_parts = Vec::new();
    for (i, part) in scene.parts.iter().enumerate() {
        if !largest_parts.contains(&i) {
            floating_parts.push(part.name.clone());
        }
    }
    floating_parts.sort();
    floating_parts.dedup();

    GeometryReport {
        triangles,
        vertices,
        bbox,
        pivot_at_bottom_center: pivot,
        weapon_pivot_ok,
        weapon_pivot_note,
        connected_components,
        floating_parts,
    }
}

pub fn contact_tolerance(meters_from_scene: f64, bbox: Option<&BBox>) -> f64 {
    // 0.5 mm in scene units, with a floor from the model scale.
    let half_mm = if meters_from_scene > 0.0 {
        0.0005 / meters_from_scene
    } else {
        0.5
    };
    let diag = bbox
        .map(|b| (b.size[0].powi(2) + b.size[1].powi(2) + b.size[2].powi(2)).sqrt())
        .unwrap_or(0.0);
    half_mm.max(diag * 0.0003).max(1e-6)
}

fn weapon_pivot(scene: &SceneMesh, bbox: &BBox, tol: f64) -> (bool, String) {
    // Weapon pivot: primary grip centre at the origin, barrel along the front
    // axis (-Y). Front is -Y in Sculta 0.6.0.
    let grip = scene.parts.iter().find(|part| is_primary_grip(&part.name));
    let Some(grip) = grip else {
        return (
            false,
            "weapon pivot needs a primary grip part such as pistol_grip, with its centre at the origin and the barrel along -Y".into(),
        );
    };
    let grip_box = part_aabb(grip);
    let center = [
        (grip_box.min[0] + grip_box.max[0]) * 0.5,
        (grip_box.min[1] + grip_box.max[1]) * 0.5,
        (grip_box.min[2] + grip_box.max[2]) * 0.5,
    ];
    let longest = bbox.size[0].max(bbox.size[1]).max(bbox.size[2]);
    let grip_tol = tol.max(longest * 0.02).max(1e-6);
    let grip_centered = center.iter().all(|c| c.abs() <= grip_tol);
    let barrel_along_front =
        bbox.size[1] + tol >= bbox.size[0] && bbox.size[1] + tol >= bbox.size[2];
    if grip_centered && barrel_along_front {
        (true, String::new())
    } else {
        (
            false,
            format!(
                "weapon pivot expects the primary grip centre at the origin and the barrel along the front axis (-Y); grip '{}' centre is ({:.2}, {:.2}, {:.2}), bbox size is ({:.2}, {:.2}, {:.2})",
                grip.name, center[0], center[1], center[2], bbox.size[0], bbox.size[1], bbox.size[2]
            ),
        )
    }
}

fn is_primary_grip(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.contains("foregrip")
        || lower.contains("angled")
        || lower.contains("grip_rib")
        || lower.contains("grip_stop")
    {
        return false;
    }
    lower == "grip" || lower.contains("pistol_grip") || lower.ends_with("_grip")
}

fn pivot_at_bottom_center(bbox: &BBox, tol: f64) -> bool {
    let cx = (bbox.min[0] + bbox.max[0]) * 0.5;
    let cy = (bbox.min[1] + bbox.max[1]) * 0.5;
    let z_tol = tol.max(bbox.size[2] * 0.01).max(1e-6);
    let xy_tol_x = tol.max(bbox.size[0] * 0.02).max(1e-6);
    let xy_tol_y = tol.max(bbox.size[1] * 0.02).max(1e-6);
    bbox.min[2].abs() <= z_tol && cx.abs() <= xy_tol_x && cy.abs() <= xy_tol_y
}

#[derive(Clone, Copy)]
struct Aabb {
    min: [f64; 3],
    max: [f64; 3],
}

fn part_aabb(part: &PartMesh) -> Aabb {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in &part.positions {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    Aabb { min, max }
}

fn aabb_gap(a: &Aabb, b: &Aabb) -> f64 {
    let mut gap: f64 = 0.0;
    for i in 0..3 {
        let sep = if a.max[i] < b.min[i] {
            b.min[i] - a.max[i]
        } else if b.max[i] < a.min[i] {
            a.min[i] - b.max[i]
        } else {
            0.0
        };
        gap = gap.max(sep);
    }
    gap
}

fn parts_touch(_a: &PartMesh, ab: &Aabb, _b: &PartMesh, bb: &Aabb, tol: f64) -> bool {
    // Contact uses world-space mesh bounds taken from the evaluated GLB.
    // Two parts connect when those bounds overlap or the axis-aligned gap is
    // within `tol`. Boxes that overlap can count as connected even when the
    // surfaces themselves do not touch.
    aabb_gap(ab, bb) <= tol
}

fn shell_count_for_parts(scene: &SceneMesh, members: &[usize], tol: f64) -> u32 {
    let mut verts: Vec<[f64; 3]> = Vec::new();
    let mut tris: Vec<[usize; 3]> = Vec::new();
    for &i in members {
        let base = verts.len();
        verts.extend(scene.parts[i].positions.iter().copied());
        for t in &scene.parts[i].triangles {
            tris.push([
                base + t[0] as usize,
                base + t[1] as usize,
                base + t[2] as usize,
            ]);
        }
    }
    if tris.is_empty() {
        return 0;
    }
    let weld = weld_ids(&verts, (tol * 0.1).max(0.05));
    let mut parent: Vec<usize> = (0..tris.len()).collect();
    let mut first_tri_for_vert: HashMap<usize, usize> = HashMap::new();
    for (ti, tri) in tris.iter().enumerate() {
        for &vi in tri {
            let w = weld[vi];
            if let Some(&other) = first_tri_for_vert.get(&w) {
                union(&mut parent, ti, other);
            } else {
                first_tri_for_vert.insert(w, ti);
            }
        }
    }
    let mut roots = HashSet::new();
    for i in 0..tris.len() {
        roots.insert(find(&mut parent, i));
    }
    roots.len() as u32
}

fn weld_ids(verts: &[[f64; 3]], eps: f64) -> Vec<usize> {
    let q = if eps > 0.0 { 1.0 / eps } else { 1e6 };
    let mut map: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut ids = Vec::with_capacity(verts.len());
    for p in verts {
        let key = (
            (p[0] * q).round() as i64,
            (p[1] * q).round() as i64,
            (p[2] * q).round() as i64,
        );
        let next = map.len();
        let id = *map.entry(key).or_insert(next);
        ids.push(id);
    }
    ids
}

fn find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let pa = find(parent, a);
    let pb = find(parent, b);
    if pa != pb {
        parent[pb] = pa;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glb::PartMesh;

    fn box_part(name: &str, origin: [f64; 3], size: [f64; 3]) -> PartMesh {
        let [x, y, z] = origin;
        let [sx, sy, sz] = size;
        let positions = vec![
            [x, y, z],
            [x + sx, y, z],
            [x + sx, y + sy, z],
            [x, y + sy, z],
            [x, y, z + sz],
            [x + sx, y, z + sz],
            [x + sx, y + sy, z + sz],
            [x, y + sy, z + sz],
        ];
        let faces = [
            [0, 1, 2],
            [0, 2, 3],
            [4, 6, 5],
            [4, 7, 6],
            [0, 4, 5],
            [0, 5, 1],
            [1, 5, 6],
            [1, 6, 2],
            [2, 6, 7],
            [2, 7, 3],
            [3, 7, 4],
            [3, 4, 0],
        ];
        PartMesh {
            name: name.into(),
            positions,
            triangles: faces.to_vec(),
        }
    }

    #[test]
    fn touching_boxes_are_one_component() {
        let scene = SceneMesh {
            parts: vec![
                box_part("base", [-5.0, -5.0, 0.0], [10.0, 10.0, 10.0]),
                box_part("lid", [-5.0, -5.0, 10.0], [10.0, 10.0, 2.0]),
            ],
        };
        let report = analyze(&scene, 0.5);
        assert_eq!(report.connected_components, 1);
        assert!(report.floating_parts.is_empty());
        assert!(report.pivot_at_bottom_center);
    }

    #[test]
    fn separated_box_is_floating() {
        let scene = SceneMesh {
            parts: vec![
                box_part("base", [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]),
                box_part("stray", [40.0, 0.0, 20.0], [2.0, 2.0, 2.0]),
            ],
        };
        let report = analyze(&scene, 0.5);
        assert_eq!(report.connected_components, 2);
        assert_eq!(report.floating_parts, vec!["stray".to_string()]);
    }
}
