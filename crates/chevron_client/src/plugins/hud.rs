use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use chevron_core::PlayerId;

use crate::plugins::input::PendingOrders;
use crate::plugins::turn_manager::TurnConfirmed;
use crate::{AppState, CoreGameState};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, hud_system.run_if(in_state(AppState::Planning)));
    }
}

fn hud_system(
    mut contexts: EguiContexts,
    state: Res<CoreGameState>,
    mut orders: ResMut<PendingOrders>,
    mut turn_ev: EventWriter<TurnConfirmed>,
) {
    let ctx = contexts.ctx_mut();

    egui::Window::new("Status")
        .anchor(egui::Align2::LEFT_TOP, [10.0, 10.0])
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.label(format!("Turn: {}", state.0.turn.0));
            let player_label = if orders.p0_confirmed {
                "Player 2 (Red)"
            } else {
                "Player 1 (Blue)"
            };
            ui.label(format!("Planning: {}", player_label));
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

    // Count how many ships the current player has and how many have orders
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
                    if !orders.p0_confirmed {
                        // Player 0 done, switch to Player 1
                        orders.p0_confirmed = true;
                        orders.current_player = PlayerId(1);
                    } else {
                        // Both players done, fire turn
                        turn_ev.write(TurnConfirmed);
                    }
                }
            });
        });
}
