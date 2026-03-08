use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use std::collections::HashMap;

use chevron_core::{PlayerId, ShipAction, ShipId};

use crate::game_mode::GameMode;
use crate::plugins::lobby_ui::OnlinePlayerId;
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
                (handle_mouse_input, handle_touch_input, draw_fling_feedback)
                    .run_if(in_state(AppState::Planning)),
            );
    }
}

#[derive(Resource)]
pub struct PendingOrders {
    pub orders: HashMap<ShipId, ShipAction>,
    pub current_player: PlayerId,
    pub p0_confirmed: bool,
}

impl Default for PendingOrders {
    fn default() -> Self {
        Self {
            orders: HashMap::new(),
            current_player: PlayerId(0),
            p0_confirmed: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputSource {
    Mouse,
    Touch(u64),
}

#[derive(Resource, Default)]
pub struct FlingState {
    pub dragging: Option<(ShipId, Vec2, InputSource)>,
}

fn reset_orders(
    mut orders: ResMut<PendingOrders>,
    game_mode: Res<GameMode>,
    online_player: Res<OnlinePlayerId>,
) {
    orders.orders.clear();
    if *game_mode == GameMode::Online {
        orders.current_player = online_player.0.unwrap_or(PlayerId(0));
    } else {
        orders.current_player = PlayerId(0);
    }
    orders.p0_confirmed = false;
}

fn viewport_to_world(
    viewport_pos: Vec2,
    camera: &Camera,
    camera_transform: &GlobalTransform,
) -> Option<Vec2> {
    camera
        .viewport_to_world_2d(camera_transform, viewport_pos)
        .ok()
}

fn cursor_to_world(
    window: &Window,
    camera: &Camera,
    camera_transform: &GlobalTransform,
) -> Option<Vec2> {
    let cursor_pos = window.cursor_position()?;
    viewport_to_world(cursor_pos, camera, camera_transform)
}

#[allow(clippy::too_many_arguments)]
fn handle_mouse_input(
    mouse: Res<ButtonInput<MouseButton>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    state: Option<Res<CoreGameState>>,
    _ships_q: Query<&ShipVisual>,
    mut orders: ResMut<PendingOrders>,
    mut fling: ResMut<FlingState>,
    game_mode: Res<GameMode>,
) {
    let Some(state) = state else { return };

    // In VsAi mode, skip input when it's P1's turn
    if let GameMode::VsAi { .. } = &*game_mode
        && orders.current_player == PlayerId(1)
    {
        return;
    }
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
            let ship_pos = Vec2::new(ship.position.x, ship.position.y);
            if ship_pos.distance(cursor_world) < pick_radius {
                orders.orders.insert(ship.id, ShipAction::Hold);
                if let Some((dragging_id, _, InputSource::Mouse)) = fling.dragging
                    && dragging_id == ship.id
                {
                    fling.dragging = None;
                }
                return;
            }
        }
    }

    // Left press: start drag
    if mouse.just_pressed(MouseButton::Left) {
        for ship in state.0.ships_for_player(current_player) {
            let ship_pos = Vec2::new(ship.position.x, ship.position.y);
            if ship_pos.distance(cursor_world) < pick_radius {
                fling.dragging = Some((ship.id, ship_pos, InputSource::Mouse));
                return;
            }
        }
    }

    // Left release: commit drag as thrust order
    if mouse.just_released(MouseButton::Left)
        && let Some((ship_id, ship_pos, InputSource::Mouse)) = fling.dragging
    {
        fling.dragging = None;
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

#[allow(clippy::too_many_arguments)]
fn handle_touch_input(
    touches: Res<Touches>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    state: Option<Res<CoreGameState>>,
    mut orders: ResMut<PendingOrders>,
    mut fling: ResMut<FlingState>,
    game_mode: Res<GameMode>,
) {
    let Some(state) = state else { return };

    // In VsAi mode, skip input when it's P1's turn
    if let GameMode::VsAi { .. } = &*game_mode
        && orders.current_player == PlayerId(1)
    {
        return;
    }
    let Ok((camera, cam_transform)) = camera_q.single() else {
        return;
    };

    let current_player = orders.current_player;
    let max_force = state.0.config.max_force;
    let pick_radius = 30.0; // Slightly larger for touch

    // Handle touch starts
    for touch in touches.iter_just_pressed() {
        let Some(touch_world) = viewport_to_world(touch.position(), camera, cam_transform) else {
            continue;
        };
        for ship in state.0.ships_for_player(current_player) {
            let ship_pos = Vec2::new(ship.position.x, ship.position.y);
            if ship_pos.distance(touch_world) < pick_radius {
                fling.dragging = Some((ship.id, ship_pos, InputSource::Touch(touch.id())));
                break;
            }
        }
    }

    // Handle touch releases
    for touch in touches.iter_just_released() {
        if let Some((ship_id, ship_pos, InputSource::Touch(id))) = fling.dragging
            && id == touch.id()
        {
            fling.dragging = None;
            let Some(touch_world) = viewport_to_world(touch.position(), camera, cam_transform)
            else {
                continue;
            };
            let drag_vec = touch_world - ship_pos;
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
    state: Option<Res<CoreGameState>>,
    orders: Res<PendingOrders>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    touches: Res<Touches>,
) {
    let Some(state) = state else { return };

    // Draw existing orders as destination markers
    for (ship_id, action) in &orders.orders {
        if let ShipAction::Thrust { direction, force } = action {
            let Some(ship) = state.0.living_ships().find(|s| s.id == *ship_id) else {
                continue;
            };
            let ship_pos = Vec2::new(ship.position.x, ship.position.y);
            let dist = force * state.0.config.distance_per_force;
            let dest = ship_pos + Vec2::from_angle(*direction) * dist;
            let scatter_r = force * state.0.config.scatter_per_force;

            let color = force_color(*force, state.0.config.max_force);
            gizmos.circle_2d(
                Isometry2d::from_translation(dest),
                scatter_r,
                color.with_alpha(0.3),
            );
            gizmos.circle_2d(Isometry2d::from_translation(dest), 3.0, color);
            gizmos.line_2d(ship_pos, dest, color.with_alpha(0.4));
        }
        if let ShipAction::Hold = action {
            let Some(ship) = state.0.living_ships().find(|s| s.id == *ship_id) else {
                continue;
            };
            let ship_pos = Vec2::new(ship.position.x, ship.position.y);
            gizmos.circle_2d(
                Isometry2d::from_translation(ship_pos),
                12.0,
                Color::srgb(0.8, 0.8, 0.2),
            );
        }
    }

    // Draw active drag preview
    let Some((_ship_id, ship_pos, source)) = fling.dragging else {
        return;
    };
    let Ok((camera, cam_transform)) = camera_q.single() else {
        return;
    };

    let world_pos = match source {
        InputSource::Mouse => {
            let Ok(window) = window_q.single() else {
                return;
            };
            cursor_to_world(window, camera, cam_transform)
        }
        InputSource::Touch(id) => {
            let touch = touches.get_pressed(id);
            touch.and_then(|t| viewport_to_world(t.position(), camera, cam_transform))
        }
    };

    let Some(cursor_world) = world_pos else {
        return;
    };

    let drag_vec = cursor_world - ship_pos;
    let max_force = state.0.config.max_force;
    let force = (drag_vec.length() / 5.0).min(max_force);
    let dist = force * state.0.config.distance_per_force;
    let dest = ship_pos + Vec2::from_angle(drag_vec.to_angle()) * dist;
    let scatter_r = force * state.0.config.scatter_per_force;

    let color = force_color(force, max_force);

    gizmos.line_2d(ship_pos, cursor_world, color);
    gizmos.circle_2d(Isometry2d::from_translation(dest), 4.0, color);
    gizmos.circle_2d(
        Isometry2d::from_translation(dest),
        scatter_r,
        color.with_alpha(0.4),
    );
}

fn force_color(force: f32, max_force: f32) -> Color {
    let t = (force / max_force).clamp(0.0, 1.0);
    let r = 0.2 + t * 0.7;
    let g = 0.9 - t * 0.7;
    let b = 0.2;
    Color::srgb(r, g, b)
}
