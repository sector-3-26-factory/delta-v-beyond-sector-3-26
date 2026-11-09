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

//! Unit tests for `belt_field_generation` module.

#![allow(clippy::expect_used)]

use crate::belt_field_generation::{
    CellParams, CellType, GeneratedAsteroid, SizeDistributionEntry, separate_overlaps,
};
use bevy::prelude::*;
use delta_v_types::spatial::DVec3;
use delta_v_types::{AsteroidBeltTemplate, CollisionShapeData, CollisionShapeType};

#[test]
fn test_separate_overlaps() {
    let mut asteroids = vec![
        GeneratedAsteroid {
            stable_id: 1,
            position: DVec3::new(0.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            radius: 1000.0,
            mass: 1e10,
            mesh_name: "mesh_1".to_string(),
            collision_shape: CollisionShapeData {
                shape_type: CollisionShapeType::Sphere { radius: 1000.0 },
                offset: Vec3::ZERO,
            },
            bounding_box: delta_v_types::BoundingBox {
                min: Vec3::new(-1000.0, -1000.0, -1000.0),
                max: Vec3::new(1000.0, 1000.0, 1000.0),
            },
            orbital_params: None,
            velocity: Vec3::ZERO,
        },
        GeneratedAsteroid {
            stable_id: 2,
            position: DVec3::new(500.0, 0.0, 0.0), // Overlapping (distance 500 < 2000)
            rotation: Quat::IDENTITY,
            radius: 1000.0,
            mass: 1e10,
            mesh_name: "mesh_1".to_string(),
            collision_shape: CollisionShapeData {
                shape_type: CollisionShapeType::Sphere { radius: 1000.0 },
                offset: Vec3::ZERO,
            },
            bounding_box: delta_v_types::BoundingBox {
                min: Vec3::new(-1000.0, -1000.0, -1000.0),
                max: Vec3::new(1000.0, 1000.0, 1000.0),
            },
            orbital_params: None,
            velocity: Vec3::ZERO,
        },
    ];

    separate_overlaps(&mut asteroids);

    // After separation, distance should be exactly sum of radii
    let distance = asteroids
        .get(1)
        .and_then(|a1| {
            asteroids
                .first()
                .map(|a0| (a1.position - a0.position).length())
        })
        .unwrap_or(0.0);
    assert!((distance - 2000.0).abs() < 1.0);
}

#[test]
fn test_generate_cell_deterministic() {
    let params = CellParams {
        parent_id: "test_belt".to_string(),
        cell_type: CellType::Belt,
        cell_index: (0, 0, 0),
        cell_size: 1000.0,
        cell_center: DVec3::ZERO,
        belt_template: Some(AsteroidBeltTemplate {
            entity_type: "asteroid_belt".to_string(),
            meshes: vec!["mesh_1".to_string(), "mesh_2".to_string()],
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

    // Generate cell twice
    let asteroids1 = crate::belt_field_generation::generate_cell(&params);
    let asteroids2 = crate::belt_field_generation::generate_cell(&params);

    // Should have same number of asteroids
    assert_eq!(asteroids1.len(), asteroids2.len());

    // Each asteroid should have identical properties
    for (a1, a2) in asteroids1.iter().zip(asteroids2.iter()) {
        assert_eq!(a1.stable_id, a2.stable_id);
        assert!((a1.position - a2.position).length() < 1e-6);
        assert!((a1.rotation.dot(a2.rotation)).abs() > 1.0 - 1e-6);
        assert!((a1.radius - a2.radius).abs() < 1e-6);
        assert!((a1.mass - a2.mass).abs() < 1e-6);
        assert_eq!(a1.mesh_name, a2.mesh_name);
    }
}

#[test]
fn test_generate_cell_asteroids_within_cell() {
    let cell_size = 1000.0;
    let params = CellParams {
        parent_id: "test_belt".to_string(),
        cell_type: CellType::Belt,
        cell_index: (0, 0, 0),
        cell_size,
        cell_center: DVec3::ZERO,
        belt_template: Some(AsteroidBeltTemplate {
            entity_type: "asteroid_belt".to_string(),
            meshes: vec!["mesh_1".to_string(), "mesh_2".to_string()],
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

#[test]
fn test_mass_verification() {
    let params = CellParams {
        parent_id: "test_belt".to_string(),
        cell_type: CellType::Belt,
        cell_index: (0, 0, 0),
        cell_size: 1000.0,
        cell_center: DVec3::ZERO,
        belt_template: Some(AsteroidBeltTemplate {
            entity_type: "asteroid_belt".to_string(),
            meshes: vec!["mesh_1".to_string(), "mesh_2".to_string()],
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
        size_distribution: vec![
            SizeDistributionEntry {
                radius: 1000.0,
                weight: 1.0,
            },
            SizeDistributionEntry {
                radius: 5000.0,
                weight: 0.5,
            },
        ],
        density: 3000.0,
        seed: 20_260_930,
        simulation_time: 0.0,
        detail_level: 1.0,
    };

    let asteroids = crate::belt_field_generation::generate_cell(&params);

    for asteroid in &asteroids {
        let expected_mass =
            params.density * (4.0 / 3.0) * std::f32::consts::PI * asteroid.radius.powi(3);
        let relative_error = (asteroid.mass - expected_mass).abs() / expected_mass;
        assert!(
            relative_error < 1e-6,
            "Asteroid mass {} != expected {} (relative error {})",
            asteroid.mass,
            expected_mass,
            relative_error
        );
    }
}

#[test]
fn test_generated_sector_has_no_overlaps_after_separation() {
    let params = CellParams {
        parent_id: "test_belt".to_string(),
        cell_type: CellType::Belt,
        cell_index: (0, 0, 0),
        cell_size: 1000.0,
        cell_center: DVec3::ZERO,
        belt_template: Some(AsteroidBeltTemplate {
            entity_type: "asteroid_belt".to_string(),
            meshes: vec!["mesh_1".to_string(), "mesh_2".to_string()],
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

    let mut asteroids = crate::belt_field_generation::generate_cell(&params);
    separate_overlaps(&mut asteroids);

    // Every pair must be separated by at least the sum of their radii.
    for i in 0..asteroids.len() {
        for j in (i + 1)..asteroids.len() {
            let ai = asteroids.get(i).expect("index i is valid by loop bounds");
            let aj = asteroids.get(j).expect("index j is valid by loop bounds");
            let distance = (ai.position - aj.position).length();
            let min_distance = ai.radius + aj.radius;
            assert!(
                distance >= f64::from(min_distance) - 1.0,
                "Asteroids {} and {} overlap: distance {:.3} < min {:.3}",
                ai.stable_id,
                aj.stable_id,
                distance,
                min_distance
            );
        }
    }
}
