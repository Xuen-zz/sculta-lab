# Agent guide for Sculta Lab

This guide is for an external agent that builds game assets with the pinned Sculta 0.6.0 engine. The project CLI is `game-sculta`. The user's example name `./game-sculta` matches that binary.

## Hard rules

- Final deliverables must go through `game-sculta build`. Do not ship a bare `sculta eval` GLB as the final asset.
- An asset is done only when `build` exits 0 with an empty `blocking_errors` and `game-sculta verify <output_dir>` then exits 0. The rules are in [`AGENTS.md`](AGENTS.md).
- Do not post-process GLB files with external Python scripts to insert stripes, hazard marks, or insignia. Use the native `decal(...)` operator, including `hazard_stripes`, `racing_stripe`, and `chevron_pattern`.
- In `decal(...)`, `dir` is the direction the projection travels, from the projector toward the surface, and it is one-sided. To mark a top face use `dir=(0, 0, -1)`; `dir=(0, 0, 1)` marks the bottom.
- `game-sculta build` passes `--game-ready --align-root-base --bake-textures`. `--bake-textures` writes the baked base-color, metallic-roughness, and occlusion maps into the GLB. `--game-ready` enables that texture bake. `--no-textures` remains an engine escape hatch; the lab build path still requests baked textures.

The original packaging request asked for a filled-in template. That template file was not in the repository, the project store, or the open pull request, so this guide keeps the requested modeling rules and fills every engine fact from Sculta 0.6.0.

## Engine frame

The committed submodule is `https://github.com/Xuen-zz/sculta-game` at `616ac182120253983b63e76752a834c49aa6b752` (tag `v0.4`, branch `game-engine-v0.4`). That commit includes v0.4 procedural texture baking (`--bake-textures`, `--tex-size`, `--no-textures`) into one shared three-map atlas with a multi-threaded native bake, native `decal(...)` operators, CPU preview sampling of baked atlases and bevel UV islands, the README note, and inspect attribute reporting. The pin is recorded in `vendor/SCULTA_PIN.md`.

Verified against that engine checkout:

| Item | Sculta 0.6.0 |
| --- | --- |
| Coordinates | Right-handed |
| Up axis | `+Z` |
| Front | `-Y`. The face selector `front` is `-Y`. The front camera looks along `+Y` from the `-Y` side. |
| Back | `+Y` |
| Left / right | `-X` / `+X` |
| Default units | metres. This repository's game recipes declare `units("mm")`. |
| GLB export | glTF Y-up, vertices scaled to metres. The build receipt converts bounds back to the scene frame and reports them in the script unit. |

Receipt `bbox` values use the script unit named in the JSON `unit` field. The SMG recipe declares `units("mm")`, so its receipt uses millimetres. A script with no `units(...)` call uses metres.

Props, modular environments, mechs, vehicles, and architecture use a bottom-centre pivot: lowest point near `Z = 0`, and the XY centre near the origin. A weapon does not use that pivot. Its primary grip centre sits at the origin, and the barrel runs along the front axis, `-Y`.

## Build command

Build the pinned engine and this wrapper from the repository root:

```bash
git submodule update --init --recursive
git -C vendor/sculta rev-parse HEAD   # 616ac182120253983b63e76752a834c49aa6b752
(cd vendor/sculta && cargo build --release --locked)
cargo build --release
```

`game-sculta build` calls `sculta eval --game-ready --align-root-base --bake-textures`. Missing UVs are filled by the engine, so the build does not warn `missing_uv_pipeline`. `--game-ready` enables the texture bake, and `--bake-textures` asks the engine to embed those maps. The lint summary is printed on the console and stored in `result.json`.

One call evaluates the script, checks geometry, writes `model.glb`, renders `four_view.png`, and records the trace:

```bash
./target/release/game-sculta lint models/sci-fi-smg/model.sculta
./target/release/game-sculta build models/sci-fi-smg/model.sculta \
  --name sci_fi_smg \
  --out /tmp/sci_fi_smg \
  --json \
  --category weapon
```

Before `sculta eval`, the build prepends `assets/game_prelude.sculta` and lints the user's original script. Prelude helpers are `pbr`, `armor_block`, `recess_panel`, and `seam_grid`. Error lines in the receipt are mapped back to the user's script. Lint warnings do not fail the build.

`--json` makes stdout only the JSON receipt. Progress and engine logs go to stderr. `--category` defaults to `prop`. `--allow-multi-part` is off unless you pass it.

Every build writes `logs/runs/<YYYYMMDD_HHMMSS>_<asset_name>/` with `script.txt`, `result.json`, `four_view.png`, and `model.glb`. The timestamp uses the machine clock, which is UTC in this environment.

## MCP

```bash
./target/release/game-sculta mcp --root .
```

The tool name is `build_game_asset`. It uses the same build path as the CLI.

| Input | Rule |
| --- | --- |
| `name` | snake_case |
| `category` | `weapon`, `modular_env`, `prop`, `mech`, `vehicle`, or `architecture` |
| `script` | full Sculta-Pipe source |
| `allow_multi_part` | boolean, default `false` |

The tool returns the JSON receipt and the four-view PNG as an MCP image block.

The upstream `sculta-mcp` binary is unchanged and still exposes `eval`, `inspect`, `tx`, and `export`. Use `game-sculta mcp` for `build_game_asset`.

## JSON receipt

Fields: `ok`, `run_id`, `timing_ms`, `unit`, `category`, `allow_multi_part`, `artifacts` (`glb`, `preview`, `script`), `metrics` (`triangles`, `vertices`, `bbox.min`, `bbox.max`, `bbox.size`, `pivot_at_bottom_center`, `watertight`, `connected_components`, `floating_parts`), `warnings`, `lint`, `errors`, `blocking_errors`, `export_check`, `stamp`.

`blocking_errors` items are `code`, `reason`, `line`, `column`. `ok` is true only when the list is empty. `errors` repeats the same failures without the codes. `stamp` holds `algorithm`, `glb_sha256`, `script_sha256`, `preview_sha256`, and `receipt_sha256`, which `game-sculta verify` checks against the files beside `result.json`.

Each `lint` item has `code`, `line`, and `suggestion`. Codes are `excessive_flat_shading`, `negative_scale_mirror`, `missing_uv_pipeline`, and `manual_loft_chamfer`. The same findings are also copied into `warnings` as `code line N: suggestion`. `line` is the line in the user's original script.

`unit` is the script unit, such as `mm` or `m`. `bbox` is in that unit, in the Sculta scene frame: right-handed, Z up, front `-Y`.

`artifacts` paths are relative to the run directory `logs/runs/<run_id>/`: `model.glb`, `four_view.png`, and `script.txt`.

Each error has `line`, `column`, and `reason`. Sculta 0.6.0 reports script failures as `line N: reason` and does not include a column. The receipt copies the line when the engine provides it and leaves `column` null. It does not invent a location. After the prelude is prepended, that line is shifted back so it matches the user's original script. A failure inside the prelude leaves `line` null.

## Geometry rules used by the build

`connected_components` and `floating_parts` are computed in Rust from the evaluated GLB:

1. Read every mesh node, apply the node transform, and convert glTF Y-up metres back to the scene frame and script units.
2. Build a world-space axis-aligned bound for each named part or instance.
3. Two parts connect when those bounds overlap or the axis-aligned gap is at most 0.5 mm, scaled into scene units.
4. `connected_components` is the number of those contact groups, plus any extra welded shells inside a single named part.
5. `floating_parts` are the named parts outside the largest contact group.

Boxes that overlap can count as connected even when the surfaces themselves miss. The check sees the evaluated mesh bounds, and it does not replace a visual inspection of the four-view.

Unless `allow_multi_part` is true, `connected_components` other than 1, or any `floating_parts`, makes `ok` false. The run still writes the GLB, four-view, and receipt so the agent can inspect the gap. Pass `allow_multi_part: true` when the asset is meant to stay in separate pieces.

## Category thresholds

These are the thresholds the wrapper actually applies. Triangle limits are hard failures. Bbox diagonal and pivot mismatches are warnings. A non-watertight mesh, zero-thickness or non-finite bounds, an export read-back size mismatch, and missing UVs or baked textures also fail the build. Every face needs a material; glass and emissive materials need no baked maps. A disconnected assembly is a hard failure unless `allow_multi_part` is true.

| Category | Max triangles | Warn if bbox diagonal exceeds | Pivot check |
| --- | ---: | ---: | --- |
| `weapon` | 80,000 | 2,000 mm | primary grip centre at the origin, barrel along `-Y` |
| `prop` | 50,000 | 1,500 mm | bottom centre |
| `modular_env` | 120,000 | 8,000 mm | bottom centre |
| `mech` | 150,000 | 4,000 mm | bottom centre |
| `vehicle` | 150,000 | 12,000 mm | bottom centre |
| `architecture` | 200,000 | 50,000 mm | bottom centre |

A weapon is not warned for missing a bottom-centre pivot. `metrics.pivot_at_bottom_center` still reports that geometric fact.

Every category expects a watertight solid.

## Modeling rules

1. **Named parameters.** Put the controlling sizes at the top of the script as named scalars, then build from those names. Do not bury the editable dimensions inside later expressions.
2. **No unintended floating parts.** Every part that belongs to the asset must touch the assembly. A gap larger than the 0.5 mm contact tolerance shows up in `floating_parts`.
3. **Anti-blocky silhouettes.** Use profiles, bevels, and secondary forms. A raw box is a blockout, not a finished silhouette.
4. **No clipping.** Neighbouring solids may seat with a small overlap. They must not pass through each other in a way that breaks the readable shape.
5. **A-pose and hinge separation.** A character or creature stays in A-pose. A lid, door, or limb that must hinge stays a separate named part, with the hinge axis clear of the surrounding solid.
6. **Iterate, at most 3 times.** Build, read the receipt, look at `four_view.png`, then change the script. Stop after 3 build iterations unless the receipt still has errors.
7. **Weighted smooth shading.** Every finished part uses `smooth(35, weighted=true)`. Do not call `flat()`. The prelude helper `pbr(...)` applies that shade after `mat`.
8. **Hard-surface operators.** Use `bevel`, `bevel_pro`, `inset`, `imprint`, and `mirror` for chamfers, recesses, panel lines, and symmetry. Prefer `armor_block`, `recess_panel`, and `seam_grid` from the prelude when they fit. `bevel_pro(edges, w, segs=2, shape=0.5, mode="width")` accepts `offset`, `width`, `depth`, and `percent`. `bevel_vert` bevels vertices. Both drop edges whose dihedral is under 1 degree, and fall back to `bevel` if the profiled operator fails.
9. **No thin extrude2d decals through sloped faces.** Do not cut a marking by extruding a thin 2D profile through a sloped face. Seat the mark with `imprint` or `inset` on the target face, then paint the imprinted faces with `paint_decal` or `paint(..., faces="imprint")`. `mat(..., faces=)` also assigns a material to a face subset; the GLB writer splits one primitive per material. Required order: imprint on the original straight solid, then bevel or rotate, then `paint(faces="imprint")`. Do not imprint on an already beveled or sloped face.
10. **UV before export.** `game-sculta build` passes `--game-ready --bake-textures`. `--game-ready` unwraps a mesh that has no UVs, falls back to `box_uv`, writes Mikk tangents, and enables the texture bake. `--bake-textures` embeds the baked maps. A script may still call `unwrap()`, `uv()`, or `box_uv()`. A negative `scale` is not a mirror; call `mirror`. Marks belong in `decal(...)`, not in a later GLB rewrite.

## Few-shot example

Hard-surface prelude example. Units are millimetres. The build already prepends `assets/game_prelude.sculta`, so `pbr`, `armor_block`, `recess_panel`, `seam_grid`, and `paint_decal` are in scope.

```sculta
units("mm")

plate = box(48, 28, 8, z0=0)
plate = plate | imprint([(-10, -4), (10, -4), (10, 4), (-10, 4)], faces=top)
plate = plate | bevel(sharp, 1.2, segs=2)
plate = plate | paint("mark", color=(0.75, 0.18, 0.12), faces="imprint")
plate = recess_panel(plate, faces="max_z", amt=1.6, depth=-0.8)
plate = seam_grid(plate, faces="inner", du=8, dv=6, w=0.35, d=0.15)
plate = plate | mirror(y)
plate = pbr(plate, "armor", color=(0.22, 0.23, 0.25), metallic=0.55, roughness=0.38)
plate = plate | smooth(35, weighted=true)
plate = plate | unwrap()
```

`armor_block` builds a bevelled plate and mirrors it on X. `seam_grid` unions the grid bars back onto the solid. After `recess_panel`, pass `faces="inner"` so the grid lands on the recessed floor.

The older SMG recipe is `models/sci-fi-smg/model.sculta` from branch `model/sci-fi-smg`. Units are millimetres, Z is up, and the muzzle faces `-Y`. New scripts follow the prelude example above: `smooth(35, weighted=true)`, `bevel`, `inset`, `imprint`, and `mirror`. The listing below is the earlier recipe and still uses `flat()`.

```sculta
# Stylized sci-fi bullpup SMG. Millimetres, Z-up. Muzzle faces -Y.
# Hard-surface parts: receiver, rail, holo sight, angled grip, mag, vented shroud.
units("mm")
flat()

# --- layout ---
# Compact bullpup: magazine sits in the stock, behind the pistol grip.
rx = 21.0          # receiver half-width
recv_z0 = 62.0
recv_z1 = 118.0
rail_z0 = 118.0
rail_z1 = 126.5

# gunmetal / polymer / accent palette
# mat() writes colour, metallic, roughness into the GLB. Preview shading is the studio renderer.

# ========== RECEIVER (side profile extruded across X) ==========
_recv = fillet2d([
  (-78.0,  68.0, 3.0),
  (-78.0, 112.0, 3.0),
  (-52.0, 118.0, 2.0),
  (168.0, 118.0, 2.0),
  (214.0, 112.0, 3.0),
  (228.0, 100.0, 3.0),
  (228.0,  72.0, 4.0),
  (206.0,  58.0, 3.0),
  (148.0,  54.0, 2.0),
  (128.0,  58.0, 2.0),
  (118.0,  70.0, 2.0),
  ( 52.0,  70.0, 2.0),
  ( 42.0,  62.0, 2.0),
  (-18.0,  62.0, 2.0),
  (-36.0,  68.0, 2.0)
], segs=5)
receiver = extrude2d(_recv, -rx, rx, plane="yz")
  | mat("receiver_polymer", color=(0.16, 0.17, 0.18), metallic=0.18, roughness=0.62)
  | group("smg/receiver")
  | intent("seated")
  | flat()

# Upper spine plate so the top reads as a hard rail deck.
spine = box(38.0, 248.0, 6.0, at=(0.0, 46.0, 116.5))
  | bevel(vertical, 1.2, segs=2)
  | mat("spine_metal", color=(0.22, 0.23, 0.25), metallic=0.72, roughness=0.38)
  | group("smg/receiver")
  | intent("seated")
  | flat()

# Mag well opening in the stock floor (cut through the receiver).
_magwell = box(26.0, 40.0, 32.0, at=(0.0, 148.0, 60.0))
receiver = receiver | cut(_magwell)
receiver = receiver | intent("seated")

# Ejection-port recess on the right.
_eject = box(10.0, 46.0, 18.0, at=(rx - 2.0, 62.0, 96.0))
receiver = receiver | cut(_eject)

# Charging-handle slot on the left.
_slot = box(6.0, 48.0, 6.0, at=(-rx + 1.0, 28.0, 104.0))
receiver = receiver | cut(_slot)
receiver = receiver | intent("seated")

# Mag-well collar so the magazine reads as inserted, not just hanging.
magwell = box(30.0, 46.0, 18.0, at=(0.0, 148.0, 52.0))
  | bevel(vertical, 1.4, segs=1)
  | mat("receiver_polymer", color=(0.14, 0.15, 0.16), metallic=0.16, roughness=0.64)
  | group("smg/receiver")
  | intent("seated")
  | flat()
_well_hole = box(24.5, 38.0, 22.0, at=(0.0, 148.0, 52.0))
magwell = magwell | cut(_well_hole)
magwell = magwell | intent("seated")

charge_handle = box(14.0, 10.0, 8.0, at=(-rx - 8.0, 8.0, 104.0))
  | bevel(vertical, 1.0, segs=1)
  | mat("handle_metal", color=(0.28, 0.29, 0.31), metallic=0.78, roughness=0.34)
  | group("smg/receiver")
  | intent("seated")
  | flat()

# Cyan ID stripe on both sides of the receiver.
stripe_l = box(1.4, 92.0, 5.0, at=(-rx - 0.4, 18.0, 90.0))
  | mat("accent_cyan", color=(0.18, 0.72, 0.78), metallic=0.35, roughness=0.28, emissive=(0.08, 0.42, 0.48), emissive_strength=1.4)
  | group("smg/receiver")
  | intent("seated")
  | flat()
stripe_r = box(1.4, 92.0, 5.0, at=( rx + 0.4, 18.0, 90.0))
  | mat("accent_cyan", color=(0.18, 0.72, 0.78), metallic=0.35, roughness=0.28, emissive=(0.08, 0.42, 0.48), emissive_strength=1.4)
  | group("smg/receiver")
  | intent("seated")
  | flat()

# Cheek rest on the stock comb.
cheek = box(36.0, 78.0, 10.0, at=(0.0, 176.0, 122.0))
  | bevel(vertical, 1.6, segs=2)
  | mat("receiver_polymer", color=(0.15, 0.16, 0.17), metallic=0.14, roughness=0.66)
  | group("smg/stock")
  | intent("seated")
  | flat()

# Butt pad.
butt = box(40.0, 12.0, 52.0, at=(0.0, 232.0, 86.0))
  | bevel(vertical, 2.0, segs=2)
  | mat("butt_rubber", color=(0.08, 0.08, 0.09), metallic=0.04, roughness=0.88)
  | group("smg/stock")
  | intent("seated")
  | flat()

# ========== PICATINNY TOP RAIL ==========
rail_base = box(21.2, 236.0, 4.2, at=(0.0, 28.0, 121.6))
  | mat("rail_metal", color=(0.18, 0.19, 0.20), metallic=0.82, roughness=0.32)
  | group("smg/rail")
  | intent("seated")
  | flat()

_tooth = box(21.2, 5.2, 3.4, at=(0.0, 0.0, 0.0))
  | bevel(sharp, 0.35, segs=1)
rail_teeth = inst(
  _tooth | mat("rail_metal", color=(0.20, 0.21, 0.22), metallic=0.84, roughness=0.30) | flat(),
  at=[(0.0, -78.0 + i * 10.0, 125.2) for i in range(22)],
  group="smg/rail",
  name="rail_tooth"
)

# ========== HOLOGRAPHIC SIGHT ==========
holo_mount = box(24.0, 46.0, 6.0, at=(0.0, 18.0, 130.4))
  | mat("sight_metal", color=(0.14, 0.15, 0.16), metallic=0.80, roughness=0.34)
  | group("smg/sight")
  | intent("seated")
  | flat()

holo_body = box(28.0, 42.0, 26.0, at=(0.0, 18.0, 146.0))
  | bevel(vertical, 1.6, segs=2)
  | mat("sight_housing", color=(0.12, 0.13, 0.14), metallic=0.55, roughness=0.42)
  | group("smg/sight")
  | intent("seated")
  | flat()
_holo_window = box(22.0, 48.0, 18.0, at=(0.0, 18.0, 147.5))
holo_body = holo_body | cut(_holo_window)
holo_body = holo_body | intent("seated")

# Hood walls leave an open window through the sight.
holo_hood_t = box(30.0, 8.0, 4.0, at=(0.0, -2.0, 160.5))
  | mat("sight_housing", color=(0.11, 0.12, 0.13), metallic=0.50, roughness=0.44)
  | group("smg/sight")
  | intent("seated")
  | flat()
holo_hood_l = box(3.0, 8.0, 22.0, at=(-13.5, -2.0, 148.0))
  | mat("sight_housing", color=(0.11, 0.12, 0.13), metallic=0.50, roughness=0.44)
  | group("smg/sight")
  | intent("seated")
  | flat()
holo_hood_r = box(3.0, 8.0, 22.0, at=( 13.5, -2.0, 148.0))
  | mat("sight_housing", color=(0.11, 0.12, 0.13), metallic=0.50, roughness=0.44)
  | group("smg/sight")
  | intent("seated")
  | flat()

holo_glass = box(22.0, 1.4, 18.0, at=(0.0, -4.2, 147.5))
  | mat("holo_glass", color=(0.22, 0.78, 0.82, 0.38), metallic=0.04, roughness=0.06, alpha=0.38, transmission=0.78)
  | group("smg/sight")
  | intent("reveal")
  | flat()

holo_reticle = box(1.4, 0.5, 1.4, at=(0.0, -5.6, 147.5))
  | mat("reticle", color=(0.95, 0.18, 0.16), metallic=0.0, roughness=0.25, emissive=(0.95, 0.12, 0.10), emissive_strength=3.0)
  | group("smg/sight")
  | intent("reveal")
  | flat()

holo_rear = box(24.0, 1.4, 18.0, at=(0.0, 39.4, 147.5))
  | mat("holo_glass_rear", color=(0.18, 0.42, 0.48, 0.45), metallic=0.04, roughness=0.08, alpha=0.45, transmission=0.62)
  | group("smg/sight")
  | intent("reveal")
  | flat()

# Battery cap on the sight.
holo_cap = cyl(5.2, 4.0, segs=20, axis=x, at=(16.2, 28.0, 146.0))
  | mat("sight_metal", color=(0.20, 0.21, 0.22), metallic=0.76, roughness=0.36)
  | group("smg/sight")
  | intent("seated")
  | flat()

# ========== PISTOL GRIP AND TRIGGER ==========
_pg = fillet2d([
  ( 18.0, 70.0, 2.0),
  ( 48.0, 70.0, 2.0),
  ( 54.0, 22.0, 3.0),
  ( 50.0,  8.0, 3.0),
  ( 22.0,  6.0, 3.0),
  ( 14.0, 22.0, 2.5),
  ( 16.0, 52.0, 2.0)
], segs=5)
pistol_grip = extrude2d(_pg, -13.0, 13.0, plane="yz")
  | mat("grip_polymer", color=(0.10, 0.10, 0.11), metallic=0.06, roughness=0.78)
  | group("smg/controls")
  | intent("seated")
  | flat()

# Grip ribs.
_rib = box(24.0, 2.2, 3.0)
grip_ribs = inst(
  _rib | mat("grip_polymer", color=(0.08, 0.08, 0.09), metallic=0.05, roughness=0.82) | flat(),
  at=[(0.0, 32.0 + i * 4.5, 18.0 + i * 8.0) for i in range(5)],
  group="smg/controls",
  name="grip_rib"
)

trigger = box(5.0, 7.0, 18.0, at=(0.0, 32.0, 54.0))
  | rot(18, 0, 0)
  | mat("trigger_metal", color=(0.82, 0.40, 0.10), metallic=0.48, roughness=0.34)
  | group("smg/controls")
  | intent("seated")
  | flat()

_guard = fillet2d([
  ( 14.0, 68.0, 1.5),
  ( 50.0, 68.0, 1.5),
  ( 52.0, 46.0, 2.0),
  ( 46.0, 40.0, 2.0),
  ( 16.0, 40.0, 2.0),
  ( 12.0, 46.0, 2.0)
], segs=4)
_guard_hole = fillet2d([
  ( 20.0, 64.0, 1.2),
  ( 44.0, 64.0, 1.2),
  ( 46.0, 50.0, 1.5),
  ( 42.0, 45.0, 1.5),
  ( 20.0, 45.0, 1.5),
  ( 18.0, 50.0, 1.2)
], segs=4)
trigger_guard = extrude2d(_guard, -5.5, 5.5, plane="yz", holes=[_guard_hole])
  | mat("guard_polymer", color=(0.12, 0.12, 0.13), metallic=0.10, roughness=0.70)
  | group("smg/controls")
  | intent("seated")
  | flat()

# Mag release button.
mag_release = cyl(4.0, 5.0, segs=16, axis=x, at=(rx + 1.5, 122.0, 72.0))
  | mat("button_metal", color=(0.30, 0.31, 0.33), metallic=0.70, roughness=0.38)
  | group("smg/controls")
  | intent("seated")
  | flat()

# ========== DETACHABLE MAGAZINE ==========
_mag = fillet2d([
  (131.0, 70.0, 1.5),
  (165.0, 70.0, 1.5),
  (169.0,  8.0, 2.0),
  (165.0, -6.0, 2.5),
  (133.0, -8.0, 2.5),
  (127.0,  6.0, 2.0)
], segs=4)
magazine = extrude2d(_mag, -12.0, 12.0, plane="yz")
  | mat("mag_polymer", color=(0.22, 0.26, 0.18), metallic=0.08, roughness=0.72)
  | group("smg/magazine")
  | intent("seated")
  | flat()

mag_floor = box(27.0, 44.0, 6.0, at=(0.0, 148.0, -8.0))
  | bevel(vertical, 1.2, segs=1)
  | mat("mag_floor", color=(0.28, 0.30, 0.22), metallic=0.12, roughness=0.66)
  | group("smg/magazine")
  | intent("seated")
  | flat()

# Witness holes on the mag body.
_witness = cyl(2.2, 28.0, segs=12, axis=x, at=(0.0, 148.0, 18.0))
magazine = magazine | cut(_witness, at=[(0.0, 0.0, 0.0), (0.0, 0.0, 14.0), (0.0, 0.0, 28.0)])
magazine = magazine | intent("seated")

# ========== VENTED BARREL SHROUD ==========
# Octagonal shroud along Y, hollowed, then slotted.
_oct = regpoly2d(8, 22.0, rot=22.5)
shroud = extrude2d(_oct, -248.0, -82.0, plane="xz")
  | move(0.0, 0.0, 90.0)
  | mat("shroud_metal", color=(0.20, 0.21, 0.23), metallic=0.70, roughness=0.40)
  | group("smg/shroud")
  | intent("seated")
  | flat()

_shroud_bore = cyl(16.4, 170.0, segs=24, axis=y, at=(0.0, -165.0, 90.0))
shroud = shroud | cut(_shroud_bore)

# Side and top vent slots.
_vent = box(48.0, 7.0, 4.2)
shroud = shroud | cut(_vent, at=[
  (0.0, -228.0 + i * 16.0, 90.0) for i in range(8)
])
_vent_top = box(6.0, 7.0, 20.0)
shroud = shroud | cut(_vent_top, at=[
  (0.0, -220.0 + i * 16.0, 104.0) for i in range(7)
])
_vent_bot = box(6.0, 7.0, 16.0)
shroud = shroud | cut(_vent_bot, at=[
  (0.0, -220.0 + i * 16.0, 76.0) for i in range(7)
])
shroud = shroud | intent("seated")

# Rear collar where the shroud meets the receiver.
shroud_collar = pipe(24.5, 16.8, 14.0, segs=24)
  | rot(90, 0, 0)
  | move(0.0, -76.0, 90.0)
  | mat("collar_metal", color=(0.24, 0.25, 0.27), metallic=0.78, roughness=0.34)
  | group("smg/shroud")
  | intent("seated")
  | flat()

# Barrel inside the shroud, slightly proud of the muzzle.
barrel = pipe(7.4, 4.6, 188.0, segs=28)
  | rot(90, 0, 0)
  | move(0.0, -168.0, 90.0)
  | mat("barrel_steel", color=(0.32, 0.33, 0.35), metallic=0.88, roughness=0.28)
  | group("smg/barrel")
  | intent("seated")
  | flat()

muzzle = pipe(10.5, 4.8, 16.0, segs=24)
  | rot(90, 0, 0)
  | move(0.0, -258.0, 90.0)
  | mat("muzzle_steel", color=(0.26, 0.27, 0.29), metallic=0.84, roughness=0.30)
  | group("smg/barrel")
  | intent("seated")
  | flat()

# Muzzle ports.
_port = box(22.0, 4.0, 3.2)
muzzle = muzzle | cut(_port, at=[(0.0, 0.0, 4.0), (0.0, 0.0, -4.0)])
muzzle = muzzle | intent("seated")

# Front sight post near the muzzle, optional backup iron.
front_post = box(3.0, 6.0, 14.0, at=(0.0, -232.0, 114.0))
  | mat("sight_metal", color=(0.16, 0.17, 0.18), metallic=0.76, roughness=0.36)
  | group("smg/sight")
  | intent("seated")
  | flat()

# ========== ANGLED FOREGRIP ==========
# Angled foregrip: top sits under the shroud, bottom rakes toward the muzzle.
_afg = fillet2d([
  (-148.0, 76.0, 2.0),
  (-112.0, 76.0, 2.0),
  (-158.0, 24.0, 3.0),
  (-172.0, 14.0, 3.0),
  (-198.0, 18.0, 3.0),
  (-206.0, 38.0, 2.5),
  (-184.0, 66.0, 2.0)
], segs=5)
angled_grip = extrude2d(_afg, -12.0, 12.0, plane="yz")
  | mat("foregrip_polymer", color=(0.11, 0.11, 0.12), metallic=0.07, roughness=0.76)
  | group("smg/foregrip")
  | intent("seated")
  | flat()

# Lower hand stop / palm swell.
grip_stop = box(22.0, 12.0, 8.0, at=(0.0, -186.0, 12.0))
  | bevel(vertical, 1.4, segs=1)
  | mat("foregrip_polymer", color=(0.09, 0.09, 0.10), metallic=0.06, roughness=0.80)
  | group("smg/foregrip")
  | intent("seated")
  | flat()

# Short under-rail so the angled grip has a mounting clue.
under_rail = box(18.0, 70.0, 5.0, at=(0.0, -150.0, 70.0))
  | mat("rail_metal", color=(0.18, 0.19, 0.20), metallic=0.80, roughness=0.34)
  | group("smg/foregrip")
  | intent("seated")
  | flat()
```
