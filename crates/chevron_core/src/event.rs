use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::state::GameState;
use crate::types::{ShipId, TurnNumber};

/// A single resolved event that occurred during a turn.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ResolvedEvent {
    /// A ship moved from one position to another via thrust.
    ShipMoved {
        ship_id: ShipId,
        from: Vec2,
        to: Vec2,
        scatter_offset: Vec2,
    },
    /// A ship held its position.
    ShipHeld { ship_id: ShipId },
    /// Two ships collided.
    Collision {
        ship_a: ShipId,
        ship_b: ShipId,
        point: Vec2,
        damage_to_a: f32,
        damage_to_b: f32,
        recoil_to_a: Vec2,
        recoil_to_b: Vec2,
    },
    /// A ship was destroyed (HP reached 0).
    ShipDestroyed {
        ship_id: ShipId,
        by_collision_with: Option<ShipId>,
    },
}

/// The complete result of resolving one turn.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct TurnResult {
    pub turn: TurnNumber,
    pub seed: u64,
    pub events: Vec<ResolvedEvent>,
    pub new_state: GameState,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GameConfig;
    use crate::state::MatchPhase;
    use crate::types::PlayerId;

    #[test]
    fn ship_moved_json_roundtrip() {
        let event = ResolvedEvent::ShipMoved {
            ship_id: ShipId(0),
            from: Vec2::new(50.0, 250.0),
            to: Vec2::new(300.0, 260.0),
            scatter_offset: Vec2::new(5.0, -3.0),
        };
        let json = serde_json::to_string(&event).unwrap();
        let back: ResolvedEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(event, back);
    }

    #[test]
    fn ship_held_json_roundtrip() {
        let event = ResolvedEvent::ShipHeld { ship_id: ShipId(2) };
        let json = serde_json::to_string(&event).unwrap();
        let back: ResolvedEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(event, back);
    }

    #[test]
    fn collision_json_roundtrip() {
        let event = ResolvedEvent::Collision {
            ship_a: ShipId(0),
            ship_b: ShipId(3),
            point: Vec2::new(500.0, 400.0),
            damage_to_a: 35.5,
            damage_to_b: 62.1,
            recoil_to_a: Vec2::new(480.0, 390.0),
            recoil_to_b: Vec2::new(520.0, 410.0),
        };
        let json = serde_json::to_string(&event).unwrap();
        let back: ResolvedEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(event, back);
    }

    #[test]
    fn ship_destroyed_json_roundtrip() {
        let event = ResolvedEvent::ShipDestroyed {
            ship_id: ShipId(3),
            by_collision_with: Some(ShipId(0)),
        };
        let json = serde_json::to_string(&event).unwrap();
        let back: ResolvedEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(event, back);
    }

    #[test]
    fn ship_destroyed_no_collider_json_roundtrip() {
        let event = ResolvedEvent::ShipDestroyed {
            ship_id: ShipId(1),
            by_collision_with: None,
        };
        let json = serde_json::to_string(&event).unwrap();
        let back: ResolvedEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(event, back);
    }

    #[test]
    fn ship_moved_bincode_roundtrip() {
        let event = ResolvedEvent::ShipMoved {
            ship_id: ShipId(1),
            from: Vec2::new(100.0, 200.0),
            to: Vec2::new(400.0, 500.0),
            scatter_offset: Vec2::new(10.0, -7.0),
        };
        let bytes = bincode::serde::encode_to_vec(&event, bincode::config::standard()).unwrap();
        let (back, _len): (ResolvedEvent, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(event, back);
    }

    #[test]
    fn collision_bincode_roundtrip() {
        let event = ResolvedEvent::Collision {
            ship_a: ShipId(0),
            ship_b: ShipId(5),
            point: Vec2::new(600.0, 300.0),
            damage_to_a: 20.0,
            damage_to_b: 45.0,
            recoil_to_a: Vec2::new(580.0, 290.0),
            recoil_to_b: Vec2::new(620.0, 310.0),
        };
        let bytes = bincode::serde::encode_to_vec(&event, bincode::config::standard()).unwrap();
        let (back, _len): (ResolvedEvent, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(event, back);
    }

    #[test]
    fn turn_result_json_roundtrip() {
        let state = GameState::new(GameConfig::default());
        let result = TurnResult {
            turn: TurnNumber(1),
            seed: 12345,
            events: vec![
                ResolvedEvent::ShipHeld { ship_id: ShipId(0) },
                ResolvedEvent::ShipMoved {
                    ship_id: ShipId(3),
                    from: Vec2::new(950.0, 250.0),
                    to: Vec2::new(700.0, 260.0),
                    scatter_offset: Vec2::new(-2.0, 10.0),
                },
                ResolvedEvent::Collision {
                    ship_a: ShipId(1),
                    ship_b: ShipId(4),
                    point: Vec2::new(500.0, 500.0),
                    damage_to_a: 30.0,
                    damage_to_b: 55.0,
                    recoil_to_a: Vec2::new(490.0, 495.0),
                    recoil_to_b: Vec2::new(510.0, 505.0),
                },
                ResolvedEvent::ShipDestroyed {
                    ship_id: ShipId(4),
                    by_collision_with: Some(ShipId(1)),
                },
            ],
            new_state: state,
        };
        let json = serde_json::to_string(&result).unwrap();
        let back: TurnResult = serde_json::from_str(&json).unwrap();
        assert_eq!(result, back);
    }

    #[test]
    fn turn_result_bincode_roundtrip() {
        let state = GameState::new(GameConfig::default());
        let result = TurnResult {
            turn: TurnNumber(0),
            seed: 99999,
            events: vec![ResolvedEvent::ShipMoved {
                ship_id: ShipId(0),
                from: Vec2::ZERO,
                to: Vec2::new(100.0, 100.0),
                scatter_offset: Vec2::new(1.0, 1.0),
            }],
            new_state: state,
        };
        let bytes = bincode::serde::encode_to_vec(&result, bincode::config::standard()).unwrap();
        let (back, _len): (TurnResult, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(result, back);
    }

    #[test]
    fn turn_result_with_match_over_state() {
        let mut state = GameState::new(GameConfig::default());
        state.phase = MatchPhase::Won {
            winner: PlayerId(0),
        };
        let result = TurnResult {
            turn: TurnNumber(5),
            seed: 42,
            events: vec![ResolvedEvent::ShipDestroyed {
                ship_id: ShipId(5),
                by_collision_with: Some(ShipId(2)),
            }],
            new_state: state,
        };
        let json = serde_json::to_string(&result).unwrap();
        let back: TurnResult = serde_json::from_str(&json).unwrap();
        assert_eq!(result, back);
    }
}
