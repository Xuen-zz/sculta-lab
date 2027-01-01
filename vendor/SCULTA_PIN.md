# Pinned Sculta source

This file records the upstream checkout used by this test-bed repo.

| Field | Value |
| --- | --- |
| Upstream | `https://github.com/wrong-nebula/sculta` |
| Path | `vendor/sculta` (git submodule) |
| Commit | `36d0cfe89252ebdfd3bd8918f3783af2e897d275` |
| Upstream ref at pin time | `main` |
| Commit subject | `feat(export): add facets to curved faces in 3MF output` |
| Engine version | `0.6.0` |
| License | MIT |

Rebuild the pinned upstream checkout:

```bash
git submodule update --init --recursive
git -C vendor/sculta rev-parse HEAD   # must print the commit above
cd vendor/sculta && cargo build --release --locked
```

## Local engine development

The committed submodule pointer stays at the upstream pin above, so a fresh clone still resolves. Phase 2 and Phase 3 engine work lives only on the local branch `local/bevel-pro-stress` inside `vendor/sculta`. That branch has not been pushed to `wrong-nebula/sculta`.

| Field | Value |
| --- | --- |
| Local branch | `local/bevel-pro-stress` |
| Local commit | `cf1f5f27bb6e70d99ae9093251c5fd548e992177` |
| Parent upstream pin | `36d0cfe89252ebdfd3bd8918f3783af2e897d275` |
| Pushed upstream | no |

This lab checkout builds against that local commit:

```bash
git -C vendor/sculta rev-parse --abbrev-ref HEAD   # local/bevel-pro-stress
git -C vendor/sculta rev-parse HEAD               # cf1f5f27bb6e70d99ae9093251c5fd548e992177
(cd vendor/sculta && cargo build --release --locked)
cargo build --release
```

`game-sculta` runs `vendor/sculta/target/release/sculta` from whatever is checked out in the submodule. The lab gitlink is still the upstream pin. Recording the local SHA here does not claim an upstream push.

Upstream is read-only. Do not push to `https://github.com/wrong-nebula/sculta`. Do not substitute `https://github.com/ndbs-prj/sculta`.
