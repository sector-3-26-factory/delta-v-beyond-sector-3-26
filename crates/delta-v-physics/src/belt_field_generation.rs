// AGENTS: before modifying this file, read AGENTS.md at the repository root.
//
// Delta-V beyond Sector 3.26
// Copyright (C) 2025  Cute-Donkey
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! Deterministic asteroid generation for belts and fields.
//!
//! This module implements the procedural generation of asteroids from belt and field
//! templates. Generation is fully deterministic: given the same seed, belt/field ID,
//! cell index, and body index, the same asteroid properties are produced every time.
//!
//! Per the asteroid belt plan (plans/asteroid-belt-plan.md Phase 7):
//! - Each property (mesh, radius, rotation) draws from its own hash stream
//! - Cell identity comes from 3D grid position, not a running counter
//! - Analytic propagation at cell load, not rigid rotation
//! - Overlap separation at load time
//! - Detail level filtering as a deterministic keep-test

use bevy::prelude::*;
use delta_v_types::spatial::DVec3;
use delta_v_types::{
    AsteroidBeltTemplate, AsteroidFieldTemplate, CollisionShapeData, CollisionShapeType,
};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// A generated asteroid's properties before spawning.
#[derive(Debug, Clone)]
pub struct GeneratedAsteroid {
    /// Stable unique ID for this asteroid (seed, belt/field ID, cell, body index).
    pub stable_id: u64,
    /// World-space position at the current simulation time (f64 per ADR-0062).
    pub position: DVec3,
    /// World-space rotation.
    pub rotation: Quat,
    /// Radius in metres.
    pub radius: f32,
    /// Mass in kilograms (density * 4/3 * pi * r^3).
    pub mass: f32,
    /// Mesh template name to use.
    pub mesh_name: String,
    /// Collision shape data (scaled to radius).
    pub collision_shape: CollisionShapeData,
    /// Bounding box (scaled to radius).
    pub bounding_box: delta_v_types::BoundingBox,
    /// Orbital parameters for Keplerian motion.
    pub orbital_params: Option<OrbitalParams>,
    /// Current velocity in world space (for displaced asteroids).
    pub velocity: Vec3,
}

/// Orbital parameters for a generated asteroid.
#[derive(Debug, Clone)]
pub struct OrbitalParams {
    /// Name of the orbital parent body.
    pub orbital_parent: String,
    /// Orbital distance (semi-major axis) in metres.
    pub orbital_distance: f32,
    /// Orbital period in seconds.
    pub orbital_period: f32,
    /// Orbital eccentricity (0 = circular).
    pub orbital_eccentricity: f32,
    /// Orbital inclination in radians.
    pub orbital_inclination: f32,
    /// Initial orbital angle (mean anomaly at epoch) in radians.
    pub initial_orbital_angle: f32,
}

/// An excluded radius (Kirkwood gap) in a belt.
#[derive(Debug, Clone)]
pub struct ExcludedRadius {
    /// Orbital distance of the gap center in metres.
    pub orbital_distance: f32,
    /// Radius of the gap in metres.
    pub gap_radius: f32,
}

/// A size distribution entry.
#[derive(Debug, Clone)]
pub struct SizeDistributionEntry {
    /// Radius of asteroids in this size class in metres.
    pub radius: f32,
    /// Relative weight/probability of this size class.
    pub weight: f32,
}

/// A stable body ID for delta store tracking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StableBodyId {
    /// Whether the body belongs to a belt or field.
    pub kind: BodyKind,
    /// Stable hash-based identifier.
    pub id: u64,
}

/// Whether the body belongs to a belt or field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BodyKind {
    /// Body belongs to an asteroid belt.
    Belt,
    /// Body belongs to an asteroid field.
    Field,
}

/// Delta record for a modified asteroid.
#[derive(Debug, Clone)]
pub enum AsteroidDelta {
    /// Asteroid was destroyed.
    Destroyed {
        /// Stable ID of the destroyed asteroid.
        stable_id: StableBodyId,
    },
    /// Asteroid was displaced (knocked off orbit).
    Displaced {
        /// Stable ID of the displaced asteroid.
        stable_id: StableBodyId,
        /// New position in world space (f64 per ADR-0062).
        position: DVec3,
        /// New velocity in world space.
        velocity: Vec3,
        /// Simulation time when displacement occurred.
        timestamp: f32,
    },
    /// New asteroid added (wreck, player-built structure).
    Added {
        /// Stable ID of the new asteroid.
        stable_id: StableBodyId,
        /// Initial position in world space (f64 per ADR-0062).
        position: DVec3,
        /// Initial velocity in world space.
        velocity: Vec3,
        /// Radius in metres.
        radius: f32,
        /// Mesh template name to use.
        mesh_name: String,
        /// Simulation time when added.
        timestamp: f32,
    },
}

/// Delta store for persisting player changes to procedural asteroids.
// allow-default: Bevy Resource trait bound requires Default for init_resource
#[derive(Debug, Default, Resource)]
pub struct AsteroidDeltaStore {
    deltas: Vec<AsteroidDelta>,
}

impl AsteroidDeltaStore {
    /// Records that an asteroid was destroyed.
    pub fn record_destroyed(&mut self, stable_id: StableBodyId) {
        self.deltas.push(AsteroidDelta::Destroyed { stable_id });
    }

    /// Records that an asteroid was displaced.
    pub fn record_displaced(
        &mut self,
        stable_id: StableBodyId,
        position: DVec3,
        velocity: Vec3,
        timestamp: f32,
    ) {
        self.deltas.push(AsteroidDelta::Displaced {
            stable_id,
            position,
            velocity,
            timestamp,
        });
    }

    /// Records a new asteroid added by the player.
    pub fn record_added(
        &mut self,
        stable_id: StableBodyId,
        position: DVec3,
        velocity: Vec3,
        radius: f32,
        mesh_name: String,
        timestamp: f32,
    ) {
        self.deltas.push(AsteroidDelta::Added {
            stable_id,
            position,
            velocity,
            radius,
            mesh_name,
            timestamp,
        });
    }

    /// Gets all deltas for a specific belt/field.
    pub fn get_deltas_for(&self, kind: BodyKind, parent_id: u64) -> Vec<&AsteroidDelta> {
        self.deltas
            .iter()
            .filter(|d| match d {
                AsteroidDelta::Destroyed { stable_id }
                | AsteroidDelta::Displaced { stable_id, .. }
                | AsteroidDelta::Added { stable_id, .. } => {
                    stable_id.kind == kind && stable_id.id == parent_id
                }
            })
            .collect()
    }

    /// Gets all deltas.
    pub fn all_deltas(&self) -> &[AsteroidDelta] {
        &self.deltas
    }
}

/// Whether a cell belongs to a belt or a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellType {
    /// Cell belongs to an asteroid belt.
    Belt,
    /// Cell belongs to an asteroid field.
    Field,
}

/// Unified parameters for generating a cell (for both fields and belts).
#[derive(Debug, Clone)]
pub struct CellParams {
    /// Unique identifier for the parent belt or field.
    pub parent_id: String,
    /// Cell type: Belt or Field.
    pub cell_type: CellType,
    /// Cell index in the 3D grid (x, y, z).
    pub cell_index: (i64, i64, i64),
    /// Cell size in metres.
    pub cell_size: f32,
    /// Cell center position in local coordinates (f64 per ADR-0062).
    pub cell_center: DVec3,
    /// Belt template (for belt cells).
    pub belt_template: Option<AsteroidBeltTemplate>,
    /// Field template (for field cells).
    pub field_template: Option<AsteroidFieldTemplate>,
    /// Name of the orbital parent body (if orbiting).
    pub orbital_parent: Option<String>,
    /// Orbital distance (semi-major axis) in metres (if orbiting).
    pub orbital_distance: Option<f32>,
    /// Orbital period in seconds (if orbiting).
    pub orbital_period: Option<f32>,
    /// Orbital eccentricity (0 = circular).
    pub orbital_eccentricity: f32,
    /// Orbital inclination in radians.
    pub orbital_inclination: f32,
    /// Spatial extent of the field in metres (cube side length for box shape).
    pub extent: f32,
    /// Mean spacing between asteroids in metres.
    pub mean_spacing: f32,
    /// Excluded radii (Kirkwood gaps) in the belt.
    pub excluded_radii: Vec<ExcludedRadius>,
    /// Size distribution of asteroids.
    pub size_distribution: Vec<SizeDistributionEntry>,
    /// Material density of asteroids in kg/m³.
    pub density: f32,
    /// Random seed for deterministic generation.
    pub seed: u64,
    /// Current simulation time in seconds.
    pub simulation_time: f32,
    /// Detail level (0.0 to 1.0) for LOD filtering.
    pub detail_level: f32,
}

/// Computes the cell size for a given mean spacing and target asteroid count.
///
/// ```rust
/// # use delta_v_physics::belt_field_generation::compute_cell_size;
/// let size = compute_cell_size(23.0, 50);
/// assert!(size > 0.0);
/// ```
#[allow(clippy::cast_precision_loss)]
pub fn compute_cell_size(mean_spacing: f32, target_asteroids_per_cell: u64) -> f32 {
    let spacing_cubed = mean_spacing * mean_spacing * mean_spacing;
    let cell_volume = target_asteroids_per_cell as f32 * spacing_cubed;
    cell_volume.cbrt()
}

/// Computes the 3D grid cell index for a position relative to an origin.
#[allow(clippy::cast_possible_truncation)]
pub fn cell_index(pos: DVec3, origin: DVec3, cell_size: f32) -> (i64, i64, i64) {
    let rel = pos - origin;
    let cs = f64::from(cell_size);
    (
        (rel.x / cs).floor() as i64,
        (rel.y / cs).floor() as i64,
        (rel.z / cs).floor() as i64,
    )
}

/// Computes a stable hash for deterministic cell generation.
fn stable_hash_cell(
    seed: u64,
    parent_id: &str,
    cell_x: i64,
    cell_y: i64,
    cell_z: i64,
    body_index: u64,
    stream: &str,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    seed.hash(&mut hasher);
    parent_id.hash(&mut hasher);
    cell_x.hash(&mut hasher);
    cell_y.hash(&mut hasher);
    cell_z.hash(&mut hasher);
    body_index.hash(&mut hasher);
    stream.hash(&mut hasher);
    hasher.finish()
}

/// Checks if a cell body should be kept based on detail level.
fn detail_keep_test_cell(
    seed: u64,
    parent_id: &str,
    cell_x: i64,
    cell_y: i64,
    cell_z: i64,
    body_index: u64,
    detail_level: f32,
) -> bool {
    let hash = stable_hash_cell(
        seed, parent_id, cell_x, cell_y, cell_z, body_index, "detail",
    );
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let threshold = (detail_level * u64::MAX as f32) as u64;
    hash < threshold
}

/// Generates asteroids for a cell (unified for fields and belts).
///
/// Asteroids are distributed uniformly within the cell volume. The cell size
/// is computed to target approximately `TARGET_ASTEROIDS_PER_CELL` asteroids
/// per cell.
///
/// # Panics
/// Panics if the required template for the cell type is missing. This indicates
/// an invalid configuration that should have been caught earlier.
#[allow(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub fn generate_cell(params: &CellParams) -> Vec<GeneratedAsteroid> {
    let mut asteroids = Vec::new();

    // Cell volume and expected count
    let cell_volume = params.cell_size * params.cell_size * params.cell_size;
    let spacing_cubed = params.mean_spacing * params.mean_spacing * params.mean_spacing;
    let estimated_count = (cell_volume / spacing_cubed) as u64;
    let count = estimated_count;

    // Select the appropriate mesh list based on cell type
    let meshes: &[String] = match params.cell_type {
        CellType::Belt => {
            #[allow(clippy::expect_used)]
            let t = params
                .belt_template
                .as_ref()
                .expect("belt template must be provided for belt cells");
            &t.meshes
        }
        CellType::Field => {
            #[allow(clippy::expect_used)]
            let t = params
                .field_template
                .as_ref()
                .expect("field template must be provided for field cells");
            &t.meshes
        }
    };

    for body_index in 0..count {
        // Generate stable ID
        let stable_id = stable_hash_cell(
            params.seed,
            &params.parent_id,
            params.cell_index.0,
            params.cell_index.1,
            params.cell_index.2,
            body_index,
            "id",
        );

        // Detail level keep test
        if !detail_keep_test_cell(
            params.seed,
            &params.parent_id,
            params.cell_index.0,
            params.cell_index.1,
            params.cell_index.2,
            body_index,
            params.detail_level,
        ) {
            continue;
        }

        // Pick mesh (independent stream)
        let mesh_hash = stable_hash_cell(
            params.seed,
            &params.parent_id,
            params.cell_index.0,
            params.cell_index.1,
            params.cell_index.2,
            body_index,
            "mesh",
        );
        let mesh_name = pick_mesh(meshes, mesh_hash);

        // Pick radius (independent stream)
        let radius_hash = stable_hash_cell(
            params.seed,
            &params.parent_id,
            params.cell_index.0,
            params.cell_index.1,
            params.cell_index.2,
            body_index,
            "radius",
        );
        let radius = pick_radius(&params.size_distribution, radius_hash);

        // Generate rotation (independent stream)
        let rotation_hash = stable_hash_cell(
            params.seed,
            &params.parent_id,
            params.cell_index.0,
            params.cell_index.1,
            params.cell_index.2,
            body_index,
            "rotation",
        );
        let rotation = generate_rotation(rotation_hash);

        // Generate position within the cell
        let pos_hash_x = stable_hash_cell(
            params.seed,
            &params.parent_id,
            params.cell_index.0,
            params.cell_index.1,
            params.cell_index.2,
            body_index,
            "pos_x",
        );
        let pos_hash_y = stable_hash_cell(
            params.seed,
            &params.parent_id,
            params.cell_index.0,
            params.cell_index.1,
            params.cell_index.2,
            body_index,
            "pos_y",
        );
        let pos_hash_z = stable_hash_cell(
            params.seed,
            &params.parent_id,
            params.cell_index.0,
            params.cell_index.1,
            params.cell_index.2,
            body_index,
            "pos_z",
        );

        let x = ((pos_hash_x as f32 / u64::MAX as f32) - 0.5) * params.cell_size;
        let y = ((pos_hash_y as f32 / u64::MAX as f32) - 0.5) * params.cell_size;
        let z = ((pos_hash_z as f32 / u64::MAX as f32) - 0.5) * params.cell_size;

        let position = params.cell_center + DVec3::new(f64::from(x), f64::from(y), f64::from(z));

        // Mass from density and radius
        let mass = params.density * (4.0 / 3.0) * std::f32::consts::PI * radius * radius * radius;

        // Collision shape (sphere scaled to radius)
        let collision_shape = CollisionShapeData {
            shape_type: CollisionShapeType::Sphere { radius },
            offset: Vec3::ZERO,
        };

        // Bounding box
        let bounding_box = delta_v_types::BoundingBox {
            min: Vec3::new(-radius, -radius, -radius),
            max: Vec3::new(radius, radius, radius),
        };

        asteroids.push(GeneratedAsteroid {
            stable_id,
            position,
            rotation,
            radius,
            mass,
            mesh_name,
            collision_shape,
            bounding_box,
            orbital_params: None,
            velocity: Vec3::ZERO,
        });
    }

    asteroids
}

/// Picks a mesh from the template's mesh list using a hash.
///
/// # Panics
/// Panics if `meshes` is empty - this indicates an invalid template that should
/// have been caught by schema validation (ADR-0013: no silent fallbacks).
#[allow(
    clippy::expect_used,
    reason = "ADR-0013: invalid template is a hard error, not a silent fallback"
)]
fn pick_mesh(meshes: &[String], hash: u64) -> String {
    assert!(
        !meshes.is_empty(),
        "Template must have at least one mesh (schema validation should prevent this)"
    );
    // INVARIANT: hash is u64 and we target 64-bit only (usize = u64), so conversion never fails.
    let index = usize::try_from(hash).expect("hash fits in usize on 64-bit targets") % meshes.len();
    meshes
        .get(index)
        .cloned()
        .expect("Index within bounds due to modulo operation")
}

/// Picks a radius from the size distribution using a hash.
///
/// # Panics
/// Panics if `distribution` is empty - this indicates an invalid template that should
/// have been caught by schema validation (ADR-0013: no silent fallbacks).
#[allow(
    clippy::panic,
    reason = "ADR-0013: invalid template is a hard error, not a silent fallback; this is a logic error if reached"
)]
fn pick_radius(distribution: &[SizeDistributionEntry], hash: u64) -> f32 {
    assert!(
        !distribution.is_empty(),
        "Template must have at least one size distribution entry (schema validation should prevent this)"
    );

    let total_weight: f32 = distribution.iter().map(|e| e.weight).sum();
    // Use f64 for intermediate calculation to avoid precision loss
    #[allow(clippy::cast_precision_loss)]
    let target = (hash as f64 / u64::MAX as f64) * f64::from(total_weight);
    #[allow(clippy::cast_possible_truncation)]
    let mut target = target as f32;

    for entry in distribution {
        target -= entry.weight;
        if target <= 0.0 {
            return entry.radius;
        }
    }

    // Fallback: return the last entry's radius if floating point precision
    // caused target to be slightly > 0 after the loop.
    // This can happen when hash = u64::MAX and target = total_weight exactly.
    if let Some(last) = distribution.last() {
        return last.radius;
    }

    // This should never be reached if total_weight > 0 and hash is valid,
    // but we include a fallback with a clear panic message for safety.
    panic!(
        "pick_radius: failed to select radius from distribution (total_weight={total_weight}, hash={hash}) - this indicates a logic error"
    );
}

/// Generates a random rotation from a hash.
fn generate_rotation(hash: u64) -> Quat {
    // Use hash to generate a random quaternion
    #[allow(clippy::cast_precision_loss)]
    let x = ((hash & 0xFFFF) as f32 / 0xFFFF as f32).mul_add(2.0, -1.0);
    #[allow(clippy::cast_precision_loss)]
    let y = (((hash >> 16) & 0xFFFF) as f32 / 0xFFFF as f32).mul_add(2.0, -1.0);
    #[allow(clippy::cast_precision_loss)]
    let z = (((hash >> 32) & 0xFFFF) as f32 / 0xFFFF as f32).mul_add(2.0, -1.0);
    #[allow(clippy::cast_precision_loss)]
    let w = (((hash >> 48) & 0xFFFF) as f32 / 0xFFFF as f32).mul_add(2.0, -1.0);

    // Normalize to get a valid quaternion
    let len = (x * x + y * y + z * z + w * w).sqrt();
    if len > 0.0 {
        Quat::from_xyzw(x / len, y / len, z / len, w / len)
    } else {
        Quat::IDENTITY
    }
}

/// Separates overlapping asteroids at cell load.
///
/// Per the plan (4.11): walk every pair in stable ID order, move both along
/// the line joining their centres by half the overlap each.
///
/// # Panics
///
/// Panics if `asteroids` is empty (though the loop handles this gracefully).
/// The internal `get`/`get_mut` calls are guarded by loop bounds `i < j < len`,
/// so they cannot panic in practice.
pub fn separate_overlaps(asteroids: &mut [GeneratedAsteroid]) {
    // Sort by stable ID for deterministic order
    asteroids.sort_by_key(|a| a.stable_id);

    let len = asteroids.len();
    for i in 0..len {
        for j in (i + 1)..len {
            // Safe because i < j < len - loop bounds guarantee valid indices
            #[allow(clippy::indexing_slicing)]
            let (pos_i, radius_i) = (asteroids[i].position, asteroids[i].radius);
            #[allow(clippy::indexing_slicing)]
            let (pos_j, radius_j) = (asteroids[j].position, asteroids[j].radius);

            let delta = pos_j - pos_i;
            let distance = delta.length();
            let min_distance = radius_i + radius_j;

            if distance < f64::from(min_distance) && distance > 0.0 {
                // Move both by half the overlap
                let overlap = f64::from(min_distance) - distance;
                let correction = delta.normalize() * (overlap * 0.5);
                #[allow(clippy::indexing_slicing)]
                {
                    asteroids[i].position -= correction;
                }
                #[allow(clippy::indexing_slicing)]
                {
                    asteroids[j].position += correction;
                }
            } else if distance <= 0.0 {
                // Centers coincide - use direction from hash stream
                #[allow(clippy::cast_possible_wrap)]
                let hash = stable_hash_cell(0, "separation", i as i64, j as i64, 0, 0, "direction");
                let dir = DVec3::from(generate_rotation(hash) * Vec3::Z);
                let correction = dir * (f64::from(min_distance) * 0.5);
                #[allow(clippy::indexing_slicing)]
                {
                    asteroids[i].position -= correction;
                }
                #[allow(clippy::indexing_slicing)]
                {
                    asteroids[j].position += correction;
                }
            }
        }
    }
}

/// Propagates a displaced asteroid from its recorded timestamp to current time.
pub fn propagate_displaced_asteroid(
    position: DVec3,
    velocity: Vec3,
    timestamp: f32,
    current_time: f32,
    _orbital_params: &OrbitalParams,
) -> (DVec3, Vec3) {
    let dt = current_time - timestamp;
    if dt <= 0.0 {
        return (position, velocity);
    }

    // For simplicity, use linear propagation for displaced asteroids
    // In a full implementation, this would use Keplerian propagation
    let new_position = position + DVec3::from(velocity * dt);
    (new_position, velocity)
}

#[cfg(test)]
#[path = "belt_field_generation_tests.rs"]
mod tests;
