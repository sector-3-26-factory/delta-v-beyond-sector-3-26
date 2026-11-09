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

//! Unit tests for `belt_field_streaming` module.
//!
//! These are pure-function tests that do not require a Bevy `App` — they
//! exercise `compute_cell_size` and `cell_index` directly.

use bevy::prelude::*;
use delta_v_types::spatial::DVec3;
use delta_v_types::{AsteroidBeltTemplate, AsteroidFieldTemplate};

use crate::belt_field_streaming::{TARGET_ASTEROIDS_PER_CELL, cell_index, compute_cell_size};

/// Test: cell size is positive for valid inputs.
#[test]
fn test_compute_cell_size_positive() {
    let size = compute_cell_size(23.0, TARGET_ASTEROIDS_PER_CELL);
    assert!(size > 0.0, "cell size must be positive");
}

/// Test: cell size scales with mean spacing.
#[test]
fn test_compute_cell_size_scales_with_spacing() {
    let size_small = compute_cell_size(10.0, TARGET_ASTEROIDS_PER_CELL);
    let size_large = compute_cell_size(100.0, TARGET_ASTEROIDS_PER_CELL);
    assert!(
        size_large > size_small,
        "larger spacing should produce larger cell size"
    );
}

/// Test: cell index at origin is (0, 0, 0).
#[test]
fn test_cell_index_at_origin() {
    let origin = DVec3::ZERO;
    let cell_size = 1000.0;
    let idx = cell_index(DVec3::ZERO, origin, cell_size);
    assert_eq!(idx, (0, 0, 0), "position at origin maps to cell (0,0,0)");
}

/// Test: cell index for positive offset.
#[test]
fn test_cell_index_positive_offset() {
    let origin = DVec3::ZERO;
    let cell_size = 1000.0;
    let idx = cell_index(DVec3::new(1500.0, 0.0, 0.0), origin, cell_size);
    assert_eq!(idx, (1, 0, 0), "position at 1500m maps to cell (1,0,0)");
}

/// Test: cell index for negative offset.
#[test]
fn test_cell_index_negative_offset() {
    let origin = DVec3::ZERO;
    let cell_size = 1000.0;
    let idx = cell_index(DVec3::new(-1500.0, 0.0, 0.0), origin, cell_size);
    assert_eq!(idx, (-2, 0, 0), "position at -1500m maps to cell (-2,0,0)");
}

/// Test: cell index is deterministic.
#[test]
fn test_cell_index_deterministic() {
    let origin = DVec3::new(100.0, 200.0, 300.0);
    let cell_size = 500.0;
    let pos = DVec3::new(1200.0, -800.0, 2500.0);
    let idx1 = cell_index(pos, origin, cell_size);
    let idx2 = cell_index(pos, origin, cell_size);
    assert_eq!(idx1, idx2, "cell_index must be deterministic");
}

/// Test: `TARGET_ASTEROIDS_PER_CELL` is 10.
#[test]
fn test_target_asteroids_per_cell() {
    assert_eq!(TARGET_ASTEROIDS_PER_CELL, 10);
}

/// Test: deterministic cell generation — same params produce same asteroids.
#[test]
fn test_generate_cell_deterministic() {
    use crate::belt_field_generation::{CellParams, CellType, SizeDistributionEntry};

    let params = CellParams {
        parent_id: "test_belt".to_string(),
        cell_type: CellType::Belt,
        cell_index: (0, 0, 0),
        cell_size: 1000.0,
        cell_center: DVec3::ZERO,
        belt_template: Some(AsteroidBeltTemplate {
            entity_type: "asteroid_belt".to_string(),
            meshes: vec!["mesh_1".to_string()],
            density: 3000.0,
        }),
        field_template: None,
        orbital_parent: Some("sun".to_string()),
        orbital_distance: Some(4.04e11),
        orbital_period: Some(1.4e8),
        orbital_eccentricity: 0.12,
        orbital_inclination: 0.1745,
        extent: 1.0e8,
        mean_spacing: 1000.0,
        excluded_radii: vec![],
        size_distribution: vec![SizeDistributionEntry {
            radius: 1000.0,
            weight: 1.0,
        }],
        density: 3000.0,
        seed: 20_260_930,
        simulation_time: 0.0,
        detail_level: 1.0,
    };

    let asteroids1 = crate::belt_field_generation::generate_cell(&params);
    let asteroids2 = crate::belt_field_generation::generate_cell(&params);

    assert_eq!(asteroids1.len(), asteroids2.len());
    for (a1, a2) in asteroids1.iter().zip(asteroids2.iter()) {
        assert_eq!(a1.stable_id, a2.stable_id);
        assert!((a1.position - a2.position).length() < 1e-6);
        assert!((a1.radius - a2.radius).abs() < 1e-6);
        assert_eq!(a1.mesh_name, a2.mesh_name);
    }
}

/// Test: cell asteroids are within the cell volume.
#[test]
fn test_generate_cell_asteroids_within_cell() {
    use crate::belt_field_generation::{CellParams, CellType, SizeDistributionEntry};

    let cell_size = 1000.0;
    let params = CellParams {
        parent_id: "test_belt".to_string(),
        cell_type: CellType::Belt,
        cell_index: (0, 0, 0),
        cell_size,
        cell_center: DVec3::ZERO,
        belt_template: Some(AsteroidBeltTemplate {
            entity_type: "asteroid_belt".to_string(),
            meshes: vec!["mesh_1".to_string()],
            density: 3000.0,
        }),
        field_template: None,
        orbital_parent: Some("sun".to_string()),
        orbital_distance: Some(4.04e11),
        orbital_period: Some(1.4e8),
        orbital_eccentricity: 0.12,
        orbital_inclination: 0.1745,
        extent: 1.0e8,
        mean_spacing: 1000.0,
        excluded_radii: vec![],
        size_distribution: vec![SizeDistributionEntry {
            radius: 1000.0,
            weight: 1.0,
        }],
        density: 3000.0,
        seed: 20_260_930,
        simulation_time: 0.0,
        detail_level: 1.0,
    };

    let asteroids = crate::belt_field_generation::generate_cell(&params);
    let half = cell_size / 2.0;

    for asteroid in &asteroids {
        let rel = asteroid.position - params.cell_center;
        assert!(
            rel.x.abs() <= f64::from(half + 1.0),
            "asteroid x={} outside cell bounds",
            rel.x
        );
        assert!(
            rel.y.abs() <= f64::from(half + 1.0),
            "asteroid y={} outside cell bounds",
            rel.y
        );
        assert!(
            rel.z.abs() <= f64::from(half + 1.0),
            "asteroid z={} outside cell bounds",
            rel.z
        );
    }
}

/// Test: different cells produce different asteroids.
#[test]
fn test_different_cells_different_asteroids() {
    use crate::belt_field_generation::{CellParams, CellType, SizeDistributionEntry};

    let base = CellParams {
        parent_id: "test_belt".to_string(),
        cell_type: CellType::Belt,
        cell_index: (0, 0, 0),
        cell_size: 1000.0,
        cell_center: DVec3::ZERO,
        belt_template: Some(AsteroidBeltTemplate {
            entity_type: "asteroid_belt".to_string(),
            meshes: vec!["mesh_1".to_string()],
            density: 3000.0,
        }),
        field_template: None,
        orbital_parent: Some("sun".to_string()),
        orbital_distance: Some(4.04e11),
        orbital_period: Some(1.4e8),
        orbital_eccentricity: 0.12,
        orbital_inclination: 0.1745,
        extent: 1.0e8,
        mean_spacing: 1000.0,
        excluded_radii: vec![],
        size_distribution: vec![SizeDistributionEntry {
            radius: 1000.0,
            weight: 1.0,
        }],
        density: 3000.0,
        seed: 20_260_930,
        simulation_time: 0.0,
        detail_level: 1.0,
    };

    let mut params_neighbor = base.clone();
    params_neighbor.cell_index = (1, 0, 0);
    params_neighbor.cell_center = DVec3::new(1000.0, 0.0, 0.0);

    let asteroids_0 = crate::belt_field_generation::generate_cell(&base);
    let asteroids_1 = crate::belt_field_generation::generate_cell(&params_neighbor);

    // Different cells should have different stable IDs
    let ids_0: std::collections::HashSet<u64> = asteroids_0.iter().map(|a| a.stable_id).collect();
    let ids_1: std::collections::HashSet<u64> = asteroids_1.iter().map(|a| a.stable_id).collect();

    assert!(
        ids_0.is_disjoint(&ids_1),
        "different cells should produce completely different asteroid sets"
    );
}

/// Test: field cell generation produces asteroids within cell bounds.
#[test]
fn test_generate_field_cell_asteroids_within_cell() {
    use crate::belt_field_generation::{CellParams, CellType, SizeDistributionEntry};

    let cell_size = 1000.0;
    let params = CellParams {
        parent_id: "test_field".to_string(),
        cell_type: CellType::Field,
        cell_index: (0, 0, 0),
        cell_size,
        cell_center: DVec3::ZERO,
        belt_template: None,
        field_template: Some(AsteroidFieldTemplate {
            entity_type: "asteroid_field".to_string(),
            meshes: vec!["mesh_1".to_string()],
            density: 3000.0,
        }),
        orbital_parent: None,
        orbital_distance: None,
        orbital_period: None,
        orbital_eccentricity: 0.0,
        orbital_inclination: 0.0,
        extent: 1.0e8,
        mean_spacing: 1000.0,
        excluded_radii: vec![],
        size_distribution: vec![SizeDistributionEntry {
            radius: 1000.0,
            weight: 1.0,
        }],
        density: 3000.0,
        seed: 20_260_930,
        simulation_time: 0.0,
        detail_level: 1.0,
    };

    let asteroids = crate::belt_field_generation::generate_cell(&params);
    let half = cell_size / 2.0;

    for asteroid in &asteroids {
        let rel = asteroid.position - params.cell_center;
        assert!(
            rel.x.abs() <= f64::from(half + 1.0),
            "asteroid x={} outside cell bounds",
            rel.x
        );
        assert!(
            rel.y.abs() <= f64::from(half + 1.0),
            "asteroid y={} outside cell bounds",
            rel.y
        );
        assert!(
            rel.z.abs() <= f64::from(half + 1.0),
            "asteroid z={} outside cell bounds",
            rel.z
        );
    }
}

/// Test: cell load/unload behavior — cells at different indices are distinct.
#[test]
fn test_cell_load_unload_distinct_cells() {
    use crate::belt_field_generation::{CellParams, CellType, SizeDistributionEntry};

    let cell_size = 1000.0;
    let base_params = CellParams {
        parent_id: "test_belt".to_string(),
        cell_type: CellType::Belt,
        cell_index: (0, 0, 0),
        cell_size,
        cell_center: DVec3::ZERO,
        belt_template: Some(AsteroidBeltTemplate {
            entity_type: "asteroid_belt".to_string(),
            meshes: vec!["mesh_1".to_string()],
            density: 3000.0,
        }),
        field_template: None,
        orbital_parent: Some("sun".to_string()),
        orbital_distance: Some(4.04e11),
        orbital_period: Some(1.4e8),
        orbital_eccentricity: 0.12,
        orbital_inclination: 0.1745,
        extent: 1.0e8,
        mean_spacing: 1000.0,
        excluded_radii: vec![],
        size_distribution: vec![SizeDistributionEntry {
            radius: 1000.0,
            weight: 1.0,
        }],
        density: 3000.0,
        seed: 20_260_930,
        simulation_time: 0.0,
        detail_level: 1.0,
    };

    // Generate cells at different indices
    let mut params_0 = base_params.clone();
    params_0.cell_index = (0, 0, 0);
    params_0.cell_center = DVec3::ZERO;

    let mut params_1 = base_params.clone();
    params_1.cell_index = (1, 0, 0);
    params_1.cell_center = DVec3::new(f64::from(cell_size), 0.0, 0.0);

    let mut params_2 = base_params;
    params_2.cell_index = (0, 1, 0);
    params_2.cell_center = DVec3::new(0.0, f64::from(cell_size), 0.0);

    let asteroids_0 = crate::belt_field_generation::generate_cell(&params_0);
    let asteroids_1 = crate::belt_field_generation::generate_cell(&params_1);
    let asteroids_2 = crate::belt_field_generation::generate_cell(&params_2);

    // Each cell should have its own set of asteroids at different positions
    assert!(
        !asteroids_0.is_empty(),
        "cell (0,0,0) should have asteroids"
    );
    assert!(
        !asteroids_1.is_empty(),
        "cell (1,0,0) should have asteroids"
    );
    assert!(
        !asteroids_2.is_empty(),
        "cell (0,1,0) should have asteroids"
    );

    // Asteroids in different cells should be at different positions
    let center_0 = params_0.cell_center;
    let center_1 = params_1.cell_center;
    let center_2 = params_2.cell_center;

    for a in &asteroids_0 {
        assert!(
            (a.position - center_0).length() < f64::from(cell_size),
            "asteroid in cell (0,0,0) should be near its center"
        );
    }
    for a in &asteroids_1 {
        assert!(
            (a.position - center_1).length() < f64::from(cell_size),
            "asteroid in cell (1,0,0) should be near its center"
        );
    }
    for a in &asteroids_2 {
        assert!(
            (a.position - center_2).length() < f64::from(cell_size),
            "asteroid in cell (0,1,0) should be near its center"
        );
    }
}

/// Test: large field (Jupiter Trojans simulation) — many asteroids but
/// cell-based generation should not produce unreasonable counts per cell.
#[test]
fn test_large_field_cell_count_reasonable() {
    use crate::belt_field_generation::{CellParams, CellType, SizeDistributionEntry};

    // Jupiter Trojans: ~1 million asteroids over a huge volume
    // With mean_spacing = 1000 km and cell targeting 50 asteroids,
    // each cell should contain roughly 50 asteroids
    let mean_spacing = 1_000_000.0; // 1000 km
    let cell_size = compute_cell_size(mean_spacing, TARGET_ASTEROIDS_PER_CELL);

    let params = CellParams {
        parent_id: "jupiter_trojans".to_string(),
        cell_type: CellType::Field,
        cell_index: (0, 0, 0),
        cell_size,
        cell_center: DVec3::ZERO,
        belt_template: None,
        field_template: Some(AsteroidFieldTemplate {
            entity_type: "asteroid_field".to_string(),
            meshes: vec!["mesh_1".to_string()],
            density: 3000.0,
        }),
        orbital_parent: Some("jupiter".to_string()),
        orbital_distance: Some(7.8e11),
        orbital_period: Some(3.7e9),
        orbital_eccentricity: 0.0,
        orbital_inclination: 0.0,
        extent: 1.0e12, // huge field
        mean_spacing,
        excluded_radii: vec![],
        size_distribution: vec![SizeDistributionEntry {
            radius: 1000.0,
            weight: 1.0,
        }],
        density: 3000.0,
        seed: 20_260_930,
        simulation_time: 0.0,
        detail_level: 1.0,
    };

    let asteroids = crate::belt_field_generation::generate_cell(&params);

    // Each cell should contain approximately TARGET_ASTEROIDS_PER_CELL asteroids
    // (within a reasonable range due to random distribution)
    assert!(
        asteroids.len() >= 10 && asteroids.len() <= 200,
        "cell should contain roughly {} asteroids, got {}",
        TARGET_ASTEROIDS_PER_CELL,
        asteroids.len()
    );
}
