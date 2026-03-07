use serde::{Deserialize, Serialize};

/// Tunable game parameters. All values have sensible defaults per the game design document.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct GameConfig {
    /// Maximum thrust force per action.
    pub max_force: f32,
    /// Units of intended distance per unit of force.
    pub distance_per_force: f32,
    /// Scatter radius per unit of force.
    pub scatter_per_force: f32,
    /// Force decay constant for the inverse-sqrt remaining-force formula.
    pub decay_rate: f32,
    /// Distance threshold for collision detection.
    pub collision_radius: f32,
    /// Scales remaining force x alignment into HP damage.
    pub damage_multiplier: f32,
    /// Scales collision force ratio into recoil distance.
    pub recoil_multiplier: f32,
    /// Initial hit points per ship.
    pub ship_starting_hp: f32,
    /// Number of ships each player controls.
    pub ships_per_player: u8,
    /// Arena horizontal extent.
    pub arena_width: f32,
    /// Arena vertical extent.
    pub arena_height: f32,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            max_force: 100.0,
            distance_per_force: 5.0,
            scatter_per_force: 1.5,
            decay_rate: 0.01,
            collision_radius: 20.0,
            damage_multiplier: 1.0,
            recoil_multiplier: 30.0,
            ship_starting_hp: 100.0,
            ships_per_player: 3,
            arena_width: 1000.0,
            arena_height: 1000.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_values_are_correct() {
        let c = GameConfig::default();
        assert_eq!(c.max_force, 100.0);
        assert_eq!(c.distance_per_force, 5.0);
        assert_eq!(c.scatter_per_force, 1.5);
        assert_eq!(c.decay_rate, 0.01);
        assert_eq!(c.collision_radius, 20.0);
        assert_eq!(c.damage_multiplier, 1.0);
        assert_eq!(c.recoil_multiplier, 30.0);
        assert_eq!(c.ship_starting_hp, 100.0);
        assert_eq!(c.ships_per_player, 3);
        assert_eq!(c.arena_width, 1000.0);
        assert_eq!(c.arena_height, 1000.0);
    }

    #[test]
    fn json_roundtrip() {
        let config = GameConfig::default();
        let json = serde_json::to_string(&config).unwrap();
        let back: GameConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(config, back);
    }

    #[test]
    fn bincode_roundtrip() {
        let config = GameConfig::default();
        let bytes = bincode::serde::encode_to_vec(&config, bincode::config::standard()).unwrap();
        let (back, _len): (GameConfig, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(config, back);
    }

    #[test]
    fn custom_config_roundtrip() {
        let config = GameConfig {
            max_force: 200.0,
            ships_per_player: 5,
            arena_width: 2000.0,
            ..GameConfig::default()
        };
        let json = serde_json::to_string_pretty(&config).unwrap();
        let back: GameConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(config, back);
    }
}
