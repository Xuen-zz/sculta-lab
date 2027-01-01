# Pinned Sculta source

This file records the engine checkout used by this test-bed repo.

| Field | Value |
| --- | --- |
| Engine repository | `https://github.com/Xuen-zz/sculta-game` |
| Branch | `game-engine-v0.2` |
| Path | `vendor/sculta` (git submodule) |
| Commit | `b95dde2a4e5e3784c9392564f20f1a369ab01041` |
| Engine commit inside that tip | `cf1f5f27bb6e70d99ae9093251c5fd548e992177` |
| Upstream | `https://github.com/wrong-nebula/sculta` |
| Upstream pin this work started from | `36d0cfe89252ebdfd3bd8918f3783af2e897d275` |
| Engine version | `0.6.0` |
| License | MIT |

`b95dde2a4e5e3784c9392564f20f1a369ab01041` is the inspect-attributes commit on top of the README commit `ab5eb1307d31c3d6b7111d0befa8cb1dc907c1b5`. A clone of this pin gets the game-engine changes, the README note that this is a secondary development of `wrong-nebula/sculta`, and `inspect --json` attribute names such as `TEXCOORD_0` and `TANGENT`.

Rebuild:

```bash
git submodule update --init --recursive
git -C vendor/sculta rev-parse HEAD   # must print b95dde2a4e5e3784c9392564f20f1a369ab01041
cd vendor/sculta && cargo build --release --locked
```

Do not push to `https://github.com/wrong-nebula/sculta`. Do not substitute `https://github.com/ndbs-prj/sculta`.
