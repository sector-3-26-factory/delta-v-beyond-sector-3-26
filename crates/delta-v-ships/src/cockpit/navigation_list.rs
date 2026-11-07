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

//! Navigation list data and systems.
//!
//! Provides the player-controlled targeting & navigation list functionality.

use bevy::prelude::*;
use tracing::info_span;

use super::components::SelectedNavObject;
use super::components::SelectedTarget;
use delta_v_core::Targetable;
use delta_v_core::events::{NavigationListChanged, TargetSelected};
use delta_v_core::navigation::{
    EntityType, NavigationListData, TargetingMode, TargetingModeType, WorldEntityId,
};
use delta_v_physics::{CollisionShape, ParentEntityId, ParentEntityType, distance_to_surface};

/// Internal function to rebuild the navigation list entries.
///
/// Shared by `init_navigation_list_system`, `update_navigation_list_system`,
/// and `rebuild_on_spawn_despawn_system`.
#[allow(
    clippy::too_many_arguments,
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    clippy::too_many_lines
)]
fn rebuild_navigation_list(
    player_ship: Res<'_, delta_v_core::PlayerShipEntity>,
    targeting_mode: Res<'_, TargetingMode>,
    mut list_data: ResMut<'_, NavigationListData>,
    targetable_query: Query<
        '_,
        '_,
        (
            Entity,
            &Transform,
            Option<&Name>,
            &EntityType,
            &WorldEntityId,
            &CollisionShape,
            Option<&ParentEntityId>,
            Option<&ParentEntityType>,
        ),
        With<Targetable>,
    >,
    navigable_query: Query<
        '_,
        '_,
        (
            Entity,
            &Transform,
            Option<&Name>,
            &EntityType,
            &WorldEntityId,
            &CollisionShape,
            Option<&ParentEntityId>,
            Option<&ParentEntityType>,
        ),
        With<delta_v_physics::Navigable>,
    >,
) {
    // Get player position - find the player ship by checking all entities with Transform
    // We use the player_ship resource to identify which entity is the player
    // INVARIANT: PlayerShipEntity always references a valid entity with Targetable component
    // because the player ship is spawned with Targetable and the resource is updated atomically.
    #[allow(clippy::expect_used)] // Player ship must exist in targetable_query by invariant above
    let player_pos = targetable_query
        .iter()
        .find_map(|(entity, transform, _, _, _, _, _, _)| {
            if entity == player_ship.0 {
                Some(transform.translation)
            } else {
                None
            }
        })
        .expect("PlayerShipEntity resource references an entity not found in targetable_query. This indicates the player ship is missing the Targetable component or the entity was despawned.");

    // Collect entries based on mode, applying the distance and class filter from 4.1
    let mut entries: Vec<delta_v_core::NavEntry> = match targeting_mode.mode {
        TargetingModeType::Combat => targetable_query
            .iter()
            .filter_map(
                |(
                    entity,
                    transform,
                    _name,
                    entity_type,
                    entity_id,
                    shape,
                    parent_id,
                    parent_type,
                )| {
                    if entity == player_ship.0 {
                        return None;
                    }
                    // Combat mode: only Targetable entities (ships, stations, projectiles)
                    tracing::debug!(
                        "[nav_list] distance calc combat: player_pos={:?} entity={:?} entity_type={} entity_id={} entity_pos={:?}",
                        player_pos,
                        entity,
                        entity_type.0,
                        entity_id.0,
                        transform.translation
                    );
                    let distance = distance_to_surface(player_pos, transform.translation, shape);
                    let display_name = if entity_type.0 == "asteroid" {
                        if let (Some(parent_id), Some(parent_type)) = (parent_id, parent_type) {
                            if parent_type.0 == "asteroid_belt" || parent_type.0 == "asteroid_field"
                            {
                                let name = parent_id.0.clone();
                                if name.len() > 15 {
                                    format!("{}...", &name[..12])
                                } else {
                                    name
                                }
                            } else {
                                entity_id.0.clone()
                            }
                        } else {
                            entity_id.0.clone()
                        }
                    } else {
                        entity_id.0.clone()
                    };
                    Some(delta_v_core::NavEntry {
                        entity,
                        entity_type: entity_type.0.clone(),
                        entity_id: entity_id.0.clone(),
                        distance,
                        display_name,
                    })
                },
            )
            .collect(),
        TargetingModeType::Nav => navigable_query
            .iter()
            .filter_map(
                |(
                    entity,
                    transform,
                    _name,
                    entity_type,
                    entity_id,
                    shape,
                    parent_id,
                    parent_type,
                )| {
                    if entity == player_ship.0 {
                        return None;
                    }
                    // Nav mode: apply distance and class filter (4.1)
                    // - Sun, planets: always
                    // - Named asteroids over 100 km: always
                    // - Stations, mining platforms, other ships, fleets: always
                    // - Moons: only while player is inside parent's SOI
                    // - Belt and field asteroids: only while their sector/field is loaded
                    // For now, all Navigable entities are included; SOI check for moons
                    // and sector loading for belt asteroids will be added when those systems exist.
                    tracing::debug!(
                        "[nav_list] distance calc nav: player_pos={:?} entity={:?} entity_type={} entity_id={} entity_pos={:?}",
                        player_pos,
                        entity,
                        entity_type.0,
                        entity_id.0,
                        transform.translation
                    );
                    let distance = distance_to_surface(player_pos, transform.translation, shape);
                    let display_name = if entity_type.0 == "asteroid" {
                        if let (Some(parent_id), Some(parent_type)) = (parent_id, parent_type) {
                            if parent_type.0 == "asteroid_belt" || parent_type.0 == "asteroid_field"
                            {
                                let name = parent_id.0.clone();
                                if name.len() > 15 {
                                    format!("{}...", &name[..12])
                                } else {
                                    name
                                }
                            } else {
                                entity_id.0.clone()
                            }
                        } else {
                            entity_id.0.clone()
                        }
                    } else {
                        entity_id.0.clone()
                    };
                    Some(delta_v_core::NavEntry {
                        entity,
                        entity_type: entity_type.0.clone(),
                        entity_id: entity_id.0.clone(),
                        distance,
                        display_name,
                    })
                },
            )
            .collect(),
    };

    // Sort by distance
    entries.sort_by(|a, b| {
        a.distance
            .partial_cmp(&b.distance)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    list_data.entries = entries;
}

/// Updates the navigation list based on the current targeting mode.
///
/// Runs in `Update` during `AppState::InGame`.
/// - Combat mode: queries entities with `Targetable` + `Transform` (ships, stations)
/// - Nav mode: queries ALL entities with `EntityType` + `EntityId` + `Transform` (all entities are navigatable)
///
/// Triggered by `TargetingModeChanged` events. Emits `NavigationListChanged` after updating.
#[allow(
    clippy::too_many_arguments,
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn update_navigation_list_system(
    player_ship: Res<'_, delta_v_core::PlayerShipEntity>,
    targeting_mode: Res<'_, TargetingMode>,
    list_data: ResMut<'_, NavigationListData>,
    targetable_query: Query<
        '_,
        '_,
        (
            Entity,
            &Transform,
            Option<&Name>,
            &EntityType,
            &WorldEntityId,
            &CollisionShape,
            Option<&ParentEntityId>,
            Option<&ParentEntityType>,
        ),
        With<Targetable>,
    >,
    // Nav mode: all entities with EntityType + WorldEntityId + Navigable are navigatable
    navigable_query: Query<
        '_,
        '_,
        (
            Entity,
            &Transform,
            Option<&Name>,
            &EntityType,
            &WorldEntityId,
            &CollisionShape,
            Option<&ParentEntityId>,
            Option<&ParentEntityType>,
        ),
        With<delta_v_physics::Navigable>,
    >,
    mut events: MessageReader<'_, '_, delta_v_core::TargetingModeChanged>,
    mut nav_list_events: MessageWriter<'_, NavigationListChanged>,
) {
    // Only run when targeting mode changes
    if events.read().next().is_none() {
        return;
    }
    let _span = tracing::info_span!("delta_v_ships::update_navigation_list_system").entered();

    // Debug: log all entities found by each query
    tracing::debug!(
        "[nav_list] Combat query found {} entities",
        targetable_query.iter().count()
    );
    for (entity, _, _name, entity_type, entity_id, _, _, _) in targetable_query.iter() {
        tracing::debug!(
            "[nav_list] Combat entity: {:?} type={} id={}",
            entity,
            entity_type.0,
            entity_id.0
        );
    }

    tracing::debug!(
        "[nav_list] Nav query found {} entities",
        navigable_query.iter().count()
    );
    for (entity, _, _name, entity_type, entity_id, _, _, _) in navigable_query.iter() {
        tracing::debug!(
            "[nav_list] Nav entity: {:?} type={} id={}",
            entity,
            entity_type.0,
            entity_id.0
        );
    }

    // Store the mode before moving targeting_mode into rebuild_navigation_list
    let current_mode = targeting_mode.mode;

    // Rebuild the navigation list using shared function
    rebuild_navigation_list(
        player_ship,
        targeting_mode,
        list_data,
        targetable_query,
        navigable_query,
    );

    // Debug: log all entities found by the navigable query
    if current_mode == TargetingModeType::Nav {
        tracing::debug!("[nav_list] Nav mode - all entities with EntityType+EntityId:");
        for (entity, _, _name, entity_type, entity_id, _, _, _) in navigable_query.iter() {
            tracing::debug!(
                "[nav_list]   entity={:?} type={} id={}",
                entity,
                entity_type.0,
                entity_id.0
            );
        }
    }

    // Emit event to notify UI that the navigation list has changed
    nav_list_events.write(NavigationListChanged);
    tracing::debug!("[nav_list] emitted NavigationListChanged event");
}

/// Rebuilds the navigation list when entities are spawned or despawned.
///
/// Runs in `Update` during `AppState::InGame`.
/// Listens for `SpawnEntity` events and rebuilds the list when a new entity
/// appears or when an entity is despawned (detected by checking if an entity
/// in the list no longer exists in the query).
#[allow(
    clippy::too_many_arguments,
    clippy::needless_pass_by_value,
    clippy::type_complexity
)]
pub fn rebuild_on_spawn_despawn_system(
    player_ship: Res<'_, delta_v_core::PlayerShipEntity>,
    targeting_mode: Res<'_, TargetingMode>,
    list_data: ResMut<'_, NavigationListData>,
    targetable_query: Query<
        '_,
        '_,
        (
            Entity,
            &Transform,
            Option<&Name>,
            &EntityType,
            &WorldEntityId,
            &CollisionShape,
            Option<&ParentEntityId>,
            Option<&ParentEntityType>,
        ),
        With<Targetable>,
    >,
    navigable_query: Query<
        '_,
        '_,
        (
            Entity,
            &Transform,
            Option<&Name>,
            &EntityType,
            &WorldEntityId,
            &CollisionShape,
            Option<&ParentEntityId>,
            Option<&ParentEntityType>,
        ),
        With<delta_v_physics::Navigable>,
    >,
    mut spawn_events: MessageReader<'_, '_, delta_v_core::EntitySpawned>,
    mut nav_list_events: MessageWriter<'_, NavigationListChanged>,
) {
    let _span = tracing::info_span!("delta_v_ships::rebuild_on_spawn_despawn_system").entered();

    // Check for new spawns
    let mut should_rebuild = false;
    for _event in spawn_events.read() {
        should_rebuild = true;
        tracing::debug!("[nav_list] entity spawned event received, will rebuild");
    }

    // Check for despawns: any entity in the list that no longer exists in the queries
    if !should_rebuild {
        let current_entities: std::collections::HashSet<Entity> = match targeting_mode.mode {
            TargetingModeType::Combat => targetable_query
                .iter()
                .map(|(e, _, _, _, _, _, _, _)| e)
                .collect(),
            TargetingModeType::Nav => navigable_query
                .iter()
                .map(|(e, _, _, _, _, _, _, _)| e)
                .collect(),
        };
        for entry in &list_data.entries {
            if !current_entities.contains(&entry.entity) {
                should_rebuild = true;
                tracing::debug!(
                    "[nav_list] entity {:?} no longer exists, will rebuild",
                    entry.entity
                );
                break;
            }
        }
    }

    if should_rebuild {
        rebuild_navigation_list(
            player_ship,
            targeting_mode,
            list_data,
            targetable_query,
            navigable_query,
        );
        nav_list_events.write(NavigationListChanged);
        tracing::debug!("[nav_list] rebuilt due to spawn/despawn");
    }
}

/// Updates the selected target/nav object based on the current selection.
///
/// This system is called after the navigation menu is opened to ensure
/// the selection is valid.
#[allow(clippy::needless_pass_by_value)]
pub fn update_selection_system(
    mut selected_target: ResMut<'_, SelectedTarget>,
    mut selected_nav_object: ResMut<'_, SelectedNavObject>,
    targeting_mode: Res<'_, TargetingMode>,
    list_data: Res<'_, NavigationListData>,
) {
    let _span = info_span!("delta_v_ships::update_selection_system").entered();
    // If no selection exists and list has entries, select the first one
    match targeting_mode.mode {
        TargetingModeType::Combat => {
            if selected_target.0.is_none()
                && let Some(first) = list_data.entries.first()
            {
                selected_target.0 = Some(first.entity);
            }
        }
        TargetingModeType::Nav => {
            if selected_nav_object.0.is_none()
                && let Some(first) = list_data.entries.first()
            {
                selected_nav_object.0 = Some(first.entity);
            }
        }
    }
}

/// Updates navigation list distances at fixed timestep while the menu is open.
///
/// Runs in `FixedUpdate` during `AppState::InGame` (60 Hz).
/// Recalculates distances from player to all tracked entities and re-sorts
/// the list if any distance changed significantly (>1m per tick).
/// Emits `NavigationListChanged` when the list is re-sorted.
///
/// The 1.0m threshold is evaluated at fixed 60 Hz timestep, making the
/// re-sort behavior deterministic regardless of render frame rate.
///
/// # Panics
/// Panics if `PlayerShipEntity` resource references an entity not found in
/// the `targetable_query` (i.e., player ship missing `Targetable` component
/// or entity was despawned). This indicates a world definition or spawn bug.
#[allow(
    clippy::too_many_arguments,
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    clippy::missing_panics_doc
)]
pub fn update_navigation_list_distances_system(
    player_ship: Res<'_, delta_v_core::PlayerShipEntity>,
    targeting_mode: Res<'_, TargetingMode>,
    mut list_data: ResMut<'_, NavigationListData>,
    targetable_query: Query<
        '_,
        '_,
        (
            Entity,
            &Transform,
            Option<&Name>,
            &EntityType,
            &WorldEntityId,
            &CollisionShape,
            Option<&ParentEntityId>,
            Option<&ParentEntityType>,
        ),
        With<Targetable>,
    >,
    navigable_query: Query<
        '_,
        '_,
        (
            Entity,
            &Transform,
            Option<&Name>,
            &EntityType,
            &WorldEntityId,
            &CollisionShape,
            Option<&ParentEntityId>,
            Option<&ParentEntityType>,
        ),
    >,
    mut nav_list_events: MessageWriter<'_, NavigationListChanged>,
) {
    let _span = info_span!("delta_v_ships::update_navigation_list_distances_system").entered();
    // Get player position
    // INVARIANT: PlayerShipEntity always references a valid entity with Targetable component
    // because the player ship is spawned with Targetable and the resource is updated atomically.
    #[allow(clippy::expect_used)] // Player ship must exist in targetable_query by invariant above
    let player_pos = targetable_query
        .iter()
        .find_map(|(entity, transform, _, _, _, _, _, _)| {
            if entity == player_ship.0 {
                Some(transform.translation)
            } else {
                None
            }
        })
        .expect("PlayerShipEntity resource references an entity not found in targetable_query. This indicates the player ship is missing the Targetable component or the entity was despawned.");

    let mut any_distance_changed = false;

    // Update distances for existing entries
    for entry in &mut list_data.entries {
        // Find the entity in the appropriate query
        let new_distance = match targeting_mode.mode {
            TargetingModeType::Combat => {
                targetable_query
                    .iter()
                    .find_map(|(entity, transform, _, _, _, shape, _, _)| {
                        if entity == entry.entity {
                            Some(distance_to_surface(
                                player_pos,
                                transform.translation,
                                shape,
                            ))
                        } else {
                            None
                        }
                    })
            }
            TargetingModeType::Nav => {
                navigable_query
                    .iter()
                    .find_map(|(entity, transform, _, _, _, shape, _, _)| {
                        if entity == entry.entity {
                            Some(distance_to_surface(
                                player_pos,
                                transform.translation,
                                shape,
                            ))
                        } else {
                            None
                        }
                    })
            }
        };

        if let Some(new_distance) = new_distance {
            // Check if distance changed significantly (more than 1 meter)
            if (entry.distance - new_distance).abs() > 1.0 {
                entry.distance = new_distance;
                any_distance_changed = true;
            }
        }
    }

    // Re-sort by distance if any changed
    if any_distance_changed {
        list_data.entries.sort_by(|a, b| {
            a.distance
                .partial_cmp(&b.distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        nav_list_events.write(NavigationListChanged);
    }
}

/// Initializes the navigation list on game start.
///
/// Runs in `OnEnter(AppState::InGame)` to populate the initial navigation list
/// before any mode changes occur. Emits `NavigationListChanged` after updating.
#[allow(
    clippy::too_many_arguments,
    clippy::needless_pass_by_value,
    clippy::type_complexity,
    clippy::too_many_lines
)]
pub fn init_navigation_list_system(
    player_ship: Res<'_, delta_v_core::PlayerShipEntity>,
    targeting_mode: Res<'_, TargetingMode>,
    list_data: ResMut<'_, NavigationListData>,
    targetable_query: Query<
        '_,
        '_,
        (
            Entity,
            &Transform,
            Option<&Name>,
            &EntityType,
            &WorldEntityId,
            &CollisionShape,
            Option<&ParentEntityId>,
            Option<&ParentEntityType>,
        ),
        With<Targetable>,
    >,
    // Nav mode: all entities with EntityType + WorldEntityId + Navigable are navigatable
    navigable_query: Query<
        '_,
        '_,
        (
            Entity,
            &Transform,
            Option<&Name>,
            &EntityType,
            &WorldEntityId,
            &CollisionShape,
            Option<&ParentEntityId>,
            Option<&ParentEntityType>,
        ),
        With<delta_v_physics::Navigable>,
    >,
    mut nav_list_events: MessageWriter<'_, NavigationListChanged>,
) {
    let _span = tracing::info_span!("delta_v_ships::init_navigation_list_system").entered();

    // Rebuild the navigation list using shared function
    rebuild_navigation_list(
        player_ship,
        targeting_mode,
        list_data,
        targetable_query,
        navigable_query,
    );

    // Emit event to notify UI that the navigation list has changed
    nav_list_events.write(NavigationListChanged);
    tracing::debug!("[nav_list] emitted NavigationListChanged event (init)");
}

/// Handles `TargetSelected` events from the navigation menu click system.
///
/// Runs in `Update` during `AppState::InGame`.
/// When a `TargetSelected` event is received, updates the appropriate
/// `SelectedTarget` or `SelectedNavObject` resource based on the targeting mode.
/// This ensures that clicking a row in the navigation menu actually selects the target.
#[allow(clippy::needless_pass_by_value)]
pub fn handle_target_selected_system(
    mut events: MessageReader<'_, '_, TargetSelected>,
    mut selected_target: ResMut<'_, SelectedTarget>,
    mut selected_nav_object: ResMut<'_, SelectedNavObject>,
) {
    let _span = info_span!("delta_v_ships::handle_target_selected_system").entered();
    for event in events.read() {
        tracing::debug!(
            "[nav_list] received TargetSelected event: target={:?} mode={:?}",
            event.target,
            event.mode
        );

        match event.mode {
            TargetingModeType::Combat => {
                selected_target.0 = Some(event.target);
            }
            TargetingModeType::Nav => {
                selected_nav_object.0 = Some(event.target);
            }
        }
    }
}
