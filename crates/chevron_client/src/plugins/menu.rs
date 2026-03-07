use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use chevron_core::{GameConfig, GameState};

use crate::game_mode::{AiDifficulty, GameMode};
use crate::plugins::input::PendingOrders;
use crate::plugins::turn_manager::LastTurnResult;
use crate::{AppState, CoreGameState};

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(EguiPrimaryContextPass, menu_ui.run_if(in_state(AppState::Menu)));
    }
}

fn menu_ui(
    mut contexts: EguiContexts,
    mut game_mode: ResMut<GameMode>,
    mut core_state: ResMut<CoreGameState>,
    mut orders: ResMut<PendingOrders>,
    mut last_result: ResMut<LastTurnResult>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    let Ok(ctx) = contexts.ctx_mut() else { return };

    egui::Window::new("Chevron: Space Ram")
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.add_space(10.0);

            let button_size = egui::vec2(200.0, 40.0);

            if ui
                .add_sized(button_size, egui::Button::new("Hotseat (2 Players)"))
                .clicked()
            {
                *game_mode = GameMode::Hotseat;
                start_game(
                    &mut core_state,
                    &mut orders,
                    &mut last_result,
                    &mut next_state,
                );
            }

            ui.add_space(5.0);

            if ui
                .add_sized(button_size, egui::Button::new("vs Random AI"))
                .clicked()
            {
                *game_mode = GameMode::VsAi {
                    difficulty: AiDifficulty::Random,
                };
                start_game(
                    &mut core_state,
                    &mut orders,
                    &mut last_result,
                    &mut next_state,
                );
            }

            ui.add_space(5.0);

            if ui
                .add_sized(button_size, egui::Button::new("vs Greedy AI"))
                .clicked()
            {
                *game_mode = GameMode::VsAi {
                    difficulty: AiDifficulty::Greedy,
                };
                start_game(
                    &mut core_state,
                    &mut orders,
                    &mut last_result,
                    &mut next_state,
                );
            }

            ui.add_space(5.0);

            if ui
                .add_sized(button_size, egui::Button::new("Online"))
                .clicked()
            {
                *game_mode = GameMode::Online;
                next_state.set(AppState::Lobby);
            }
        });
}

fn start_game(
    core_state: &mut ResMut<CoreGameState>,
    orders: &mut ResMut<PendingOrders>,
    last_result: &mut ResMut<LastTurnResult>,
    next_state: &mut ResMut<NextState<AppState>>,
) {
    core_state.0 = GameState::new(GameConfig::default());
    orders.orders.clear();
    orders.current_player = chevron_core::PlayerId(0);
    orders.p0_confirmed = false;
    last_result.result = None;
    next_state.set(AppState::Planning);
}
