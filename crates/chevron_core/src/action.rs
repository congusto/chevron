use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::types::{PlayerId, ShipId};

/// An action assigned to a single ship for one turn.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum ShipAction {
    /// Thrust in the given direction with the given force.
    Thrust {
        /// Absolute heading in radians.
        direction: f32,
        /// Force magnitude, 0.0 to max_force.
        force: f32,
    },
    /// Stay in place. No scatter, no heading change.
    Hold,
}

/// All actions submitted by one player for a single turn.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct PlayerActions {
    pub player_id: PlayerId,
    pub actions: HashMap<ShipId, ShipAction>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thrust_json_roundtrip() {
        let action = ShipAction::Thrust {
            direction: 1.57,
            force: 80.0,
        };
        let json = serde_json::to_string(&action).unwrap();
        let back: ShipAction = serde_json::from_str(&json).unwrap();
        assert_eq!(action, back);
    }

    #[test]
    fn hold_json_roundtrip() {
        let action = ShipAction::Hold;
        let json = serde_json::to_string(&action).unwrap();
        let back: ShipAction = serde_json::from_str(&json).unwrap();
        assert_eq!(action, back);
    }

    #[test]
    fn thrust_bincode_roundtrip() {
        let action = ShipAction::Thrust {
            direction: 3.14,
            force: 50.0,
        };
        let bytes = bincode::serde::encode_to_vec(&action, bincode::config::standard()).unwrap();
        let (back, _len): (ShipAction, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(action, back);
    }

    #[test]
    fn hold_bincode_roundtrip() {
        let action = ShipAction::Hold;
        let bytes = bincode::serde::encode_to_vec(&action, bincode::config::standard()).unwrap();
        let (back, _len): (ShipAction, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(action, back);
    }

    #[test]
    fn player_actions_json_roundtrip() {
        let mut actions = HashMap::new();
        actions.insert(
            ShipId(0),
            ShipAction::Thrust {
                direction: 0.0,
                force: 100.0,
            },
        );
        actions.insert(ShipId(1), ShipAction::Hold);
        let pa = PlayerActions {
            player_id: PlayerId(0),
            actions,
        };
        let json = serde_json::to_string(&pa).unwrap();
        let back: PlayerActions = serde_json::from_str(&json).unwrap();
        assert_eq!(pa, back);
    }

    #[test]
    fn player_actions_bincode_roundtrip() {
        let mut actions = HashMap::new();
        actions.insert(
            ShipId(3),
            ShipAction::Thrust {
                direction: 1.0,
                force: 25.0,
            },
        );
        actions.insert(ShipId(4), ShipAction::Hold);
        let pa = PlayerActions {
            player_id: PlayerId(1),
            actions,
        };
        let bytes = bincode::serde::encode_to_vec(&pa, bincode::config::standard()).unwrap();
        let (back, _len): (PlayerActions, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(pa, back);
    }
}
