# Watchtower

Stylized medieval watchtower for a Sculta 0.6.0 modeling check. Units are millimetres. Front faces `-Y`.

## Dimensions

- Square plinth: 3400 × 3400 × 300 mm, plus a 3000 × 3000 × 180 mm step.
- Tapered keep: 2760 mm square at z=460, 1960 mm square at z=4580.
- Corbel and overhanging timber floor: keep neck 1960 mm, floor plate 3180 mm.
- Timber room: 2860 mm square, wall height 1760 mm, with posts, mid posts, sill, plate, and braces.
- Roof: gable prism, half-span 1780 mm, rise 2140 mm. Chimney 300 × 300 × 980 mm plus cap.
- Door: 820 mm wide arched opening, oak leaf with two iron straps.
- Arrow slits: 130 × 1080 mm recesses with dark liners. Top-room lookouts: 360 × 480 mm.

## Acceptance

The silhouette should read as a watchtower: square stone base, tapered shaft, wider overhanging top room, steep pitched roof, chimney, arched door, and narrow slits.

## Engine limits kept honest

Sculta 0.6.0 produced closed CSG solids and instances with flat `mat()` colors. It did not produce stone texture, wood grain, or game-ready low-poly retopology. Dark slit and window backs are separate liner boxes, not interior lighting.
