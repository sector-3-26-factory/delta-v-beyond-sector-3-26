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

//! Streaming system for asteroid belt sectors and fields.
//!
//! This module manages the dynamic loading and unloading of asteroid belt sectors
//! and fields based on the player's position. Per the asteroid belt plan
//! (plans/asteroid-belt-plan.md Phase 7):
//! - Belt sectors are spawned when the player is within streaming distance
//! - Fields are spawned using the same rule, measured from the field's current position
//! - Sector identity comes from orbital position, not a running counter
//! - Analytic propagation at sector load, not rigid rotation
//! - Moons are NOT streamed (they exist from world load)

use bevy::prelude::*;
use delta_v_core::{
    AppState, EntitySpawned, EntityType, FloatingOrigin, NavigationListChanged, PlayerShipEntity,
    Targetable, WorldEntityId,
};
use delta_v_types::collision::layers::ASTEROID;
use delta_v_types::{CollisionShapeData, CollisionShapeType};
use delta_v_types::{PlayerSettings, spatial::DVec3};
use std::hash::{Hash, Hasher};
use tracing::instrument;

use crate::belt_field_generation::{
    AsteroidDeltaStore, CellParams, CellType, GeneratedAsteroid, SizeDistributionEntry,
    StableBodyId, cell_index, compute_cell_size, generate_cell, propagate_displaced_asteroid,
    separate_overlaps,
};
use crate::belt_field_spawn::{AsteroidBelt, AsteroidField};
use crate::celestial::{LazyLoadMesh, OrbitalBody};
use crate::constants::{COLLISION_RELEVANCE_PX, STREAMING_DISTANCE_M};
use crate::{CollisionLayersComponent, CollisionShape, Navigable, RigidBody};

/// Target number of asteroids per cell for cell-based streaming.
///
/// This is a single constant used for both fields and belts. Cell size is
/// derived from this and the mean spacing so that each cell contains
/// approximately this many asteroids.
pub const TARGET_ASTEROIDS_PER_CELL: u64 = 10;

/// Component marking a cell that has been generated.
///
/// Replaces `BeltSector` and `GeneratedField` with a unified cell-based
/// streaming system. A cell is a cubic region of space that moves with
/// the player through the asteroid field/belt.
#[derive(Component, Clone, Debug)]
pub struct Cell {
    /// Unique identifier for the parent belt or field.
    pub parent_id: String,
    /// Cell type: Belt or Field.
    pub cell_type: CellType,
    /// Cell index in the 3D grid (x, y, z).
    pub cell_index: (i64, i64, i64),
    /// Cell size in metres.
    pub cell_size: f32,
    /// Generated asteroids in this cell.
    pub generated_asteroids: Vec<GeneratedAsteroid>,
}

/// Component storing the parent entity's `WorldEntityId` for display purposes.
///
/// Attached to streamed asteroids to identify their parent belt/field
/// for navigation list display.
#[derive(Component, Clone, Debug)]
pub struct ParentEntityId(pub String);

/// Component storing the parent entity's type for display logic.
///
/// Attached to streamed asteroids to identify whether the parent is
/// an asteroid belt or asteroid field for navigation list display.
#[derive(Component, Clone, Debug)]
pub struct ParentEntityType(pub String);

/// f64 local offset of a streamed asteroid from its parent cell.
///
/// Per ADR-0062 (f64 world positions, f32 presentation), the asteroid's
/// offset from its cell is stored in f64 so that sub-ULP offsets are never
/// lost when Bevy recomputes the child's local transform in f32. The cell
/// sits at ~4e11 m where f32 ULP is ~47 km, but asteroid offsets are only
/// ~1-30 km, so an f32 `abs - parent` computation collapses them to zero.
#[derive(Component, Clone, Copy, Debug)]
pub struct LocalOffset(pub DVec3);

/// Resource tracking which cells are currently loaded.
// allow-default: Bevy Resource trait bound requires Default for init_resource
#[derive(Debug, Default, Resource)]
pub struct LoadedCells {
    /// Currently loaded cells as (`parent_id`, `cell_type`, `cell_index`) triples.
    pub cells: Vec<(String, CellType, (i64, i64, i64))>,
}

/// System that determines which cells should be loaded based on player position.
///
/// Runs in `FixedUpdate` during `AppState::InGame` per ADR-0017.
#[instrument(target = "delta_v_physics", skip_all)]
#[allow(
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::cast_precision_loss
)]
pub fn cell_streaming_system(
    mut commands: Commands<'_, '_>,
    mut loaded_cells: ResMut<'_, LoadedCells>,
    delta_store: ResMut<'_, AsteroidDeltaStore>,
    time: Res<'_, Time<Fixed>>,
    player_settings: Res<'_, PlayerSettings>,
    player_ship: Res<'_, PlayerShipEntity>,
    player_query: Query<'_, '_, &GlobalTransform>,
    belt_query: Query<'_, '_, (Entity, &AsteroidBelt, &GlobalTransform, &OrbitalBody)>,
    field_query: Query<
        '_,
        '_,
        (
            Entity,
            &AsteroidField,
            &GlobalTransform,
            Option<&OrbitalBody>,
        ),
    >,
    existing_cells: Query<'_, '_, (Entity, &Cell)>,
    asset_server: Res<'_, AssetServer>,
    floating_origin: Res<'_, FloatingOrigin>,
    parent_query: Query<'_, '_, &GlobalTransform>,
    mut nav_list_events: MessageWriter<'_, NavigationListChanged>,
    mut spawn_events: MessageWriter<'_, EntitySpawned>,
) {
    let Ok(player_transform) = player_query.get(player_ship.0) else {
        tracing::warn!("[cell_streaming] player query failed");
        return;
    };
    let player_local_pos = player_transform.translation();
    let player_abs_pos = floating_origin.to_absolute(DVec3::from(player_local_pos));
    let simulation_time = time.elapsed_secs();
    let detail_level = player_settings.detail_level;
    tracing::debug!(
        "[cell_streaming] tick player_pos={:?} belts_found={} fields_found={}",
        player_local_pos,
        belt_query.iter().count(),
        field_query.iter().count()
    );

    // Determine which cells should be loaded
    let mut should_load: Vec<(String, CellType, (i64, i64, i64))> = Vec::new();

    // Process belts
    for (_belt_entity, belt, _belt_transform, orbital_body) in &belt_query {
        // Get the orbital parent's absolute position
        let Ok(parent_transform) = parent_query.get(orbital_body.orbital_parent) else {
            tracing::warn!(
                "[cell_streaming] Orbital parent not found for belt {:?} (parent_entity={:?})",
                belt.id,
                orbital_body.orbital_parent
            );
            continue;
        };
        let parent_abs_pos =
            floating_origin.to_absolute(DVec3::from(parent_transform.translation()));
        let player_rel_parent = player_abs_pos - parent_abs_pos;
        let player_dist = player_rel_parent.length();
        let player_z = player_rel_parent.z.abs();

        // Belt volume: torus from (orbital_distance - radial_extent/2) to (orbital_distance + radial_extent/2)
        // with vertical thickness of ±thickness/2
        let belt_inner_radius = orbital_body.orbital_distance - belt.radial_extent / 2.0;
        let belt_outer_radius = orbital_body.orbital_distance + belt.radial_extent / 2.0;
        let belt_half_thickness = belt.thickness / 2.0;

        // Distance from player to belt volume
        let radial_distance = if player_dist < f64::from(belt_inner_radius) {
            f64::from(belt_inner_radius) - player_dist
        } else if player_dist > f64::from(belt_outer_radius) {
            player_dist - f64::from(belt_outer_radius)
        } else {
            0.0 // Inside radial extent
        };

        let vertical_distance = if player_z > f64::from(belt_half_thickness) {
            player_z - f64::from(belt_half_thickness)
        } else {
            0.0 // Inside thickness
        };

        let distance_to_belt = radial_distance.hypot(vertical_distance);
        tracing::info!(
            "[cell_streaming] belt={} player_dist={:.3e} belt_inner={:.3e} belt_outer={:.3e} distance_to_belt={:.3e} STREAMING={:.3e} within={}",
            belt.id,
            player_dist,
            belt_inner_radius,
            belt_outer_radius,
            distance_to_belt,
            STREAMING_DISTANCE_M,
            distance_to_belt <= f64::from(STREAMING_DISTANCE_M)
        );

        if distance_to_belt <= f64::from(STREAMING_DISTANCE_M) {
            // Compute cell size for this belt
            let cell_size = compute_cell_size(belt.mean_spacing, TARGET_ASTEROIDS_PER_CELL);

            // Find the cell index for the player's position relative to the belt center
            let belt_center = parent_abs_pos; // Belt center is at the orbital parent position
            let player_cell = cell_index(player_abs_pos, belt_center, cell_size);

            // Load 3x3x3 cells around player's cell
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let cell_index =
                            (player_cell.0 + dx, player_cell.1 + dy, player_cell.2 + dz);
                        should_load.push((belt.id.clone(), CellType::Belt, cell_index));
                    }
                }
            }
        }
    }

    // Process fields
    for (_field_entity, field, field_transform, _orbital_body) in &field_query {
        let field_pos = field_transform.translation();
        let distance = player_local_pos.distance(field_pos);
        tracing::info!(
            "[cell_streaming] field={} field_pos={:?} player_pos={:?} distance={:.3e} STREAMING={:.3e} within={}",
            field.id,
            field_pos,
            player_local_pos,
            distance,
            STREAMING_DISTANCE_M,
            distance <= STREAMING_DISTANCE_M
        );
        if distance <= STREAMING_DISTANCE_M {
            // Compute cell size for this field
            let cell_size = compute_cell_size(field.mean_spacing, TARGET_ASTEROIDS_PER_CELL);

            // Find the cell index for the player's position relative to the field center
            let field_center = DVec3::from(field_pos);
            let player_cell = cell_index(DVec3::from(player_local_pos), field_center, cell_size);

            // Load 3x3x3 cells around player's cell
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let cell_index =
                            (player_cell.0 + dx, player_cell.1 + dy, player_cell.2 + dz);
                        should_load.push((field.id.clone(), CellType::Field, cell_index));
                    }
                }
            }
        }
    }
    tracing::info!("[cell_streaming] should_load={:?}", should_load);

    // Despawn cells that are no longer needed
    let mut to_despawn: Vec<Entity> = Vec::new();
    for (entity, cell) in &existing_cells {
        let still_needed = should_load.iter().any(|(id, cell_type, idx)| {
            id == &cell.parent_id && *cell_type == cell.cell_type && *idx == cell.cell_index
        });
        if !still_needed {
            to_despawn.push(entity);
            loaded_cells.cells.retain(|(id, ct, idx)| {
                id != &cell.parent_id || *ct != cell.cell_type || *idx != cell.cell_index
            });
        }
    }
    for entity in to_despawn {
        commands.entity(entity).despawn();
    }

    // Spawn new cells that are needed
    for (_belt_entity, belt, _belt_transform, orbital_body) in &belt_query {
        for (belt_id, cell_type, cell_index) in &should_load {
            if belt_id != &belt.id || *cell_type != CellType::Belt {
                continue;
            }

            // Check if already loaded
            let already_loaded = existing_cells.iter().any(|(_, c)| {
                c.parent_id == *belt_id && c.cell_type == *cell_type && c.cell_index == *cell_index
            });
            if already_loaded {
                continue;
            }

            // Get the orbital parent's absolute position
            let Ok(parent_transform) = parent_query.get(orbital_body.orbital_parent) else {
                tracing::warn!(
                    "[cell_streaming] Orbital parent not found for belt {:?} (parent_entity={:?})",
                    belt.id,
                    orbital_body.orbital_parent
                );
                continue;
            };
            let parent_abs_pos =
                floating_origin.to_absolute(DVec3::from(parent_transform.translation()));

            // Compute cell size and cell center
            let cell_size = compute_cell_size(belt.mean_spacing, TARGET_ASTEROIDS_PER_CELL);
            let belt_center = parent_abs_pos;
            let cell_center_local = floating_origin.to_local(
                belt_center
                    + DVec3::new(
                        cell_index.0 as f64 * f64::from(cell_size),
                        cell_index.1 as f64 * f64::from(cell_size),
                        cell_index.2 as f64 * f64::from(cell_size),
                    )
                    + DVec3::splat(f64::from(cell_size) * 0.5),
            );

            // Build cell params
            let params = build_cell_params(
                belt,
                orbital_body,
                CellType::Belt,
                *cell_index,
                cell_size,
                cell_center_local,
                simulation_time,
                detail_level,
            );

            // Generate asteroids for this cell
            let mut asteroids = generate_cell(&params);

            // Apply delta store modifications
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            belt_id.hash(&mut hasher);
            let belt_hash = hasher.finish();
            apply_deltas_to_cell(
                &mut asteroids,
                &delta_store,
                StableBodyId {
                    kind: crate::belt_field_generation::BodyKind::Belt,
                    id: belt_hash,
                },
                simulation_time,
            );

            // Separate overlaps
            separate_overlaps(&mut asteroids);

            // Spawn the cell entity at its local position
            let cell_entity = commands
                .spawn((
                    Name::new(format!("Cell: {belt_id} cell {cell_index:?}")),
                    Transform::from_translation(cell_center_local.as_vec3()),
                    Cell {
                        parent_id: belt_id.clone(),
                        cell_type: *cell_type,
                        cell_index: *cell_index,
                        cell_size,
                        generated_asteroids: asteroids.clone(),
                    },
                ))
                .id();

            tracing::debug!(
                "[cell_streaming] SPAWNED cell entity={:?} name=\"Cell: {belt_id} cell {cell_index:?}\" pos={:?}",
                cell_entity,
                cell_center_local
            );

            // Spawn each asteroid as a child entity
            tracing::info!(
                "[cell_streaming] SPAWNING cell={:?} belt={} asteroids={}",
                cell_index,
                belt_id,
                asteroids.len()
            );
            for asteroid in asteroids {
                let stable_id = asteroid.stable_id;
                let position = asteroid.position;

                // Cell center is at cell_center_local in local coordinates.
                // The relative position from cell entity to asteroid is asteroid.position - cell_center_local.
                let relative_position = position - cell_center_local;

                let entity_id = format!("asteroid_{stable_id}");
                let asteroid_entity = spawn_generated_asteroid(
                    &mut commands,
                    &asset_server,
                    asteroid,
                    cell_entity,
                    relative_position,
                    belt_id,
                    "asteroid_belt",
                );

                // Emit EntitySpawned notification for listeners (e.g., navigation list)
                spawn_events.write(EntitySpawned {
                    id: entity_id.clone(),
                    entity_type: "asteroid".to_string(),
                    world_entity_id: entity_id.clone(),
                    entity: asteroid_entity,
                });
            }

            // Track as loaded
            loaded_cells
                .cells
                .push((belt_id.clone(), *cell_type, *cell_index));
        }
    }

    // Spawn new field cells that are needed
    for (_field_entity, field, field_transform, orbital_body) in &field_query {
        for (field_id, cell_type, cell_index) in &should_load {
            if field_id != &field.id || *cell_type != CellType::Field {
                continue;
            }

            // Check if already loaded
            let already_loaded = existing_cells.iter().any(|(_, c)| {
                c.parent_id == *field_id && c.cell_type == *cell_type && c.cell_index == *cell_index
            });
            if already_loaded {
                continue;
            }

            // Compute cell size and cell center
            let cell_size = compute_cell_size(field.mean_spacing, TARGET_ASTEROIDS_PER_CELL);
            let field_center = DVec3::from(field_transform.translation());
            let cell_center_local = floating_origin.to_local(
                field_center
                    + DVec3::new(
                        cell_index.0 as f64 * f64::from(cell_size),
                        cell_index.1 as f64 * f64::from(cell_size),
                        cell_index.2 as f64 * f64::from(cell_size),
                    )
                    + DVec3::splat(f64::from(cell_size) * 0.5),
            );

            // Build cell params
            let params = build_cell_params_field(
                field,
                orbital_body,
                CellType::Field,
                *cell_index,
                cell_size,
                cell_center_local,
                simulation_time,
                detail_level,
            );

            // Generate asteroids for this cell
            let mut asteroids = generate_cell(&params);

            // Apply delta store modifications
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            field_id.hash(&mut hasher);
            let field_hash = hasher.finish();
            apply_deltas_to_cell(
                &mut asteroids,
                &delta_store,
                StableBodyId {
                    kind: crate::belt_field_generation::BodyKind::Field,
                    id: field_hash,
                },
                simulation_time,
            );

            // Separate overlaps
            separate_overlaps(&mut asteroids);

            // Spawn the cell entity at its local position
            let cell_entity = commands
                .spawn((
                    Name::new(format!("Cell: {field_id} cell {cell_index:?}")),
                    Transform::from_translation(cell_center_local.as_vec3()),
                    Cell {
                        parent_id: field_id.clone(),
                        cell_type: *cell_type,
                        cell_index: *cell_index,
                        cell_size,
                        generated_asteroids: asteroids.clone(),
                    },
                ))
                .id();

            // Spawn each asteroid as a child entity
            tracing::info!(
                "[cell_streaming] SPAWNING cell={:?} field={} asteroids={}",
                cell_index,
                field_id,
                asteroids.len()
            );
            for asteroid in asteroids {
                let stable_id = asteroid.stable_id;
                let position = asteroid.position;

                // Cell center is at cell_center_local in local coordinates.
                // The relative position from cell entity to asteroid is asteroid.position - cell_center_local.
                let relative_position = position - cell_center_local;

                let entity_id = format!("asteroid_{stable_id}");
                let asteroid_entity = spawn_generated_asteroid(
                    &mut commands,
                    &asset_server,
                    asteroid,
                    cell_entity,
                    relative_position,
                    field_id,
                    "asteroid_field",
                );

                // Emit EntitySpawned notification for listeners (e.g., navigation list)
                spawn_events.write(EntitySpawned {
                    id: entity_id.clone(),
                    entity_type: "asteroid".to_string(),
                    world_entity_id: entity_id.clone(),
                    entity: asteroid_entity,
                });
            }

            // Track as loaded
            loaded_cells
                .cells
                .push((field_id.clone(), *cell_type, *cell_index));
        }
    }
    // Emit event so navigation list rebuilds with new asteroids
    nav_list_events.write(NavigationListChanged);
}

/// Builds unified cell parameters for both fields and belts.
#[allow(clippy::too_many_arguments)]
fn build_cell_params(
    belt: &AsteroidBelt,
    orbital_body: &OrbitalBody,
    cell_type: CellType,
    cell_index: (i64, i64, i64),
    cell_size: f32,
    cell_center: DVec3,
    simulation_time: f32,
    detail_level: f32,
) -> CellParams {
    // Convert excluded radii from the belt component (already in SI units)
    let excluded_radii: Vec<crate::belt_field_generation::ExcludedRadius> = belt
        .excluded_radii
        .iter()
        .map(|e| crate::belt_field_generation::ExcludedRadius {
            orbital_distance: e.orbital_distance,
            gap_radius: e.gap_radius,
        })
        .collect();

    // Convert size distribution from the belt component
    let size_distribution: Vec<SizeDistributionEntry> = belt
        .size_distribution
        .iter()
        .map(|s| SizeDistributionEntry {
            radius: s.radius,
            weight: s.weight,
        })
        .collect();

    CellParams {
        parent_id: belt.id.clone(),
        cell_type,
        cell_index,
        cell_size,
        cell_center,
        belt_template: Some(belt.template.clone()),
        field_template: None,
        orbital_parent: Some(orbital_body.orbital_parent.to_string()),
        orbital_distance: Some(orbital_body.orbital_distance),
        orbital_period: Some(orbital_body.orbital_period),
        orbital_eccentricity: orbital_body.orbital_eccentricity,
        orbital_inclination: orbital_body.orbital_inclination,
        extent: belt.radial_extent,
        mean_spacing: belt.mean_spacing,
        excluded_radii,
        size_distribution,
        density: belt.density,
        seed: belt.seed,
        simulation_time,
        detail_level,
    }
}

/// Builds unified cell parameters for a field.
#[allow(clippy::too_many_arguments)]
fn build_cell_params_field(
    field: &AsteroidField,
    orbital_body: Option<&OrbitalBody>,
    cell_type: CellType,
    cell_index: (i64, i64, i64),
    cell_size: f32,
    cell_center: DVec3,
    simulation_time: f32,
    detail_level: f32,
) -> CellParams {
    // Convert size distribution from the field component
    let size_distribution: Vec<SizeDistributionEntry> = field
        .size_distribution
        .iter()
        .map(|s| SizeDistributionEntry {
            radius: s.radius,
            weight: s.weight,
        })
        .collect();

    CellParams {
        parent_id: field.id.clone(),
        cell_type,
        cell_index,
        cell_size,
        cell_center,
        belt_template: None,
        field_template: Some(field.template.clone()),
        orbital_parent: orbital_body.map(|ob| ob.orbital_parent.to_string()),
        orbital_distance: orbital_body.map(|ob| ob.orbital_distance),
        orbital_period: orbital_body.map(|ob| ob.orbital_period),
        orbital_eccentricity: 0.0,
        orbital_inclination: 0.0,
        extent: field.extent,
        mean_spacing: field.mean_spacing,
        excluded_radii: vec![],
        size_distribution,
        density: field.density,
        seed: field.seed,
        simulation_time,
        detail_level,
    }
}

/// Applies delta store modifications to a cell's asteroids.
fn apply_deltas_to_cell(
    asteroids: &mut Vec<GeneratedAsteroid>,
    delta_store: &AsteroidDeltaStore,
    parent_id: StableBodyId,
    simulation_time: f32,
) {
    // Engine-internal constant for dynamically spawned asteroids (wrecks, player structures).
    // Not a gameplay tuning parameter — these entities are transient and not part of
    // the designed world. Density is fixed at 3000 kg/m³ (typical rock) to avoid
    // requiring a schema field for ephemeral entities. ADR-0014: engine constant.
    const DEFAULT_DYNAMIC_ASTEROID_DENSITY: f32 = 3000.0; // kg/m³ (typical rock)

    let deltas = delta_store.get_deltas_for(parent_id.kind, parent_id.id);
    for delta in deltas {
        match delta {
            crate::belt_field_generation::AsteroidDelta::Destroyed { stable_id } => {
                asteroids.retain(|a| a.stable_id != stable_id.id);
            }
            crate::belt_field_generation::AsteroidDelta::Displaced {
                stable_id,
                position,
                velocity,
                timestamp,
            } => {
                if let Some(asteroid) = asteroids.iter_mut().find(|a| a.stable_id == stable_id.id)
                    && let Some(orbital_params) = asteroid.orbital_params.as_ref()
                {
                    let (new_pos, _new_vel) = propagate_displaced_asteroid(
                        *position,
                        *velocity,
                        *timestamp,
                        simulation_time,
                        orbital_params,
                    );
                    asteroid.position = new_pos;
                }
            }
            crate::belt_field_generation::AsteroidDelta::Added {
                stable_id,
                position,
                velocity,
                radius,
                mesh_name,
                timestamp: _timestamp,
            } => {
                // Add new asteroid from delta - create GeneratedAsteroid from delta data
                let collision_shape = CollisionShapeData {
                    shape_type: CollisionShapeType::Sphere { radius: *radius },
                    offset: Vec3::ZERO,
                };
                let bounding_box = delta_v_types::BoundingBox {
                    min: Vec3::new(-*radius, -*radius, -*radius),
                    max: Vec3::new(*radius, *radius, *radius),
                };
                let mass = DEFAULT_DYNAMIC_ASTEROID_DENSITY
                    * (4.0 / 3.0)
                    * std::f32::consts::PI
                    * radius
                    * radius
                    * radius;

                asteroids.push(GeneratedAsteroid {
                    stable_id: stable_id.id,
                    position: *position,
                    rotation: Quat::IDENTITY,
                    radius: *radius,
                    mass,
                    mesh_name: mesh_name.clone(),
                    collision_shape,
                    bounding_box,
                    orbital_params: None, // Added asteroids don't have orbital params by default
                    velocity: *velocity,
                });
            }
        }
    }
}

/// Spawns a generated asteroid as an entity.
///
/// Returns the spawned Bevy `Entity` so callers can emit `EntitySpawned`.
fn spawn_generated_asteroid(
    commands: &mut Commands<'_, '_>,
    _asset_server: &Res<'_, AssetServer>,
    asteroid: GeneratedAsteroid,
    parent: Entity,
    relative_position: DVec3,
    parent_name: &str,
    parent_type: &str,
) -> Entity {
    let entity_id = format!("asteroid_{}", asteroid.stable_id);

    // The template mesh's collision shape radius (metres).
    // The mesh is authored at this radius; we scale by (asteroid.radius / template_radius)
    // to match the generated size. This uses the actual template data, not a hardcoded constant.
    // Per ADR-0013: invalid template (non-sphere collision shape) is a hard error.
    // INVARIANT: All asteroid templates must use sphere collision shapes. This is validated
    // at world load time, so this unreachable should never occur in a valid world.
    let delta_v_types::CollisionShapeType::Sphere {
        radius: template_radius,
    } = asteroid.collision_shape.shape_type
    else {
        unreachable!(
            "Asteroid template {} has non-sphere collision shape ({:?}); all asteroid templates must use sphere collision shapes",
            asteroid.mesh_name, asteroid.collision_shape.shape_type
        )
    };

    tracing::info!(
        "[spawn_generated_asteroid] id={} parent={} parent_type={} abs_pos={:?} rel_pos={:?} rel_pos_len={:.3}",
        entity_id,
        parent_name,
        parent_type,
        asteroid.position,
        relative_position,
        relative_position.length()
    );

    let mut entity_commands = commands.spawn((
        Name::new(format!("Asteroid: {entity_id}")),
        Transform::from_translation(relative_position.as_vec3())
            .with_rotation(asteroid.rotation)
            .with_scale(Vec3::splat(asteroid.radius / template_radius)),
        RigidBody::new(asteroid.mass, 1.0),
        CollisionShape(asteroid.collision_shape),
        CollisionLayersComponent::new(ASTEROID),
        Navigable,
        Targetable,
        EntityType("asteroid".to_string()),
        WorldEntityId(entity_id),
        ParentEntityId(parent_name.to_string()),
        ParentEntityType(parent_type.to_string()),
        LocalOffset(relative_position),
        LazyLoadMesh {
            min_screen_radius_px: crate::celestial::ALWAYS_VISIBLE_SCREEN_RADIUS_PX,
            loaded: false,
            mesh_path: format!("templates/{}/mesh.glb", asteroid.mesh_name),
            current_screen_radius_px: 0.0,
            collision_relevance_px: COLLISION_RELEVANCE_PX,
            mesh_child_entities: Vec::new(),
        },
    ));

    // Add orbital parameters if present
    if let Some(orbital) = asteroid.orbital_params {
        entity_commands.insert(crate::celestial::OrbitalBody {
            orbital_parent: Entity::PLACEHOLDER,
            orbital_distance: orbital.orbital_distance,
            orbital_period: orbital.orbital_period,
            orbital_eccentricity: orbital.orbital_eccentricity,
            orbital_inclination: orbital.orbital_inclination,
            initial_orbital_angle: orbital.initial_orbital_angle,
        });
        entity_commands.insert(crate::OrbitalParentId(orbital.orbital_parent));
    }

    let asteroid_entity = entity_commands.id();
    entity_commands.set_parent_in_place(parent);
    asteroid_entity
}

/// Plugin for belt and field streaming.
pub struct BeltFieldStreamingPlugin;

/// Re-asserts each streamed asteroid's local transform from its f64 [`LocalOffset`].
///
/// Per ADR-0062 (f64 world positions, f32 presentation), the asteroid's offset
/// from its parent cell is stored in f64 and written into the f32 `Transform`
/// every frame. Without this, Bevy's transform propagation recomputes the
/// child's local transform as `global - parent` in f32, and at cell distances
/// of ~4e11 m the f32 ULP (~47 km) is larger than the asteroid offsets
/// (~1-30 km), so the X and Z components collapse to zero.
///
/// Runs in `Update` so it re-asserts after every transform-propagation pass.
#[allow(clippy::needless_pass_by_value)] // Query parameters are passed by value per Bevy API requirements
pub fn reassert_asteroid_local_offsets(
    mut asteroids: Query<'_, '_, (Entity, &mut Transform, &LocalOffset), With<Navigable>>,
) {
    for (entity, mut transform, offset) in asteroids.iter_mut() {
        let expected = offset.0.as_vec3();
        if transform.translation != expected {
            tracing::debug!(
                "[ASTEROID-OFFSET] entity={:?} was {:?}, re-asserting to {:?}",
                entity,
                transform.translation,
                expected,
            );
            transform.translation = expected;
        }
    }
}

impl Plugin for BeltFieldStreamingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LoadedCells>()
            .init_resource::<AsteroidDeltaStore>()
            .add_systems(
                FixedUpdate,
                cell_streaming_system.run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                Update,
                reassert_asteroid_local_offsets.run_if(in_state(AppState::InGame)),
            );
    }
}

#[cfg(test)]
#[path = "belt_field_streaming_tests.rs"]
mod tests;
