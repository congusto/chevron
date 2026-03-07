use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use chevron_core::PlayerId;

use crate::game_mode::{AiDifficulty, GameMode};
use crate::plugins::ai_opponent::AiThinking;
use crate::plugins::input::PendingOrders;
use crate::plugins::lobby_ui::OnlinePlayerId;
use crate::plugins::network::NetworkChannel;
use crate::plugins::turn_manager::{OnlineWaitingForServer, TurnConfirmed};
use crate::{AppState, CoreGameState};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, hud_system.run_if(in_state(AppState::Planning)));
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
) {
    let Some(state) = state else { return };
    let Ok(ctx) = contexts.ctx_mut() else { return };

    egui::Window::new("Status")
        .anchor(egui::Align2::LEFT_TOP, [10.0, 10.0])
        .resizable(false)
        .collapsible(false)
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

            ui.add_enabled_ui(all_ordered, |ui| {
                if ui.button("Confirm Turn").clicked() {
                    match &*game_mode {
                        GameMode::Online => {
                            // In online mode, send actions immediately and wait
                            commands.trigger(TurnConfirmed);
                        }
                        _ => {
                            if !orders.p0_confirmed {
                                orders.p0_confirmed = true;
                                match &*game_mode {
                                    GameMode::Hotseat => {
                                        orders.current_player = PlayerId(1);
                                    }
                                    GameMode::VsAi { .. } => {
                                        orders.current_player = PlayerId(1);
                                    }
                                    GameMode::Online => unreachable!(),
                                }
                            } else {
                                commands.trigger(TurnConfirmed);
                            }
                        }
                    }
                }
            });
        });
}
