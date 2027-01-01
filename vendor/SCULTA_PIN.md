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

Rebuild:

```bash
git submodule update --init --recursive
git -C vendor/sculta rev-parse HEAD   # must print the commit above
cd vendor/sculta && cargo build --release --locked
```

Upstream is read-only. Do not push to `https://github.com/wrong-nebula/sculta`. Do not substitute `https://github.com/ndbs-prj/sculta`.
