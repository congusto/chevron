use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use chevron_core::{PlayerId, ShipAction};

use crate::game_mode::{AiDifficulty, GameMode};
use crate::plugins::ai_opponent::AiThinking;
use crate::plugins::input::{FlingState, PendingOrders};
use crate::plugins::lobby_ui::OnlinePlayerId;
use crate::plugins::network::NetworkChannel;
use crate::plugins::ships::ShipVisual;
use crate::plugins::turn_manager::{OnlineWaitingForServer, TurnConfirmed};
use crate::{AppState, CoreGameState};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            EguiPrimaryContextPass,
            (hud_system, hover_tooltip).run_if(in_state(AppState::Planning)),
        )
        .add_systems(
            Update,
            keyboard_shortcuts.run_if(in_state(AppState::Planning)),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn hud_system(
    mut contexts: EguiContexts,
    state: Option<Res<CoreGameState>>,
    mut orders: ResMut<PendingOrders>,
    mut commands: Commands,
    game_mode: Res<GameMode>,
    ai_thinking: Res<AiThinking>,
    online_waiting: Res<OnlineWaitingForServer>,
    online_player: Res<OnlinePlayerId>,
    network: Res<NetworkChannel>,
    mut fling: ResMut<FlingState>,
) {
    let Some(state) = state else { return };
    let Ok(ctx) = contexts.ctx_mut() else { return };

    egui::Window::new("Status")
        .anchor(egui::Align2::LEFT_TOP, [10.0, 10.0])
        .resizable(false)
        .collapsible(true)
        .show(ctx, |ui| {
            ui.label(format!("Turn: {}", state.0.turn.0));

            match &*game_mode {
                GameMode::Hotseat => {
                    let player_label = if orders.p0_confirmed {
                        "Player 2 (Red)"
                    } else {
                        "Player 1 (Blue)"
                    };
                    ui.label(format!("Planning: {}", player_label));
                }
                GameMode::VsAi { difficulty } => {
                    let ai_name = match difficulty {
                        AiDifficulty::Random => "Random AI",
                        AiDifficulty::Greedy => "Greedy AI",
                    };
                    ui.label(format!("Opponent: {}", ai_name));
                    if ai_thinking.0 {
                        ui.label("AI is thinking...");
                    } else {
                        ui.label("Your turn (Blue)");
                    }
                }
                GameMode::Online => {
                    if !network.is_connected() {
                        ui.colored_label(egui::Color32::RED, "Connection lost");
                    } else if online_waiting.0 {
                        ui.label("Waiting for opponent...");
                    } else {
                        let team = if online_player.0 == Some(chevron_core::PlayerId(0)) {
                            "Blue"
                        } else {
                            "Red"
                        };
                        ui.label(format!("Your turn ({})", team));
                    }
                }
            }

            ui.separator();
            ui.label("Ships:");
            for ship in state.0.living_ships() {
                let team = if ship.owner == PlayerId(0) {
                    "Blue"
                } else {
                    "Red"
                };
                ui.label(format!("  {} {}: HP {:.0}", team, ship.id, ship.hp));
            }

            ui.separator();
            ui.label("F1: Debug panel");
        });

    // Don't show the actions panel when AI is thinking
    if ai_thinking.0 {
        return;
    }

    // In VsAi mode, don't show actions panel when it's P1's turn
    if let GameMode::VsAi { .. } = &*game_mode
        && orders.p0_confirmed
    {
        return;
    }

    // In Online mode, don't show actions panel when waiting for server
    if *game_mode == GameMode::Online && online_waiting.0 {
        return;
    }

    let current_player = orders.current_player;
    let player_ship_count = state.0.ships_for_player(current_player).count();
    let player_order_count = orders
        .orders
        .keys()
        .filter(|id| {
            state
                .0
                .living_ships()
                .any(|s| s.id == **id && s.owner == current_player)
        })
        .count();
    let all_ordered = player_order_count >= player_ship_count && player_ship_count > 0;

    egui::Window::new("Actions")
        .anchor(egui::Align2::RIGHT_BOTTOM, [-10.0, -10.0])
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.label(format!(
                "Orders: {} / {}",
                player_order_count, player_ship_count
            ));

            if !all_ordered {
                ui.label("Click-drag ships to set thrust, right-click for Hold.");
            }

            // Undo button
            if !orders.orders.is_empty() && ui.button("Undo Last (U)").clicked() {
                undo_last_order(&mut orders, &state, &mut fling);
            }

            ui.add_enabled_ui(all_ordered, |ui| {
                if ui.button("Confirm Turn (Enter)").clicked() {
                    confirm_turn(&mut orders, &mut commands, &game_mode);
                }
            });
        });
}

fn confirm_turn(orders: &mut ResMut<PendingOrders>, commands: &mut Commands, game_mode: &GameMode) {
    match game_mode {
        GameMode::Online => {
            commands.trigger(TurnConfirmed);
        }
        _ => {
            if !orders.p0_confirmed {
                orders.p0_confirmed = true;
                orders.current_player = PlayerId(1);
            } else {
                commands.trigger(TurnConfirmed);
            }
        }
    }
}

fn undo_last_order(
    orders: &mut ResMut<PendingOrders>,
    state: &CoreGameState,
    fling: &mut ResMut<FlingState>,
) {
    let current_player = orders.current_player;
    // Find the last inserted order for current player's ships
    let last_key = orders
        .orders
        .keys()
        .filter(|id| {
            state
                .0
                .living_ships()
                .any(|s| s.id == **id && s.owner == current_player)
        })
        .last()
        .copied();
    if let Some(key) = last_key {
        orders.orders.remove(&key);
        // Cancel any active drag
        fling.dragging = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn keyboard_shortcuts(
    keys: Res<ButtonInput<KeyCode>>,
    state: Option<Res<CoreGameState>>,
    mut orders: ResMut<PendingOrders>,
    mut commands: Commands,
    game_mode: Res<GameMode>,
    ai_thinking: Res<AiThinking>,
    online_waiting: Res<OnlineWaitingForServer>,
    mut fling: ResMut<FlingState>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
) {
    let Some(state) = state else { return };

    if ai_thinking.0 {
        return;
    }
    if *game_mode == GameMode::Online && online_waiting.0 {
        return;
    }
    if let GameMode::VsAi { .. } = &*game_mode
        && orders.p0_confirmed
    {
        return;
    }

    // U: undo last order
    if keys.just_pressed(KeyCode::KeyU) {
        undo_last_order(&mut orders, &state, &mut fling);
    }

    // Enter: confirm turn when all ships have orders
    if keys.just_pressed(KeyCode::Enter) {
        let current_player = orders.current_player;
        let player_ship_count = state.0.ships_for_player(current_player).count();
        let player_order_count = orders
            .orders
            .keys()
            .filter(|id| {
                state
                    .0
                    .living_ships()
                    .any(|s| s.id == **id && s.owner == current_player)
            })
            .count();
        let all_ordered = player_order_count >= player_ship_count && player_ship_count > 0;
        if all_ordered {
            confirm_turn(&mut orders, &mut commands, &game_mode);
        }
    }

    // H: set Hold on nearest ship to cursor
    if keys.just_pressed(KeyCode::KeyH) {
        let Ok(window) = window_q.single() else {
            return;
        };
        let Ok((camera, cam_transform)) = camera_q.single() else {
            return;
        };
        let Some(cursor_pos) = window.cursor_position() else {
            return;
        };
        let Ok(cursor_world) = camera.viewport_to_world_2d(cam_transform, cursor_pos) else {
            return;
        };

        let current_player = orders.current_player;
        let pick_radius = 20.0;
        for ship in state.0.ships_for_player(current_player) {
            let ship_pos = Vec2::new(ship.position.x, ship.position.y);
            if ship_pos.distance(cursor_world) < pick_radius {
                orders.orders.insert(ship.id, ShipAction::Hold);
                if let Some((dragging_id, _, _)) = fling.dragging
                    && dragging_id == ship.id
                {
                    fling.dragging = None;
                }
                break;
            }
        }
    }
}

fn hover_tooltip(
    mut contexts: EguiContexts,
    state: Option<Res<CoreGameState>>,
    orders: Res<PendingOrders>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    _ships_q: Query<&ShipVisual>,
) {
    let Some(state) = state else { return };
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let Ok(window) = window_q.single() else {
        return;
    };
    let Ok((camera, cam_transform)) = camera_q.single() else {
        return;
    };
    let Some(cursor_pos) = window.cursor_position() else {
        return;
    };
    let Ok(cursor_world) = camera.viewport_to_world_2d(cam_transform, cursor_pos) else {
        return;
    };

    let hover_radius = 25.0;
    for ship in state.0.living_ships() {
        let ship_pos = Vec2::new(ship.position.x, ship.position.y);
        if ship_pos.distance(cursor_world) < hover_radius {
            #[allow(deprecated)]
            egui::show_tooltip_at_pointer(
                ctx,
                egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("ship_tooltip_layer")),
                egui::Id::new("ship_tooltip"),
                |ui: &mut egui::Ui| {
                    ui.label(format!("Ship {}", ship.id));
                    ui.label(format!("HP: {:.0}", ship.hp));
                    if let Some(action) = orders.orders.get(&ship.id) {
                        match action {
                            ShipAction::Thrust { direction, force } => {
                                ui.label(format!(
                                    "Thrust: {:.0} deg, force {:.1}",
                                    direction.to_degrees(),
                                    force
                                ));
                            }
                            ShipAction::Hold => {
                                ui.label("Hold");
                            }
                        }
                    } else {
                        ui.label("No order");
                    }
                },
            );
            break;
        }
    }
}
