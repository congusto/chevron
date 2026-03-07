use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use std::collections::HashMap;

use chevron_core::{PlayerId, ShipAction, ShipId};

use crate::plugins::ships::ShipVisual;
use crate::{AppState, CoreGameState};

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PendingOrders>()
            .init_resource::<FlingState>()
            .add_systems(OnEnter(AppState::Planning), reset_orders)
            .add_systems(
                Update,
                (handle_mouse_input, draw_fling_feedback).run_if(in_state(AppState::Planning)),
            );
    }
}

#[derive(Resource, Default)]
pub struct PendingOrders {
    pub orders: HashMap<ShipId, ShipAction>,
    pub current_player: PlayerId,
    pub p0_confirmed: bool,
}

#[derive(Resource, Default)]
pub struct FlingState {
    pub dragging: Option<(ShipId, Vec2)>,
}

impl Default for PlayerId {
    fn default() -> Self {
        PlayerId(0)
    }
}

fn reset_orders(mut orders: ResMut<PendingOrders>) {
    orders.orders.clear();
    orders.current_player = PlayerId(0);
    orders.p0_confirmed = false;
}

fn cursor_to_world(
    window: &Window,
    camera: &Camera,
    camera_transform: &GlobalTransform,
) -> Option<Vec2> {
    let cursor_pos = window.cursor_position()?;
    camera
        .viewport_to_world_2d(camera_transform, cursor_pos)
        .ok()
}

fn handle_mouse_input(
    mouse: Res<ButtonInput<MouseButton>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    state: Res<CoreGameState>,
    ships_q: Query<&ShipVisual>,
    mut orders: ResMut<PendingOrders>,
    mut fling: ResMut<FlingState>,
) {
    let Ok(window) = window_q.single() else {
        return;
    };
    let Ok((camera, cam_transform)) = camera_q.single() else {
        return;
    };

    let Some(cursor_world) = cursor_to_world(window, camera, cam_transform) else {
        return;
    };

    let current_player = orders.current_player;
    let max_force = state.0.config.max_force;
    let pick_radius = 20.0;

    // Right click: set Hold
    if mouse.just_pressed(MouseButton::Right) {
        for ship in state.0.ships_for_player(current_player) {
            if ship.position.distance(cursor_world) < pick_radius {
                orders.orders.insert(ship.id, ShipAction::Hold);
                // Cancel any active drag on this ship
                if let Some((dragging_id, _)) = fling.dragging {
                    if dragging_id == ship.id {
                        fling.dragging = None;
                    }
                }
                return;
            }
        }
    }

    // Left press: start drag
    if mouse.just_pressed(MouseButton::Left) {
        for ship in state.0.ships_for_player(current_player) {
            if ship.position.distance(cursor_world) < pick_radius {
                fling.dragging = Some((ship.id, ship.position));
                return;
            }
        }
    }

    // Left release: commit drag as thrust order
    if mouse.just_released(MouseButton::Left) {
        if let Some((ship_id, ship_pos)) = fling.dragging.take() {
            let drag_vec = cursor_world - ship_pos;
            let force = (drag_vec.length() / 5.0).min(max_force);
            if force > 1.0 {
                let direction = drag_vec.to_angle();
                orders
                    .orders
                    .insert(ship_id, ShipAction::Thrust { direction, force });
            } else {
                orders.orders.insert(ship_id, ShipAction::Hold);
            }
        }
    }
}

fn draw_fling_feedback(
    mut gizmos: Gizmos,
    fling: Res<FlingState>,
    state: Res<CoreGameState>,
    orders: Res<PendingOrders>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
) {
    // Draw existing orders as destination markers
    for (ship_id, action) in &orders.orders {
        if let ShipAction::Thrust { direction, force } = action {
            // Find ship position
            let Some(ship) = state.0.living_ships().find(|s| s.id == *ship_id) else {
                continue;
            };
            let dist = force * state.0.config.distance_per_force;
            let dest = ship.position + Vec2::from_angle(*direction) * dist;
            let scatter_r = force * state.0.config.scatter_per_force;

            let color = force_color(*force, state.0.config.max_force);
            gizmos.circle_2d(
                Isometry2d::from_translation(dest),
                scatter_r,
                color.with_alpha(0.3),
            );
            gizmos.circle_2d(Isometry2d::from_translation(dest), 3.0, color);
            gizmos.line_2d(ship.position, dest, color.with_alpha(0.4));
        }
        if let ShipAction::Hold = action {
            let Some(ship) = state.0.living_ships().find(|s| s.id == *ship_id) else {
                continue;
            };
            gizmos.circle_2d(
                Isometry2d::from_translation(ship.position),
                12.0,
                Color::srgb(0.8, 0.8, 0.2),
            );
        }
    }

    // Draw active drag preview
    let Some((ship_id, ship_pos)) = fling.dragging else {
        return;
    };
    let Ok(window) = window_q.single() else {
        return;
    };
    let Ok((camera, cam_transform)) = camera_q.single() else {
        return;
    };
    let Some(cursor_world) = cursor_to_world(window, camera, cam_transform) else {
        return;
    };

    let drag_vec = cursor_world - ship_pos;
    let max_force = state.0.config.max_force;
    let force = (drag_vec.length() / 5.0).min(max_force);
    let direction = drag_vec.to_angle();
    let dist = force * state.0.config.distance_per_force;
    let dest = ship_pos + Vec2::from_angle(direction) * dist;
    let scatter_r = force * state.0.config.scatter_per_force;

    let color = force_color(force, max_force);

    // Direction line from ship to cursor
    gizmos.line_2d(ship_pos, cursor_world, color);
    // Destination marker
    gizmos.circle_2d(Isometry2d::from_translation(dest), 4.0, color);
    // Scatter radius at destination
    gizmos.circle_2d(
        Isometry2d::from_translation(dest),
        scatter_r,
        color.with_alpha(0.4),
    );
    // Force text approximation: draw small tick marks along the line
    let _ = (ship_id, direction); // used above
}

fn force_color(force: f32, max_force: f32) -> Color {
    let t = (force / max_force).clamp(0.0, 1.0);
    Color::srgb(t, 1.0 - t, 0.1)
}
