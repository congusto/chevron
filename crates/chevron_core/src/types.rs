use std::fmt;

use serde::{Deserialize, Serialize};

/// Identifies a player in a match (0 or 1 for a two-player game).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlayerId(pub u8);

/// Identifies a ship within a match.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShipId(pub u16);

/// Sequential turn counter starting at 0.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TurnNumber(pub u32);

impl fmt::Display for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "P{}", self.0)
    }
}

impl fmt::Display for ShipId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "S{}", self.0)
    }
}

impl fmt::Display for TurnNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "T{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_id_display() {
        assert_eq!(PlayerId(0).to_string(), "P0");
        assert_eq!(PlayerId(1).to_string(), "P1");
        assert_eq!(PlayerId(255).to_string(), "P255");
    }

    #[test]
    fn ship_id_display() {
        assert_eq!(ShipId(0).to_string(), "S0");
        assert_eq!(ShipId(42).to_string(), "S42");
    }

    #[test]
    fn turn_number_display() {
        assert_eq!(TurnNumber(0).to_string(), "T0");
        assert_eq!(TurnNumber(100).to_string(), "T100");
    }

    #[test]
    fn player_id_json_roundtrip() {
        let id = PlayerId(1);
        let json = serde_json::to_string(&id).unwrap();
        let back: PlayerId = serde_json::from_str(&json).unwrap();
        assert_eq!(id, back);
    }

    #[test]
    fn ship_id_json_roundtrip() {
        let id = ShipId(42);
        let json = serde_json::to_string(&id).unwrap();
        let back: ShipId = serde_json::from_str(&json).unwrap();
        assert_eq!(id, back);
    }

    #[test]
    fn turn_number_json_roundtrip() {
        let tn = TurnNumber(7);
        let json = serde_json::to_string(&tn).unwrap();
        let back: TurnNumber = serde_json::from_str(&json).unwrap();
        assert_eq!(tn, back);
    }

    #[test]
    fn player_id_bincode_roundtrip() {
        let id = PlayerId(2);
        let bytes = bincode::serde::encode_to_vec(&id, bincode::config::standard()).unwrap();
        let (back, _len): (PlayerId, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(id, back);
    }

    #[test]
    fn ship_id_bincode_roundtrip() {
        let id = ShipId(999);
        let bytes = bincode::serde::encode_to_vec(&id, bincode::config::standard()).unwrap();
        let (back, _len): (ShipId, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(id, back);
    }

    #[test]
    fn turn_number_bincode_roundtrip() {
        let tn = TurnNumber(123);
        let bytes = bincode::serde::encode_to_vec(&tn, bincode::config::standard()).unwrap();
        let (back, _len): (TurnNumber, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(tn, back);
    }

    #[test]
    fn ship_id_ordering() {
        assert!(ShipId(0) < ShipId(1));
        assert!(ShipId(1) < ShipId(100));
    }

    #[test]
    fn newtypes_are_copy() {
        let p = PlayerId(0);
        let p2 = p; // Copy
        assert_eq!(p, p2);

        let s = ShipId(0);
        let s2 = s;
        assert_eq!(s, s2);

        let t = TurnNumber(0);
        let t2 = t;
        assert_eq!(t, t2);
    }
}
