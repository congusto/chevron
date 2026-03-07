use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::prelude::*;
use std::collections::HashSet;

use chevron_core::{PlayerId, ResolvedEvent, ShipId};

use crate::plugins::turn_manager::LastTurnResult;
use crate::{AppState, CoreGameState};

pub struct ShipPlugin;

impl Plugin for ShipPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_ship_assets)
            .add_systems(OnEnter(AppState::Planning), sync_ships)
            .add_systems(
                OnEnter(AppState::Resolving),
                (sync_ships, apply_collision_flash).chain(),
            )
            .add_systems(
                Update,
                tick_collision_flash.run_if(in_state(AppState::Resolving)),
            );
    }
}

#[derive(Component)]
pub struct ShipVisual {
    pub ship_id: ShipId,
}

#[derive(Component)]
pub struct HpBar;

#[derive(Component)]
pub struct CollisionFlash {
    timer: Timer,
    original_material: Handle<ColorMaterial>,
}

#[derive(Resource)]
struct ShipAssets {
    mesh: Handle<Mesh>,
    material_p0: Handle<ColorMaterial>,
    material_p1: Handle<ColorMaterial>,
    material_flash: Handle<ColorMaterial>,
}

fn chevron_mesh() -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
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
    let material_flash = materials.add(Color::srgb(1.0, 1.0, 1.0));
    commands.insert_resource(ShipAssets {
        mesh,
        material_p0,
        material_p1,
        material_flash,
    });
}

fn sync_ships(
    mut commands: Commands,
    state: Option<Res<CoreGameState>>,
    assets: Res<ShipAssets>,
    existing: Query<(Entity, &ShipVisual)>,
) {
    let Some(state) = state else { return };
    let living_ids: HashSet<ShipId> = state.0.living_ships().map(|s| s.id).collect();

    // Despawn entities for dead ships
    for (entity, vis) in &existing {
        if !living_ids.contains(&vis.ship_id) {
            commands.entity(entity).despawn();
        }
    }

    let existing_ids: HashSet<ShipId> = existing
        .iter()
        .filter(|(_, vis)| living_ids.contains(&vis.ship_id))
        .map(|(_, vis)| vis.ship_id)
        .collect();

    for ship in state.0.living_ships() {
        let material = if ship.owner == PlayerId(0) {
            assets.material_p0.clone()
        } else {
            assets.material_p1.clone()
        };

        let pos = Vec3::new(ship.position.x, ship.position.y, 0.0);
        let rot = Quat::from_rotation_z(ship.heading);

        if existing_ids.contains(&ship.id) {
            for (entity, vis) in &existing {
                if vis.ship_id == ship.id {
                    commands
                        .entity(entity)
                        .insert(Transform::from_translation(pos).with_rotation(rot));
                }
            }
        } else {
            let hp_frac = (ship.hp / state.0.config.ship_starting_hp).clamp(0.0, 1.0);
            let bar_color = Color::srgb(1.0 - hp_frac, hp_frac, 0.1);

            commands
                .spawn((
                    Mesh2d(assets.mesh.clone()),
                    MeshMaterial2d(material),
                    Transform::from_translation(pos).with_rotation(rot),
                    ShipVisual { ship_id: ship.id },
                ))
                .with_children(|parent| {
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

fn tick_collision_flash(
    mut commands: Commands,
    time: Res<Time>,
    mut query: Query<(Entity, &mut CollisionFlash)>,
) {
    for (entity, mut flash) in &mut query {
        flash.timer.tick(time.delta());
        if flash.timer.is_finished() {
            commands
                .entity(entity)
                .insert(MeshMaterial2d(flash.original_material.clone()))
                .remove::<CollisionFlash>();
        }
    }
}

fn apply_collision_flash(
    mut commands: Commands,
    last_result: Res<LastTurnResult>,
    assets: Res<ShipAssets>,
    state: Option<Res<CoreGameState>>,
    existing: Query<(Entity, &ShipVisual, &MeshMaterial2d<ColorMaterial>)>,
) {
    let Some(state) = state else { return };
    let Some(result) = &last_result.result else {
        return;
    };

    // Collect ship IDs involved in collisions
    let mut collision_ships: HashSet<ShipId> = HashSet::new();
    for event in &result.events {
        if let ResolvedEvent::Collision { ship_a, ship_b, .. } = event {
            collision_ships.insert(*ship_a);
            collision_ships.insert(*ship_b);
        }
    }

    for (entity, vis, _current_mat) in &existing {
        if collision_ships.contains(&vis.ship_id) {
            // Determine the original material for this ship
            let ship_owner = state
                .0
                .living_ships()
                .find(|s| s.id == vis.ship_id)
                .map(|s| s.owner);
            let original = match ship_owner {
                Some(PlayerId(0)) => assets.material_p0.clone(),
                _ => assets.material_p1.clone(),
            };

            commands.entity(entity).insert((
                MeshMaterial2d(assets.material_flash.clone()),
                CollisionFlash {
                    timer: Timer::from_seconds(0.2, TimerMode::Once),
                    original_material: original,
                },
            ));
        }
    }
}
