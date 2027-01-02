# Pinned Sculta source

This file records the engine checkout used by this test-bed repo.

| Field | Value |
| --- | --- |
| Engine repository | `https://github.com/Xuen-zz/sculta-game` |
| Branch | `game-engine-v0.4` |
| Path | `vendor/sculta` (git submodule) |
| Commit | `c667e28bb4472ed4d754d35f3079dc71df384a9b` |
| Upstream | `https://github.com/wrong-nebula/sculta` |
| Upstream pin this work started from | `36d0cfe89252ebdfd3bd8918f3783af2e897d275` |
| Engine version | `0.6.0` |
| License | MIT |

`c667e28bb4472ed4d754d35f3079dc71df384a9b` is the `game-engine-v0.4` tip on `Xuen-zz/sculta-game`. A clone of this pin gets the v0.4 procedural texture baking (`--bake-textures`, `--tex-size`, `--no-textures`), native `decal(...)` operators (`hazard_stripes`, `racing_stripe`, `chevron_pattern`), baked atlas sampling in CPU previews and bevel UV islands, `--game-ready` / `--align-root-base`, `inspect --json` attribute names such as `TEXCOORD_0` and `TANGENT`, and the README note that this is a secondary development of `wrong-nebula/sculta`.

Rebuild:

```bash
git submodule update --init --recursive
git -C vendor/sculta rev-parse HEAD   # must print c667e28bb4472ed4d754d35f3079dc71df384a9b
cd vendor/sculta && cargo build --release --locked
```

Do not push to `https://github.com/wrong-nebula/sculta`. Do not substitute `https://github.com/ndbs-prj/sculta`.
