use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

use chevron_core::{PlayerId, ResolvedEvent, ShipId};

use crate::plugins::turn_manager::{LastTurnResult, ResolveTimer};
use crate::{AppState, CoreGameState};

pub struct ShipPlugin;

impl Plugin for ShipPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_ship_assets)
            .add_systems(OnEnter(AppState::Planning), sync_ships)
            .add_systems(
                OnEnter(AppState::Resolving),
                (setup_ship_anim, apply_collision_flash).chain(),
            )
            .add_systems(
                Update,
                (animate_ships, tick_collision_flash).run_if(in_state(AppState::Resolving)),
            );
    }
}

#[derive(Component)]
pub struct ShipVisual {
    pub ship_id: ShipId,
}

#[derive(Component)]
pub struct HpBar;

/// Per-ship animation keyframes, attached during AppState::Resolving.
///
/// Two-phase animation:
///   t 0.0–0.5: lerp start_pos → mid_pos  (approach / movement)
///   t 0.5–1.0: lerp mid_pos  → end_pos   (recoil or hold)
#[derive(Component)]
pub struct ShipAnim {
    start_pos: Vec2,
    mid_pos: Vec2,
    end_pos: Vec2,
    end_heading: f32,
}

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
                        .insert(Transform::from_translation(pos).with_rotation(rot))
                        .remove::<ShipAnim>();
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

/// Build ShipAnim keyframes from the TurnResult events, called OnEnter(Resolving).
/// CoreGameState still holds the OLD positions at this point (state application is deferred).
fn setup_ship_anim(
    mut commands: Commands,
    state: Option<Res<CoreGameState>>,
    last_result: Res<LastTurnResult>,
    existing: Query<(Entity, &ShipVisual)>,
) {
    let Some(state) = state else { return };
    let Some(result) = &last_result.result else { return };

    // Seed each ship with its current (old) position as a default.
    let mut anim_map: HashMap<ShipId, ShipAnim> = state
        .0
        .living_ships()
        .map(|s| {
            let pos = Vec2::new(s.position.x, s.position.y);
            (
                s.id,
                ShipAnim {
                    start_pos: pos,
                    mid_pos: pos,
                    end_pos: pos,
                    end_heading: s.heading,
                },
            )
        })
        .collect();

    // ShipMoved: record start/end; mid defaults to end (no collision).
    for event in &result.events {
        if let ResolvedEvent::ShipMoved { ship_id, from, to, .. } = event {
            if let Some(anim) = anim_map.get_mut(ship_id) {
                anim.start_pos = Vec2::new(from.x, from.y);
                anim.mid_pos = Vec2::new(to.x, to.y);
                anim.end_pos = Vec2::new(to.x, to.y);
            }
        }
    }

    // Collision: set mid = collision point, end = recoil position.
    for event in &result.events {
        if let ResolvedEvent::Collision {
            ship_a,
            ship_b,
            point,
            recoil_to_a,
            recoil_to_b,
            ..
        } = event
        {
            let pt = Vec2::new(point.x, point.y);
            if let Some(anim) = anim_map.get_mut(ship_a) {
                anim.mid_pos = pt;
                anim.end_pos = Vec2::new(recoil_to_a.x, recoil_to_a.y);
            }
            if let Some(anim) = anim_map.get_mut(ship_b) {
                anim.mid_pos = pt;
                anim.end_pos = Vec2::new(recoil_to_b.x, recoil_to_b.y);
            }
        }
    }

    // Apply end_heading from new_state for ships that thrust.
    for ship in result.new_state.living_ships() {
        if let Some(anim) = anim_map.get_mut(&ship.id) {
            anim.end_heading = ship.heading;
        }
    }

    // Attach ShipAnim to each existing entity.
    for (entity, vis) in &existing {
        if let Some(anim) = anim_map.remove(&vis.ship_id) {
            commands.entity(entity).insert(anim);
        }
    }
}

/// Drive ship transforms from ShipAnim keyframes each frame during Resolving.
fn animate_ships(
    timer: Res<ResolveTimer>,
    mut query: Query<(&ShipAnim, &mut Transform)>,
) {
    let t = timer.timer.fraction();

    for (anim, mut transform) in &mut query {
        let pos = if t <= 0.5 {
            let phase = ease_out(t / 0.5);
            anim.start_pos.lerp(anim.mid_pos, phase)
        } else {
            let phase = ease_out((t - 0.5) / 0.5);
            anim.mid_pos.lerp(anim.end_pos, phase)
        };
        transform.translation.x = pos.x;
        transform.translation.y = pos.y;

        // Lerp heading over the full duration.
        let start_h = transform.rotation.to_euler(EulerRot::ZYX).0;
        let diff = (anim.end_heading - start_h + std::f32::consts::PI)
            .rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        transform.rotation = Quat::from_rotation_z(start_h + diff * t);
    }
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(2)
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
