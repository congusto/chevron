use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket};
use chevron_core::{ClientMessage, GameConfig, PlayerId, ServerMessage};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tracing::{error, info, warn};

use crate::lobby::Lobby;
use crate::AppState;

/// Handle an upgraded WebSocket connection.
pub async fn handle_socket(socket: WebSocket, state: Arc<AppState>) {
    let (mut ws_sink, mut ws_stream) = socket.split();

    // Channel for sending ServerMessages to this player's WS.
    let (tx, mut rx) = mpsc::channel::<ServerMessage>(32);

    // Spawn a task that forwards ServerMessages from the channel to the WebSocket sink.
    let send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            match bincode::serde::encode_to_vec(&msg, bincode::config::standard()) {
                Ok(bytes) => {
                    if ws_sink.send(Message::Binary(bytes.into())).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    error!("failed to encode ServerMessage: {e}");
                    break;
                }
            }
        }
    });

    let mut player_id: Option<PlayerId> = None;

    // Read loop: process incoming WebSocket messages.
    while let Some(Ok(msg)) = ws_stream.next().await {
        let bytes = match msg {
            Message::Binary(b) => b,
            Message::Close(_) => break,
            _ => continue,
        };

        let client_msg: ClientMessage =
            match bincode::serde::decode_from_slice(&bytes, bincode::config::standard()) {
                Ok((msg, _)) => msg,
                Err(e) => {
                    warn!("failed to decode ClientMessage: {e}");
                    let _ = tx
                        .send(ServerMessage::Error {
                            message: format!("invalid message: {e}"),
                        })
                        .await;
                    continue;
                }
            };

        match client_msg {
            ClientMessage::JoinLobby { player_name } => {
                info!(name = %player_name, "player joining lobby");
                let mut lobby = state.lobby.lock().await;

                match lobby.add_player(player_name, tx.clone()).await {
                    Ok(Some(new_match)) => {
                        player_id = Some(PlayerId(1)); // second player to join
                        let mut active = state.active_match.lock().await;
                        *active = Some(new_match);
                    }
                    Ok(None) => {
                        player_id = Some(PlayerId(0)); // first player
                    }
                    Err(e) => {
                        let _ = tx.send(ServerMessage::Error { message: e }).await;
                    }
                }
            }
            ClientMessage::SubmitActions(actions) => {
                let match_over = {
                    let mut active = state.active_match.lock().await;
                    if let Some(ref mut m) = *active {
                        if let Err(e) = m.submit_actions(actions).await {
                            let _ = tx.send(ServerMessage::Error { message: e }).await;
                        }
                        m.is_over()
                    } else {
                        let _ = tx
                            .send(ServerMessage::Error {
                                message: "no active match".to_string(),
                            })
                            .await;
                        false
                    }
                }; // drop active_match lock before reset
                if match_over {
                    reset_server_state(&state).await;
                }
            }
            ClientMessage::LeaveMatch => {
                // Take player_id so the post-loop handler doesn't double-forfeit.
                if let Some(pid) = player_id.take() {
                    {
                        let active = state.active_match.lock().await;
                        if let Some(ref m) = *active
                            && !m.is_over()
                        {
                            m.forfeit(pid).await;
                        }
                    } // drop active_match lock before reset
                    reset_server_state(&state).await;
                }
                break;
            }
        }
    }

    // Player disconnected — handle forfeit if mid-match, then reset.
    if let Some(pid) = player_id {
        {
            let active = state.active_match.lock().await;
            if let Some(ref m) = *active
                && !m.is_over()
            {
                m.forfeit(pid).await;
            }
        } // drop active_match lock before reset
        reset_server_state(&state).await;
    }

    send_task.abort();
}

/// Clear the active match and reset the lobby so a new game can start.
/// Must NOT be called while holding either the active_match or lobby lock.
async fn reset_server_state(state: &Arc<AppState>) {
    *state.active_match.lock().await = None;
    *state.lobby.lock().await = Lobby::new(GameConfig::default());
    info!("server state reset — ready for new match");
}
