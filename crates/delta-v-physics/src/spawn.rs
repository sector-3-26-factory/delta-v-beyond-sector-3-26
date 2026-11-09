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

//! Celestial body spawning systems.
//!
//! Per ADR-0047 (centralized spawning), this module contains the spawn systems
//! for celestial bodies (suns, planets, asteroids). Each system is named
//! `spawn_<entity_type>` and listens for `SpawnEntity` events.
//!
//! See ADR-0038 (entity template system) and ADR-0055 (Keplerian orbits + SOI gravity).

use bevy::light::{NotShadowCaster, PointLight};
use bevy::prelude::*;
use delta_v_core::{
    DebugAxesEligible, EntitySpawned, EntityType, RenderLayer, SpawnEntity, Targetable,
    WorldEntityId,
};
use delta_v_types::{
    compute_debug_axis_length, require_mass, scale_bounding_box, scale_collision_shape,
};

use crate::celestial::{ALWAYS_VISIBLE_SCREEN_RADIUS_PX, LazyLoadMesh, Moon};
use crate::constants::COLLISION_RELEVANCE_PX;
use crate::{
    CollisionLayersComponent, CollisionShape, MassSource, Navigable, OrbitalBody, OrbitalParentId,
    Planet, RigidBody, StaticBody, Sun,
};

// ---------------------------------------------------------------------------
// Spawn systems
// ---------------------------------------------------------------------------

/// Spawns a sun entity from a `SpawnEntity` event.
///
/// Per ADR-0017, this system runs in `FixedUpdate` at 60 Hz.
///
/// # Panics
///
/// Panics if the template is missing required fields. This is intentional per
/// ADR-0013 (no silent fallbacks).
#[allow(
    clippy::needless_pass_by_value,
    clippy::cast_possible_truncation,
    clippy::expect_used
)]
pub fn spawn_sun(
    mut events: MessageReader<'_, '_, SpawnEntity>,
    mut commands: Commands<'_, '_>,
    mut spawn_events: MessageWriter<'_, EntitySpawned>,
    _asset_server: Res<'_, AssetServer>,
) {
    for spawn in events.read() {
        // Use the template from the event (already loaded by WorldPlugin)
        let delta_v_types::EntityTemplate::Sun(sun_template) = &spawn.template.template else {
            continue;
        };

        // ADR-0058: mass belongs to the world entity. A body with no declared
        // mass is a world authoring error and a hard failure, never a default.
        // Mass is NOT scaled - it is used as-is or overridden.
        let mass = require_mass(&spawn.id, spawn.mass);

        // Extract collision shape data
        let collision_shape_data = sun_template.collision_shape;

        // Extract bounding box for debug axes computation
        let bbox = &sun_template.bounding_box;
        // Use the maximum scale component for uniform scaling
        let scale_factor = spawn.scale.x.max(spawn.scale.y).max(spawn.scale.z);
        // Scale the bounding box for debug axis computation
        let scaled_bbox = scale_bounding_box(bbox, scale_factor);
        let axis_length = compute_debug_axis_length(&scaled_bbox);

        let entity_id = spawn.id.clone();

        // Spawn the sun entity
        // Per ADR-0053, NotShadowCaster is a VFX exemption - prevents the sun mesh
        // from blocking its own light.
        let sun_entity = commands
            .spawn((
                Name::new(format!("Sun: {entity_id}")),
                Transform::from_translation(spawn.position.as_vec3())
                    .with_rotation(spawn.rotation)
                    .with_scale(spawn.scale),
                RigidBody::new(mass, 1.0),
                MassSource,
                Sun {
                    rotation_period: sun_template.rotation_period,
                },
                Navigable,
                Targetable,
                EntityType("sun".to_string()),
                WorldEntityId(entity_id.clone()),
                LazyLoadMesh {
                    min_screen_radius_px: ALWAYS_VISIBLE_SCREEN_RADIUS_PX, // Load sun at large distances
                    loaded: false,
                    mesh_path: spawn.mesh_path(),
                    current_screen_radius_px: 0.0,
                    collision_relevance_px: COLLISION_RELEVANCE_PX,
                    mesh_child_entities: Vec::new(),
                },
                DebugAxesEligible::new(entity_id.clone(), axis_length),
                NotShadowCaster,
                RenderLayer::Gameplay.render_layers(),
                // The sun's PointLight child is parented here, and a PointLight
                // requires InheritedVisibility. Without Visibility on this parent
                // the child inherits nothing and Bevy logs warning B0004.
                Visibility::default(),
            ))
            .id();

        // Emit EntitySpawned notification for listeners (e.g., navigation list)
        spawn_events.write(EntitySpawned {
            id: entity_id.clone(),
            entity_type: "sun".to_string(),
            world_entity_id: entity_id.clone(),
            entity: sun_entity,
        });

        // Add collision shape with scaling using shared function
        let scaled_collision_shape = scale_collision_shape(&collision_shape_data, scale_factor);

        // Debug output to understand collision shape scaling
        tracing::debug!(
            "Sun {entity_id} collision shape: template_radius={:.6}, scale_factor={:.6}, scaled_radius={:.6}, offset={:?}",
            match collision_shape_data.shape_type {
                delta_v_types::CollisionShapeType::Sphere { radius } => radius,
                _ => 0.0,
            },
            scale_factor,
            match scaled_collision_shape.shape_type {
                delta_v_types::CollisionShapeType::Sphere { radius } => radius,
                _ => 0.0,
            },
            scaled_collision_shape.offset
        );

        // A sun is static: an impulse must never move it. `StaticBody` is what
        // the collision response reads to zero the inverse mass.
        commands.entity(sun_entity).insert((
            CollisionShape(scaled_collision_shape),
            CollisionLayersComponent::new(delta_v_types::collision::layers::CELESTIAL),
            StaticBody,
        ));

        // Spawn a child entity with PointLight
        // The light follows the sun's transform automatically via ChildOf
        // The light entity carries no mesh of its own, so NotShadowCaster is
        // defensive: it just keeps the entity out of the shadow-casting pass.
        // It has no effect on how the light illuminates its surroundings.
        commands.spawn((
            Name::new(format!("Sun Light: {entity_id}")),
            PointLight {
                color: Color::srgb(
                    sun_template.light_color.r,
                    sun_template.light_color.g,
                    sun_template.light_color.b,
                ),
                intensity: sun_template.light_intensity,
                range: sun_template.light_range,
                ..default()
            },
            NotShadowCaster,
            RenderLayer::Gameplay.render_layers(),
            ChildOf(sun_entity),
        ));

        tracing::info!(
            "spawned sun: {entity_id} (mass={mass:.3e} kg, light={} lux, range={:.3e} m)",
            sun_template.light_intensity,
            sun_template.light_range
        );
    }
}

/// Spawns a planet entity from a `SpawnEntity` event.
///
/// Per ADR-0017, this system runs in `FixedUpdate` at 60 Hz.
///
/// # Panics
///
/// Panics if the template is missing required fields. This is intentional per
/// ADR-0013 (no silent fallbacks).
#[allow(
    clippy::needless_pass_by_value,
    clippy::cast_possible_truncation,
    clippy::expect_used,
    clippy::too_many_lines
)]
pub fn spawn_planet(
    mut events: MessageReader<'_, '_, SpawnEntity>,
    mut commands: Commands<'_, '_>,
    mut spawn_events: MessageWriter<'_, EntitySpawned>,
    _asset_server: Res<'_, AssetServer>,
) {
    for spawn in events.read() {
        // Use the template from the event (already loaded by WorldPlugin)
        let delta_v_types::EntityTemplate::Planet(planet_template) = &spawn.template.template
        else {
            continue;
        };

        // ADR-0058: mass belongs to the world entity. A body with no declared
        // mass is a world authoring error and a hard failure, never a default.
        // Mass is NOT scaled - it is used as-is or overridden.
        let mass = require_mass(&spawn.id, spawn.mass);

        // Extract collision shape data
        let collision_shape_data = planet_template.collision_shape;

        // Extract bounding box for debug axes computation
        let bbox = &planet_template.bounding_box;
        // Use the maximum scale component for uniform scaling
        let scale_factor = spawn.scale.x.max(spawn.scale.y).max(spawn.scale.z);
        // Scale the bounding box for debug axis computation
        let scaled_bbox = scale_bounding_box(bbox, scale_factor);
        let axis_length = compute_debug_axis_length(&scaled_bbox);

        let entity_id = spawn.id.clone();

        // We need to resolve the orbital_parent_id to an Entity.
        // This is done in a second pass after all entities are spawned.
        // For now, we store the parent ID as a placeholder.
        // Read orbital parameters from world definition (spawn.orbital_parameters)
        let (
            orbital_parent_id,
            orbital_distance,
            orbital_period,
            orbital_eccentricity,
            orbital_inclination,
            initial_orbital_angle,
            rotation_period,
            axial_tilt,
        ) = spawn.orbital_parameters.as_ref().map_or_else(
            || (String::new(), 0.0, 0.0, 0.0, 0.0, 0.0, None, 0.0),
            |op| {
                (
                    op.orbital_parent.clone(),
                    op.orbital_distance,
                    op.orbital_period,
                    op.orbital_eccentricity,
                    op.orbital_inclination,
                    op.initial_orbital_angle,
                    op.rotation_period,
                    op.axial_tilt,
                )
            },
        );

        let mut entity_commands = commands.spawn((
            Name::new(format!("Planet: {entity_id}")),
            Transform::from_translation(spawn.position.as_vec3())
                .with_rotation(spawn.rotation)
                .with_scale(spawn.scale),
            RigidBody::new(mass, 1.0),
            MassSource,
            Planet {
                rotation_period,
                axial_tilt,
                animations_enabled: planet_template.animations_enabled,
            },
            OrbitalParentId(orbital_parent_id.clone()),
            Navigable,
            Targetable,
            EntityType("planet".to_string()),
            WorldEntityId(entity_id.clone()),
            LazyLoadMesh {
                min_screen_radius_px: ALWAYS_VISIBLE_SCREEN_RADIUS_PX, // Load planets at large distances
                loaded: false,
                mesh_path: spawn.mesh_path(),
                current_screen_radius_px: 0.0,
                collision_relevance_px: COLLISION_RELEVANCE_PX,
                mesh_child_entities: Vec::new(),
            },
            DebugAxesEligible::new(entity_id.clone(), axis_length),
        ));

        // Add OrbitalBody component if orbital parameters are present
        if !orbital_parent_id.is_empty() {
            entity_commands.insert(OrbitalBody {
                orbital_parent: Entity::PLACEHOLDER,
                orbital_distance,
                orbital_period,
                orbital_eccentricity,
                orbital_inclination,
                initial_orbital_angle,
            });
        }

        // Add collision shape with scaling using shared function
        let scaled_collision_shape = scale_collision_shape(&collision_shape_data, scale_factor);

        // Debug output to understand collision shape scaling
        tracing::debug!(
            "Planet {entity_id} collision shape: template_radius={:.6}, scale_factor={:.6}, scaled_radius={:.6}, offset={:?}",
            match collision_shape_data.shape_type {
                delta_v_types::CollisionShapeType::Sphere { radius } => radius,
                _ => 0.0,
            },
            scale_factor,
            match scaled_collision_shape.shape_type {
                delta_v_types::CollisionShapeType::Sphere { radius } => radius,
                _ => 0.0,
            },
            scaled_collision_shape.offset
        );

        // Planets are static for the same reason suns are: the collision
        // response treats a body without `StaticBody` as dynamic and would
        // apply the full impulse to it.
        entity_commands.insert((
            CollisionShape(scaled_collision_shape),
            CollisionLayersComponent::new(delta_v_types::collision::layers::CELESTIAL),
            StaticBody,
        ));

        // Emit EntitySpawned notification for listeners (e.g., navigation list)
        let planet_entity = entity_commands.id();
        spawn_events.write(EntitySpawned {
            id: entity_id.clone(),
            entity_type: "planet".to_string(),
            world_entity_id: entity_id.clone(),
            entity: planet_entity,
        });

        tracing::info!(
            "spawned planet: {entity_id} (mass={mass:.3e} kg, distance={orbital_distance:.3e} m, period={orbital_period:.3e} s)",
            orbital_distance = orbital_distance,
            orbital_period = orbital_period
        );
    }
}

/// Spawns an asteroid entity from a `SpawnEntity` event.
///
/// Per ADR-0017, this system runs in `FixedUpdate` at 60 Hz.
///
/// # Panics
///
/// Panics if the template is missing required fields. This is intentional per
/// ADR-0013 (no silent fallbacks).
#[allow(
    clippy::needless_pass_by_value,
    clippy::cast_possible_truncation,
    clippy::expect_used
)]
pub fn spawn_asteroid(
    mut events: MessageReader<'_, '_, SpawnEntity>,
    mut commands: Commands<'_, '_>,
    mut spawn_events: MessageWriter<'_, EntitySpawned>,
    _asset_server: Res<'_, AssetServer>,
) {
    for spawn in events.read() {
        // Use the template from the event (already loaded by WorldPlugin)
        let delta_v_types::EntityTemplate::Asteroid(asteroid_template) = &spawn.template.template
        else {
            continue;
        };

        // ADR-0058: mass belongs to the world entity. A body with no declared
        // mass is a world authoring error and a hard failure, never a default.
        // Mass is NOT scaled - it is used as-is or overridden.
        let mass = require_mass(&spawn.id, spawn.mass);

        // Extract collision shape data
        let collision_shape_data = asteroid_template.collision_shape;

        // Extract bounding box for debug axes computation
        let bbox = &asteroid_template.bounding_box;
        // Use the maximum scale component for uniform scaling
        let scale_factor = spawn.scale.x.max(spawn.scale.y).max(spawn.scale.z);
        // Scale the bounding box for debug axis computation
        let scaled_bbox = scale_bounding_box(bbox, scale_factor);
        let axis_length = compute_debug_axis_length(&scaled_bbox);

        let entity_id = spawn.id.clone();

        // Scale collision shape
        let scaled_collision_shape = scale_collision_shape(&collision_shape_data, scale_factor);

        // Read orbital parameters from world definition (spawn.orbital_parameters)
        // Per ADR-0055: asteroids follow Keplerian orbits when idle; switch to rigid body
        // impulse physics on collision/impact. No mutual gravitational attraction.
        let (
            orbital_parent_id,
            orbital_distance,
            orbital_period,
            orbital_eccentricity,
            orbital_inclination,
            initial_orbital_angle,
        ) = spawn.orbital_parameters.as_ref().map_or_else(
            || (String::new(), 0.0, 0.0, 0.0, 0.0, 0.0),
            |op| {
                (
                    op.orbital_parent.clone(),
                    op.orbital_distance,
                    op.orbital_period,
                    op.orbital_eccentricity,
                    op.orbital_inclination,
                    op.initial_orbital_angle,
                )
            },
        );

        let mut entity_commands = commands.spawn((
            Name::new(format!("Asteroid: {entity_id}")),
            Transform::from_translation(spawn.position.as_vec3())
                .with_rotation(spawn.rotation)
                .with_scale(spawn.scale),
            RigidBody::new(mass, 1.0), // inertia_scale = 1.0 for sphere
            CollisionShape(scaled_collision_shape),
            CollisionLayersComponent::new(delta_v_types::collision::layers::ASTEROID),
            Navigable,
            Targetable,
            EntityType("asteroid".to_string()),
            WorldEntityId(entity_id.clone()),
            LazyLoadMesh {
                min_screen_radius_px: ALWAYS_VISIBLE_SCREEN_RADIUS_PX, // Load asteroids when visible (≥1px)
                loaded: false,
                mesh_path: spawn.mesh_path(),
                current_screen_radius_px: 0.0,
                collision_relevance_px: COLLISION_RELEVANCE_PX,
                mesh_child_entities: Vec::new(),
            },
            DebugAxesEligible::new(entity_id.clone(), axis_length),
        ));

        // Add OrbitalBody component if orbital parameters are present
        // This makes the asteroid follow a Keplerian orbit when idle
        if !orbital_parent_id.is_empty() {
            entity_commands.insert(OrbitalBody {
                orbital_parent: Entity::PLACEHOLDER,
                orbital_distance,
                orbital_period,
                orbital_eccentricity,
                orbital_inclination,
                initial_orbital_angle,
            });
            entity_commands.insert(OrbitalParentId(orbital_parent_id.clone()));
        }

        // Debug output to understand collision shape scaling
        tracing::debug!(
            "Asteroid {entity_id} collision shape: template_radius={:.6}, scale_factor={:.6}, scaled_radius={:.6}, offset={:?}",
            match collision_shape_data.shape_type {
                delta_v_types::CollisionShapeType::Sphere { radius } => radius,
                _ => 0.0,
            },
            scale_factor,
            match scaled_collision_shape.shape_type {
                delta_v_types::CollisionShapeType::Sphere { radius } => radius,
                _ => 0.0,
            },
            scaled_collision_shape.offset
        );

        // Emit EntitySpawned notification for listeners (e.g., navigation list)
        let asteroid_entity = entity_commands.id();
        spawn_events.write(EntitySpawned {
            id: entity_id.clone(),
            entity_type: "asteroid".to_string(),
            world_entity_id: entity_id.clone(),
            entity: asteroid_entity,
        });

        tracing::info!(
            "spawned asteroid: {entity_id} (mass={mass:.3e} kg, orbital={})",
            if orbital_parent_id.is_empty() {
                "none"
            } else {
                "yes"
            }
        );
    }
}

/// Spawns a moon entity from a `SpawnEntity` event.
///
/// Per ADR-0017, this system runs in `FixedUpdate` at 60 Hz.
///
/// # Panics
///
/// Panics if the template is missing required fields. This is intentional per
/// ADR-0013 (no silent fallbacks).
#[allow(
    clippy::needless_pass_by_value,
    clippy::cast_possible_truncation,
    clippy::too_many_lines
)]
pub fn spawn_moon(
    mut events: MessageReader<'_, '_, SpawnEntity>,
    mut commands: Commands<'_, '_>,
    mut spawn_events: MessageWriter<'_, EntitySpawned>,
    _asset_server: Res<'_, AssetServer>,
) {
    for spawn in events.read() {
        // Use the template from the event (already loaded by WorldPlugin)
        let delta_v_types::EntityTemplate::Moon(moon_template) = &spawn.template.template else {
            continue;
        };

        // ADR-0058: mass belongs to the world entity. A body with no declared
        // mass is a world authoring error and a hard failure, never a default.
        // Mass is NOT scaled - it is used as-is or overridden.
        let mass = require_mass(&spawn.id, spawn.mass);

        // Extract collision shape data
        let collision_shape_data = moon_template.collision_shape;

        // Extract bounding box for debug axes computation
        let bbox = &moon_template.bounding_box;
        // Use the maximum scale component for uniform scaling
        let scale_factor = spawn.scale.x.max(spawn.scale.y).max(spawn.scale.z);
        // Scale the bounding box for debug axis computation
        let scaled_bbox = scale_bounding_box(bbox, scale_factor);
        let axis_length = compute_debug_axis_length(&scaled_bbox);

        let entity_id = spawn.id.clone();

        // We need to resolve the orbital_parent_id to an Entity.
        // This is done in a second pass after all entities are spawned.
        // For now, we store the parent ID as a placeholder.
        // Read orbital parameters from world definition (spawn.orbital_parameters)
        let (
            orbital_parent_id,
            orbital_distance,
            orbital_period,
            orbital_eccentricity,
            orbital_inclination,
            initial_orbital_angle,
            rotation_period,
            axial_tilt,
        ) = spawn.orbital_parameters.as_ref().map_or_else(
            || (String::new(), 0.0, 0.0, 0.0, 0.0, 0.0, None, 0.0),
            |op| {
                (
                    op.orbital_parent.clone(),
                    op.orbital_distance,
                    op.orbital_period,
                    op.orbital_eccentricity,
                    op.orbital_inclination,
                    op.initial_orbital_angle,
                    op.rotation_period,
                    op.axial_tilt,
                )
            },
        );

        let mut entity_commands = commands.spawn((
            Name::new(format!("Moon: {entity_id}")),
            Transform::from_translation(spawn.position.as_vec3())
                .with_rotation(spawn.rotation)
                .with_scale(spawn.scale),
            RigidBody::new(mass, 1.0),
            MassSource,
            Moon {
                rotation_period,
                axial_tilt,
                animations_enabled: moon_template.animations_enabled,
            },
            OrbitalParentId(orbital_parent_id.clone()),
            Navigable,
            Targetable,
            EntityType("moon".to_string()),
            WorldEntityId(entity_id.clone()),
            LazyLoadMesh {
                min_screen_radius_px: ALWAYS_VISIBLE_SCREEN_RADIUS_PX, // Load moons when visible (≥1px)
                loaded: false,
                mesh_path: spawn.mesh_path(),
                current_screen_radius_px: 0.0,
                collision_relevance_px: COLLISION_RELEVANCE_PX,
                mesh_child_entities: Vec::new(),
            },
            DebugAxesEligible::new(entity_id.clone(), axis_length),
        ));

        // Add OrbitalBody component if orbital parameters are present
        if !orbital_parent_id.is_empty() {
            entity_commands.insert(OrbitalBody {
                orbital_parent: Entity::PLACEHOLDER,
                orbital_distance,
                orbital_period,
                orbital_eccentricity,
                orbital_inclination,
                initial_orbital_angle,
            });
        }

        // Add collision shape with scaling using shared function
        let scaled_collision_shape = scale_collision_shape(&collision_shape_data, scale_factor);

        // Debug output to understand collision shape scaling
        tracing::debug!(
            "Moon {entity_id} collision shape: template_radius={:.6}, scale_factor={:.6}, scaled_radius={:.6}, offset={:?}",
            match collision_shape_data.shape_type {
                delta_v_types::CollisionShapeType::Sphere { radius } => radius,
                _ => 0.0,
            },
            scale_factor,
            match scaled_collision_shape.shape_type {
                delta_v_types::CollisionShapeType::Sphere { radius } => radius,
                _ => 0.0,
            },
            scaled_collision_shape.offset
        );

        // Moons are static, and carry the celestial collision layer so a ship
        // cannot fly through them. Without the layer the moon is not in the
        // collision query at all and no test ever compares it to anything.
        entity_commands.insert((
            CollisionShape(scaled_collision_shape),
            CollisionLayersComponent::new(delta_v_types::collision::layers::CELESTIAL),
            StaticBody,
        ));

        // Emit EntitySpawned notification for listeners (e.g., navigation list)
        let moon_entity = entity_commands.id();
        spawn_events.write(EntitySpawned {
            id: entity_id.clone(),
            entity_type: "moon".to_string(),
            world_entity_id: entity_id.clone(),
            entity: moon_entity,
        });

        tracing::info!(
            "spawned moon: {entity_id} (mass={mass:.3e} kg, distance={orbital_distance:.3e} m, period={orbital_period:.3e} s)",
            orbital_distance = orbital_distance,
            orbital_period = orbital_period
        );
    }
}
