use serde::{Deserialize, Serialize};

use crate::action::PlayerActions;
use crate::event::TurnResult;
use crate::state::GameState;
use crate::types::PlayerId;

/// Messages sent from the client to the server.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ClientMessage {
    JoinLobby { player_name: String },
    SubmitActions(PlayerActions),
    LeaveMatch,
}

/// Messages sent from the server to the client.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ServerMessage {
    LobbyJoined {
        player_id: PlayerId,
        match_id: String,
    },
    MatchStarted {
        initial_state: GameState,
    },
    TurnResult(TurnResult),
    MatchOver {
        winner: Option<PlayerId>,
    },
    WaitingForOpponent,
    Error {
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use glam::Vec2;

    use super::*;
    use crate::action::ShipAction;
    use crate::config::GameConfig;
    use crate::event::ResolvedEvent;
    use crate::types::{ShipId, TurnNumber};

    #[test]
    fn join_lobby_json_roundtrip() {
        let msg = ClientMessage::JoinLobby {
            player_name: "Alice".to_string(),
        };
        let json = serde_json::to_string(&msg).unwrap();
        let back: ClientMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn submit_actions_json_roundtrip() {
        let mut actions = HashMap::new();
        actions.insert(
            ShipId(0),
            ShipAction::Thrust {
                direction: 0.0,
                force: 50.0,
            },
        );
        let msg = ClientMessage::SubmitActions(PlayerActions {
            player_id: PlayerId(0),
            actions,
        });
        let json = serde_json::to_string(&msg).unwrap();
        let back: ClientMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn leave_match_json_roundtrip() {
        let msg = ClientMessage::LeaveMatch;
        let json = serde_json::to_string(&msg).unwrap();
        let back: ClientMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn lobby_joined_json_roundtrip() {
        let msg = ServerMessage::LobbyJoined {
            player_id: PlayerId(1),
            match_id: "match-abc-123".to_string(),
        };
        let json = serde_json::to_string(&msg).unwrap();
        let back: ServerMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn match_started_json_roundtrip() {
        let msg = ServerMessage::MatchStarted {
            initial_state: GameState::new(GameConfig::default()),
        };
        let json = serde_json::to_string(&msg).unwrap();
        let back: ServerMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn turn_result_json_roundtrip() {
        let msg = ServerMessage::TurnResult(TurnResult {
            turn: TurnNumber(3),
            seed: 42,
            events: vec![ResolvedEvent::ShipMoved {
                ship_id: ShipId(0),
                from: Vec2::new(50.0, 250.0),
                to: Vec2::new(200.0, 260.0),
                scatter_offset: Vec2::new(3.0, -1.0),
            }],
            new_state: GameState::new(GameConfig::default()),
        });
        let json = serde_json::to_string(&msg).unwrap();
        let back: ServerMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn match_over_with_winner_json_roundtrip() {
        let msg = ServerMessage::MatchOver {
            winner: Some(PlayerId(0)),
        };
        let json = serde_json::to_string(&msg).unwrap();
        let back: ServerMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn match_over_draw_json_roundtrip() {
        let msg = ServerMessage::MatchOver { winner: None };
        let json = serde_json::to_string(&msg).unwrap();
        let back: ServerMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn waiting_for_opponent_json_roundtrip() {
        let msg = ServerMessage::WaitingForOpponent;
        let json = serde_json::to_string(&msg).unwrap();
        let back: ServerMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn error_json_roundtrip() {
        let msg = ServerMessage::Error {
            message: "invalid action".to_string(),
        };
        let json = serde_json::to_string(&msg).unwrap();
        let back: ServerMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(msg, back);
    }

    // Bincode roundtrips
    #[test]
    fn join_lobby_bincode_roundtrip() {
        let msg = ClientMessage::JoinLobby {
            player_name: "Bob".to_string(),
        };
        let bytes = bincode::serde::encode_to_vec(&msg, bincode::config::standard()).unwrap();
        let (back, _len): (ClientMessage, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn leave_match_bincode_roundtrip() {
        let msg = ClientMessage::LeaveMatch;
        let bytes = bincode::serde::encode_to_vec(&msg, bincode::config::standard()).unwrap();
        let (back, _len): (ClientMessage, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn lobby_joined_bincode_roundtrip() {
        let msg = ServerMessage::LobbyJoined {
            player_id: PlayerId(0),
            match_id: "xyz".to_string(),
        };
        let bytes = bincode::serde::encode_to_vec(&msg, bincode::config::standard()).unwrap();
        let (back, _len): (ServerMessage, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn match_started_bincode_roundtrip() {
        let msg = ServerMessage::MatchStarted {
            initial_state: GameState::new(GameConfig::default()),
        };
        let bytes = bincode::serde::encode_to_vec(&msg, bincode::config::standard()).unwrap();
        let (back, _len): (ServerMessage, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn waiting_for_opponent_bincode_roundtrip() {
        let msg = ServerMessage::WaitingForOpponent;
        let bytes = bincode::serde::encode_to_vec(&msg, bincode::config::standard()).unwrap();
        let (back, _len): (ServerMessage, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn error_bincode_roundtrip() {
        let msg = ServerMessage::Error {
            message: "oops".to_string(),
        };
        let bytes = bincode::serde::encode_to_vec(&msg, bincode::config::standard()).unwrap();
        let (back, _len): (ServerMessage, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(msg, back);
    }
}
