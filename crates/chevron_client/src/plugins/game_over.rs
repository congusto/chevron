use bevy::ecs::message::MessageWriter;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use chevron_core::MatchPhase;

use crate::game_mode::GameMode;
use crate::plugins::network::NetworkChannel;
use crate::plugins::turn_manager::LastTurnResult;
use crate::{AppState, CoreGameState};

pub struct GameOverPlugin;

impl Plugin for GameOverPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, game_over_ui.run_if(in_state(AppState::GameOver)));
    }
}

fn game_over_ui(
    mut contexts: EguiContexts,
    core_state: Res<CoreGameState>,
    mut last_result: ResMut<LastTurnResult>,
    mut next_state: ResMut<NextState<AppState>>,
    mut exit_events: MessageWriter<AppExit>,
    game_mode: Res<GameMode>,
    network: Res<NetworkChannel>,
) {
    let Ok(ctx) = contexts.ctx_mut() else { return };

    let message = match &core_state.0.phase {
        MatchPhase::Won { winner } => format!("Player {} Wins!", winner.0 + 1),
        MatchPhase::Draw => "Draw!".to_string(),
        MatchPhase::InProgress => {
            if *game_mode == GameMode::Online && !network.is_connected() {
                "Connection Lost".to_string()
            } else {
                return;
            }
        }
    };

    egui::Window::new("Game Over")
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.heading(&message);
            ui.add_space(10.0);

            if ui.button("Play Again").clicked() {
                last_result.result = None;
                if *game_mode == GameMode::Online {
                    network.disconnect();
                }
                next_state.set(AppState::Menu);
            }

            if ui.button("Quit").clicked() {
                exit_events.write(AppExit::Success);
            }
        });
}
