use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use std::collections::HashSet;

use chevron_core::{PlayerId, ShipId};

use crate::{AppState, CoreGameState};

pub struct ShipPlugin;

impl Plugin for ShipPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_ship_assets)
            .add_systems(OnEnter(AppState::Planning), sync_ships)
            .add_systems(OnEnter(AppState::Resolving), sync_ships);
    }
}

#[derive(Component)]
pub struct ShipVisual {
    pub ship_id: ShipId,
}

#[derive(Component)]
pub struct HpBar;

#[derive(Resource)]
struct ShipAssets {
    mesh: Handle<Mesh>,
    material_p0: Handle<ColorMaterial>,
    material_p1: Handle<ColorMaterial>,
}

fn chevron_mesh() -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    // Chevron pointing right (heading=0): tip at (15,0), two back corners
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[15.0, 0.0, 0.0], [-8.0, -7.0, 0.0], [-8.0, 7.0, 0.0]],
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 3]);
    mesh.insert_indices(Indices::U32(vec![0, 1, 2]));
    mesh
}

fn setup_ship_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    let mesh = meshes.add(chevron_mesh());
    let material_p0 = materials.add(Color::srgb(0.2, 0.5, 1.0));
    let material_p1 = materials.add(Color::srgb(1.0, 0.3, 0.2));
    commands.insert_resource(ShipAssets {
        mesh,
        material_p0,
        material_p1,
    });
}

fn sync_ships(
    mut commands: Commands,
    state: Res<CoreGameState>,
    assets: Res<ShipAssets>,
    existing: Query<(Entity, &ShipVisual)>,
) {
    let living_ids: HashSet<ShipId> = state.0.living_ships().map(|s| s.id).collect();

    // Despawn entities for dead ships
    for (entity, vis) in &existing {
        if !living_ids.contains(&vis.ship_id) {
            commands.entity(entity).despawn();
        }
    }

    // Track which ship IDs already have entities
    let existing_ids: HashSet<ShipId> = existing
        .iter()
        .filter(|(_, vis)| living_ids.contains(&vis.ship_id))
        .map(|(_, vis)| vis.ship_id)
        .collect();

    // Update existing + spawn missing
    for ship in state.0.living_ships() {
        let material = if ship.owner == PlayerId(0) {
            assets.material_p0.clone()
        } else {
            assets.material_p1.clone()
        };

        if existing_ids.contains(&ship.id) {
            // Update transform for existing entity
            for (entity, vis) in &existing {
                if vis.ship_id == ship.id {
                    commands.entity(entity).insert(
                        Transform::from_xyz(ship.position.x, ship.position.y, 0.0)
                            .with_rotation(Quat::from_rotation_z(ship.heading)),
                    );
                }
            }
        } else {
            // Spawn new ship entity
            let hp_frac = (ship.hp / state.0.config.ship_starting_hp).clamp(0.0, 1.0);
            let bar_color = Color::srgb(1.0 - hp_frac, hp_frac, 0.1);

            commands
                .spawn((
                    Mesh2d(assets.mesh.clone()),
                    MeshMaterial2d(material),
                    Transform::from_xyz(ship.position.x, ship.position.y, 0.0)
                        .with_rotation(Quat::from_rotation_z(ship.heading)),
                    ShipVisual { ship_id: ship.id },
                ))
                .with_children(|parent| {
                    // HP bar above the ship
                    parent.spawn((
                        Sprite {
                            color: bar_color,
                            custom_size: Some(Vec2::new(20.0 * hp_frac, 3.0)),
                            ..default()
                        },
                        Transform::from_xyz(0.0, 15.0, 1.0),
                        HpBar,
                    ));
                });
        }
    }
}
