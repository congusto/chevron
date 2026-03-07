use std::collections::HashMap;

use chevron_core::{GameConfig, GameState, PlayerId, ServerMessage, ShipAction, ShipId};
use tokio::sync::mpsc;
use tracing::info;

use crate::match_runner::Match;

/// A player waiting in the lobby or actively in a match.
struct PlayerSlot {
    #[allow(dead_code)]
    player_id: PlayerId,
    #[allow(dead_code)]
    name: String,
    tx: mpsc::Sender<ServerMessage>,
}

/// Lobby state machine: accepts up to two players, then starts a match.
pub struct Lobby {
    players: Vec<PlayerSlot>,
    match_config: GameConfig,
}

impl Lobby {
    pub fn new(config: GameConfig) -> Self {
        Self {
            players: Vec::new(),
            match_config: config,
        }
    }

    /// Try to add a player to the lobby. Returns Some(Match) when two players
    /// have joined and the match should begin.
    pub async fn add_player(
        &mut self,
        name: String,
        tx: mpsc::Sender<ServerMessage>,
    ) -> Result<Option<Match>, String> {
        if self.players.len() >= 2 {
            return Err("lobby is full".to_string());
        }

        let player_id = PlayerId(self.players.len() as u8);
        let match_id = uuid::Uuid::new_v4().to_string();

        // Notify the joining player.
        let _ = tx
            .send(ServerMessage::LobbyJoined {
                player_id,
                match_id: match_id.clone(),
            })
            .await;

        self.players.push(PlayerSlot {
            player_id,
            name,
            tx,
        });

        if self.players.len() == 1 {
            info!(name = %self.players[0].name, "player waiting for opponent");
            // Still waiting for a second player.
            let _ = self.players[0]
                .tx
                .send(ServerMessage::WaitingForOpponent)
                .await;
            return Ok(None);
        }

        // Two players — start the match.
        let state = GameState::new(self.match_config.clone());
        info!(
            p0 = %self.players[0].name,
            p1 = %self.players[1].name,
            ships = state.ships.len(),
            "match starting"
        );

        // Broadcast MatchStarted to both.
        for slot in &self.players {
            let _ = slot
                .tx
                .send(ServerMessage::MatchStarted {
                    initial_state: state.clone(),
                })
                .await;
        }

        let txs = [self.players[0].tx.clone(), self.players[1].tx.clone()];

        let game_match = Match::new(match_id, state, txs);
        Ok(Some(game_match))
    }

    /// Number of players currently in the lobby.
    pub fn player_count(&self) -> usize {
        self.players.len()
    }

    /// Get the sender for a specific player by index, if present.
    pub fn player_tx(&self, idx: usize) -> Option<&mpsc::Sender<ServerMessage>> {
        self.players.get(idx).map(|s| &s.tx)
    }

    /// Build hold actions for all living ships of the given player in the provided state.
    pub fn hold_actions_for(state: &GameState, player: PlayerId) -> HashMap<ShipId, ShipAction> {
        state
            .ships_for_player(player)
            .map(|ship| (ship.id, ShipAction::Hold))
            .collect()
    }
}
