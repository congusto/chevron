use std::collections::HashMap;

use chevron_core::{
    GameState, PlayerActions, PlayerId, ServerMessage, ShipAction, ShipId, resolve_turn,
};
use tokio::sync::mpsc;
use tracing::{debug, error, info};

/// Server-side match state, coordinating turn resolution for two players.
pub struct Match {
    pub match_id: String,
    pub state: GameState,
    actions: [Option<PlayerActions>; 2],
    player_txs: [mpsc::Sender<ServerMessage>; 2],
}

impl Match {
    pub fn new(
        match_id: String,
        state: GameState,
        player_txs: [mpsc::Sender<ServerMessage>; 2],
    ) -> Self {
        Self {
            match_id,
            state,
            actions: [None, None],
            player_txs,
        }
    }

    /// Submit actions for a player. When both players have submitted,
    /// resolves the turn and broadcasts the result.
    pub async fn submit_actions(&mut self, actions: PlayerActions) -> Result<(), String> {
        let idx = actions.player_id.0 as usize;
        if idx >= 2 {
            return Err("invalid player id".to_string());
        }

        // Validate that all ships belong to this player and exist.
        for &ship_id in actions.actions.keys() {
            let ship = self.state.ships.iter().find(|s| s.id == ship_id);
            match ship {
                Some(s) => {
                    if s.owner != actions.player_id {
                        return Err(format!(
                            "ship {} does not belong to player {}",
                            ship_id, actions.player_id
                        ));
                    }
                    if s.hp <= 0.0 {
                        return Err(format!("ship {} is dead", ship_id));
                    }
                }
                None => return Err(format!("unknown ship {}", ship_id)),
            }
        }

        self.actions[idx] = Some(actions);

        // Check if both players have submitted.
        if self.actions[0].is_some() && self.actions[1].is_some() {
            self.resolve_and_broadcast().await;
        }

        Ok(())
    }

    async fn resolve_and_broadcast(&mut self) {
        let both_actions: Vec<PlayerActions> = self
            .actions
            .iter()
            .map(|a| a.clone().expect("both actions present"))
            .collect();

        // Generate seed AFTER both players have committed — prevents RNG manipulation.
        let seed: u64 = rand::random();

        match resolve_turn(&self.state, &both_actions, seed) {
            Ok(turn_result) => {
                self.state = turn_result.new_state.clone();
                let living: Vec<_> = self.state.living_ships().map(|s| (s.owner, s.hp)).collect();
                debug!(
                    match_id = %self.match_id,
                    turn = self.state.turn.0,
                    ships_alive = living.len(),
                    events = turn_result.events.len(),
                    "turn resolved"
                );

                // Broadcast turn result.
                for tx in &self.player_txs {
                    let _ = tx
                        .send(ServerMessage::TurnResult(turn_result.clone()))
                        .await;
                }

                // Check for match end.
                if self.state.is_match_over() {
                    let winner = match &self.state.phase {
                        chevron_core::MatchPhase::Won { winner } => Some(*winner),
                        chevron_core::MatchPhase::Draw => None,
                        chevron_core::MatchPhase::InProgress => unreachable!(),
                    };
                    info!(match_id = %self.match_id, ?winner, "match over");
                    for tx in &self.player_txs {
                        let _ = tx.send(ServerMessage::MatchOver { winner }).await;
                    }
                }
            }
            Err(e) => {
                error!(match_id = %self.match_id, error = %e, "resolve_turn failed");
                for tx in &self.player_txs {
                    let _ = tx
                        .send(ServerMessage::Error {
                            message: format!("turn resolution error: {e}"),
                        })
                        .await;
                }
            }
        }

        // Reset actions for next turn.
        self.actions = [None, None];
    }

    /// Auto-submit Hold for all living ships of a player (used on timeout / disconnect).
    pub fn build_hold_actions(state: &GameState, player: PlayerId) -> PlayerActions {
        let actions: HashMap<ShipId, ShipAction> = state
            .ships_for_player(player)
            .map(|ship| (ship.id, ShipAction::Hold))
            .collect();
        PlayerActions {
            player_id: player,
            actions,
        }
    }

    /// Whether this match is over.
    pub fn is_over(&self) -> bool {
        self.state.is_match_over()
    }

    /// Send a forfeit message — the opponent wins.
    pub async fn forfeit(&self, disconnected: PlayerId) {
        let winner = PlayerId(1 - disconnected.0);
        info!(
            match_id = %self.match_id,
            disconnected = %disconnected,
            winner = %winner,
            "player forfeited"
        );
        for tx in &self.player_txs {
            let _ = tx
                .send(ServerMessage::MatchOver {
                    winner: Some(winner),
                })
                .await;
        }
    }
}
