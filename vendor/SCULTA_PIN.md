# Pinned Sculta source

This file records the engine checkout used by this test-bed repo.

| Field | Value |
| --- | --- |
| Engine repository | `https://github.com/Xuen-zz/sculta-game` |
| Branch | `game-engine-v0.4` |
| Tag | `v0.4.1` |
| Path | `vendor/sculta` (git submodule) |
| Commit | `327c3ac4f975166c537da4d818544ec2d631d245` |
| Upstream | `https://github.com/wrong-nebula/sculta` |
| Upstream pin this work started from | `36d0cfe89252ebdfd3bd8918f3783af2e897d275` |
| Engine version | `0.6.0` |
| License | MIT |

`327c3ac4f975166c537da4d818544ec2d631d245` is tag `v0.4.1` on `Xuen-zz/sculta-game`, on branch `game-engine-v0.4`. A clone of this pin gets the v0.4 procedural texture baking (`--bake-textures`, `--tex-size`, `--no-textures`) into one shared three-map atlas with a multi-threaded native bake, native `decal(...)` operators (`hazard_stripes`, `racing_stripe`, `chevron_pattern`) that project one-sided along `dir`, baked atlas sampling in CPU previews and bevel UV islands, glTF 2.0 V-axis alignment for `v_follows_image_rows` baked maps and decals, `Option<f32>` material wear/grime/grain defaults, `Scene::refresh_part` and preview order alignment, `--game-ready` / `--align-root-base`, `inspect --json` attribute names such as `TEXCOORD_0` and `TANGENT`, and the README note that this is a secondary development of `wrong-nebula/sculta`.

Rebuild:

```bash
git submodule update --init --recursive
git -C vendor/sculta rev-parse HEAD   # must print 327c3ac4f975166c537da4d818544ec2d631d245
cd vendor/sculta && cargo build --release --locked
```

Do not push to `https://github.com/wrong-nebula/sculta`. Do not substitute `https://github.com/ndbs-prj/sculta`.
