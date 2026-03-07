use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use chevron_core::protocol::ServerMessage;

use crate::plugins::input::PendingOrders;
use crate::plugins::network::{NetworkChannel, ServerMessageReceived};
use crate::plugins::turn_manager::LastTurnResult;
use crate::{AppState, CoreGameState};

pub struct LobbyUiPlugin;

impl Plugin for LobbyUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LobbyState>()
            .add_systems(EguiPrimaryContextPass, lobby_ui.run_if(in_state(AppState::Lobby)))
            .add_systems(OnEnter(AppState::Lobby), reset_lobby)
            .add_systems(OnExit(AppState::Lobby), cleanup_lobby_errors)
            .add_observer(handle_lobby_server_message);
    }
}

#[derive(Resource)]
pub struct LobbyState {
    pub server_url: String,
    pub player_name: String,
    pub status: LobbyStatus,
    /// On WASM, receives text from the async clipboard API when the paste
    /// button is clicked. Polled each frame and applied to server_url.
    #[cfg(target_arch = "wasm32")]
    paste_buffer: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

impl Default for LobbyState {
    fn default() -> Self {
        Self {
            server_url: default_server_url(),
            player_name: format!("Player_{}", rand::random::<u16>()),
            status: LobbyStatus::Idle,
            #[cfg(target_arch = "wasm32")]
            paste_buffer: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }
}

/// Returns `wss://` when served over HTTPS (e.g. Cloud Run / GitHub Pages) so
/// the browser doesn't block the connection as mixed content. Falls back to
/// `ws://` for local dev over HTTP.
fn default_server_url() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let is_https = web_sys::window()
            .and_then(|w| w.location().protocol().ok())
            .map(|p| p == "https:")
            .unwrap_or(false);
        let scheme = if is_https { "wss" } else { "ws" };
        format!("{scheme}://localhost:3000/ws")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        "ws://localhost:3000/ws".to_string()
    }
}

#[derive(Default, Clone)]
pub enum LobbyStatus {
    #[default]
    Idle,
    Connecting,
    WaitingForOpponent,
    Error(String),
}

fn reset_lobby(mut lobby: ResMut<LobbyState>) {
    lobby.status = LobbyStatus::Idle;
}

fn cleanup_lobby_errors(mut lobby: ResMut<LobbyState>) {
    if let LobbyStatus::Error(_) = &lobby.status {
        lobby.status = LobbyStatus::Idle;
    }
}

fn lobby_ui(
    mut contexts: EguiContexts,
    mut lobby: ResMut<LobbyState>,
    network: Res<NetworkChannel>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    let Ok(ctx) = contexts.ctx_mut() else { return };

    egui::Window::new("Online Play")
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| match lobby.status.clone() {
            LobbyStatus::Idle | LobbyStatus::Error(_) => {
                // On WASM, Bevy's canvas calls preventDefault() on Ctrl+V so
                // the browser never fires the paste DOM event. Use the async
                // Clipboard API instead, triggered by an explicit button click.
                #[cfg(target_arch = "wasm32")]
                {
                    // Drop the lock guard before mutating server_url to satisfy
                    // the borrow checker (guard holds a ref to lobby).
                    let pending = lobby.paste_buffer.try_lock().ok().and_then(|mut g| g.take());
                    if let Some(text) = pending {
                        lobby.server_url = text;
                    }
                }

                ui.label("Server address:");
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut lobby.server_url);
                    #[cfg(target_arch = "wasm32")]
                    if ui.small_button("📋").on_hover_text("Paste from clipboard").clicked() {
                        let buf = std::sync::Arc::clone(&lobby.paste_buffer);
                        wasm_bindgen_futures::spawn_local(async move {
                            if let Some(text) = read_clipboard().await {
                                *buf.lock().unwrap() = Some(text);
                            }
                        });
                    }
                });
                ui.add_space(5.0);
                ui.label("Player name:");
                ui.text_edit_singleline(&mut lobby.player_name);
                ui.add_space(10.0);

                if let LobbyStatus::Error(msg) = &lobby.status {
                    ui.colored_label(egui::Color32::RED, msg);
                    ui.add_space(5.0);
                }

                if ui.button("Find Match").clicked() {
                    let url = lobby.server_url.clone();
                    let name = lobby.player_name.clone();
                    network.connect(&url, &name);
                    lobby.status = LobbyStatus::Connecting;
                }

                ui.add_space(5.0);
                if ui.button("Back to Menu").clicked() {
                    network.disconnect();
                    next_state.set(AppState::Menu);
                }
            }
            LobbyStatus::Connecting => {
                ui.label("Connecting...");
                ui.add_space(5.0);
                if ui.button("Cancel").clicked() {
                    network.disconnect();
                    lobby.status = LobbyStatus::Idle;
                }
            }
            LobbyStatus::WaitingForOpponent => {
                ui.label("Waiting for opponent...");
                ui.add_space(5.0);
                ui.spinner();
                ui.add_space(5.0);
                if ui.button("Cancel").clicked() {
                    network.disconnect();
                    lobby.status = LobbyStatus::Idle;
                }
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn handle_lobby_server_message(
    trigger: On<ServerMessageReceived>,
    current_state: Res<State<AppState>>,
    mut lobby: ResMut<LobbyState>,
    mut core_state: ResMut<CoreGameState>,
    mut orders: ResMut<PendingOrders>,
    mut last_result: ResMut<LastTurnResult>,
    mut next_state: ResMut<NextState<AppState>>,
    mut online_player: ResMut<OnlinePlayerId>,
) {
    if *current_state.get() != AppState::Lobby {
        return;
    }

    match &trigger.event().0 {
        ServerMessage::LobbyJoined {
            player_id,
            match_id: _,
        } => {
            online_player.0 = Some(*player_id);
            lobby.status = LobbyStatus::WaitingForOpponent;
        }
        ServerMessage::MatchStarted { initial_state } => {
            core_state.0 = initial_state.clone();
            orders.orders.clear();
            orders.current_player = online_player.0.unwrap_or(chevron_core::PlayerId(0));
            orders.p0_confirmed = false;
            last_result.result = None;
            next_state.set(AppState::Planning);
        }
        ServerMessage::Error { message } => {
            lobby.status = LobbyStatus::Error(message.clone());
        }
        ServerMessage::WaitingForOpponent => {
            lobby.status = LobbyStatus::WaitingForOpponent;
        }
        _ => {}
    }
}

/// Tracks which PlayerId the server assigned to us for online play.
#[derive(Resource, Default)]
pub struct OnlinePlayerId(pub Option<chevron_core::PlayerId>);

/// Reads plain text from the browser clipboard using the async Clipboard API.
/// Requires a secure context (localhost or HTTPS).
#[cfg(target_arch = "wasm32")]
async fn read_clipboard() -> Option<String> {
    let window = web_sys::window()?;
    let promise = window.navigator().clipboard().read_text();
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .ok()
        .and_then(|v| v.as_string())
}
