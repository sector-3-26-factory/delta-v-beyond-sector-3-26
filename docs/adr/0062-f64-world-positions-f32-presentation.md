# ADR-0062: f64 world data with f32 presentation

- **Status**: Accepted
- **Date**: 2026-11-07
- **Deciders**: Cute-Donkey
- **Supersedes**: ADR-0007

## Context

ADR-0007 adopted a uniformly f32 floating-origin architecture, assuming that
objects in a solar system regularly have wide distances from the world origin.
The reasoning was that f32 precision loss at billions of kilometres does not
matter because the floating origin recentres when the player comes closer,
restoring precision locally.

This assumption no longer holds for asteroid belts and fields. A belt cell can
contain hundreds of asteroids that are all far from the world origin
(e.g. ~4 × 10^11 m, about the distance from the Sun to the inner asteroid belt)
but close to each other (within a few tens of kilometres). To place an asteroid
inside its cell, the engine computes the offset between the asteroid and the
cell centre:

    relative_position = position - cell_center_local

Both `position` and `cell_center_local` are large numbers (around 4 × 10^11 m),
but the answer we want is small — a few kilometres. The problem is that `f32`
has a fixed number of significant digits, so its precision depends on the size
of the number:

| Value being stored | f32 precision at that scale |
| ------------------ | --------------------------- |
| ~4 × 10^11 m (world position) | ~32,768 m — the smallest step f32 can tell apart |
| ~1 × 10^3 m (cell offset) | ~0.0001 m — plenty of precision |

When we subtract two numbers around 4 × 10^11 m to get an offset of a few
kilometres, we lose most of our precision: the result is wrong by tens of
kilometres. An asteroid that should sit 5 km from its neighbour can end up
placed 30 km away. This is catastrophic cancellation.

A single `f32` cannot hold both the world position (which needs precision at
the 10^11 m scale) and the cell offset (which needs precision at the 10^3 m
scale) at the same time. One number cannot be both large and precise.

The fix is to keep the two numbers separate: store world positions in `f64`
(which has ~15 significant decimal digits, so it is precise at both scales),
and only convert to `f32` for Bevy's `Transform.translation`, where the value
is small (within a cell/sector) and f32 is more than adequate.

## Decision

We split position handling into two layers by precision. This is a **pure type
change** — no new component, no new ECS layer, no new position store.

### World data layer (f64)

All position data uses `DVec3` (f64): world positions, relative positions,
offsets, cell centers, generated asteroid positions.

- `FloatingOrigin.offset` is `DVec3`; `to_absolute` and `to_local` take and
  return `DVec3`.
- All position arithmetic — absolute, relative, cell-relative — is computed in
  f64.
- The f64 data lives in the existing types: `EntitySpawn.position`,
  `GeneratedAsteroid.position`, `FloatingOrigin.offset`, and so on. There is no
  wrapper component around it.

### Presentation layer (f32 — Bevy compatibility)

Bevy's `Transform.translation` (f32 `Vec3`) stays f32. It is set by casting
`(DVec3).as_f32()` at the point where world data meets presentation.

- For Bevy, the floating origin is always the local null point `(0, 0, 0)`.
- Because the value written to `Transform.translation` is small (within a
  cell/sector), f32 is adequate for it.

## Consequences

Positive:

- Eliminates catastrophic cancellation when computing relative positions of
  asteroids within a cell far from the world origin.
- f32 precision is sufficient for local presentation because values are always
  small (within a cell/sector).
- Bevy and avian3d integration remains unchanged at the engine level.
- No new component to maintain in parallel with `Transform`; the change is
  confined to types and cast sites.

Negative:

- `FloatingOrigin.offset` changes from `Vec3` to `DVec3`, affecting all callers
  of `to_absolute`/`to_local`.
- All position computation in belt/field streaming, asteroid generation, and
  spawning must use `DVec3` instead of `Vec3`.
- Every presentation boundary must remember to cast f64 → f32.

## Notes

- ADR-0007 remains in the index with status `Superseded by ADR-0062` for
  historical traceability; its content is not rewritten.
