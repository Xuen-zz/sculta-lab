# Sci-fi corridor wall panel

Units: metres. Envelope: 2.0 m wide (X) by 3.0 m tall (Z) by 0.16 m deep (Y). The decorated front faces -Y so Sculta's front camera sees the armor. The flat back is the +Y plane at y = 0.16.

## Prompt

Modular sci-fi corridor wall panel for a 2 m by 3 m grid: recessed hexagonal armor plating, vertical structural pillars on the left and right edges, a bottom floor baseboard, an upper conduit pipe across the top, watertight flat back, game environment kit piece.

## What this recipe builds

- One structural hull: flat back plate, left and right pillars with shallow front grooves, floor baseboard, top header with a conduit channel, and a recessed bay frame.
- A darker bed in the bay.
- 171 instanced hexagonal armor tiles sitting in that bay, behind the frame face.
- A horizontal conduit with two collars across the header.
- Six pillar bolts.

## Rebuild

```bash
./vendor/sculta/target/release/sculta eval --strict --scene \
  --out models/sci-fi-corridor/exports/scene.glb \
  --render models/sci-fi-corridor/exports/quad.png --view quad --size 1024 --aa \
  models/sci-fi-corridor/model.sculta
./vendor/sculta/target/release/sculta inspect models/sci-fi-corridor/exports/scene.glb
```

Studio preview used `sculta render --scene --camera` with eye `[2.20, -6.80, 2.35]`, target `[0.0, 0.08, 1.50]`, 1280 px, `fov_y_degrees` 32.

## Last inspect of the scene GLB

- 2455 verts, 4182 tris, 3002 faces
- WT=ok, NM=0, B=0
- size 2.00 × 0.16 × 3.00 m
- 182 closed components (hull, field, conduit, two collars, 171 hexes, 6 bolts)

## Honest limits

This is a closed CSG / instanced hard-surface blockout for a 2 m × 3 m wall grid. It is not a game-ready kit: no authored UVs, no LODs, no collision mesh, no modular snap sockets, and no texture maps. Hex tiles are separate closed prisms with gaps, not a single retopo plate. The software preview is studio shading of PBR scalars, without texture maps.
