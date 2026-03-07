pub mod lobby;
pub mod match_runner;
pub mod network;

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::WebSocketUpgrade;
use axum::response::IntoResponse;
use axum::routing::get;
use chevron_core::GameConfig;
use tokio::sync::Mutex;

use crate::lobby::Lobby;
use crate::match_runner::Match;

/// Shared server state.
pub struct AppState {
    pub lobby: Mutex<Lobby>,
    pub active_match: Mutex<Option<Match>>,
}

async fn health() -> &'static str {
    "ok"
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<Arc<AppState>>) -> impl IntoResponse {
    ws.on_upgrade(|socket| network::handle_socket(socket, state))
}

pub fn build_app(config: GameConfig) -> (Router, Arc<AppState>) {
    let state = Arc::new(AppState {
        lobby: Mutex::new(Lobby::new(config)),
        active_match: Mutex::new(None),
    });

    let app = Router::new()
        .route("/health", get(health))
        .route("/ws", get(ws_handler))
        .with_state(state.clone());

    (app, state)
}
