use bevy::ecs::message::MessageWriter;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use chevron_core::MatchPhase;

use crate::game_mode::GameMode;
use crate::match_summary::MatchSummary;
use crate::plugins::network::NetworkChannel;
use crate::plugins::turn_manager::LastTurnResult;
use crate::{AppState, CoreGameState};

pub struct GameOverPlugin;

impl Plugin for GameOverPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(EguiPrimaryContextPass, game_over_ui.run_if(in_state(AppState::GameOver)));
    }
}

#[allow(clippy::too_many_arguments)]
fn game_over_ui(
    mut contexts: EguiContexts,
    core_state: Res<CoreGameState>,
    mut last_result: ResMut<LastTurnResult>,
    mut next_state: ResMut<NextState<AppState>>,
    mut exit_events: MessageWriter<AppExit>,
    game_mode: Res<GameMode>,
    network: Res<NetworkChannel>,
    summary: Res<MatchSummary>,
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

            ui.separator();
            ui.label(format!("Turns played: {}", summary.turns_played));
            ui.add_space(5.0);
            ui.label(format!(
                "Player 1 (Blue): dealt {:.0} dmg, destroyed {} ships",
                summary.damage_dealt[0], summary.ships_destroyed[0]
            ));
            ui.label(format!(
                "Player 2 (Red): dealt {:.0} dmg, destroyed {} ships",
                summary.damage_dealt[1], summary.ships_destroyed[1]
            ));

            // MVP
            if summary.damage_dealt[0] > summary.damage_dealt[1] {
                ui.label("MVP: Player 1 (Blue)");
            } else if summary.damage_dealt[1] > summary.damage_dealt[0] {
                ui.label("MVP: Player 2 (Red)");
            }

            ui.add_space(10.0);
            ui.separator();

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
