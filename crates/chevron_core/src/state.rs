use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::config::GameConfig;
use crate::types::{PlayerId, ShipId, TurnNumber};

/// A single ship in the game.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Ship {
    pub id: ShipId,
    pub owner: PlayerId,
    pub position: Vec2,
    /// Direction the chevron is pointing (radians).
    pub heading: f32,
    pub hp: f32,
    /// Affects collision recoil. Default 1.0.
    pub mass: f32,
}

/// Current phase of the match.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum MatchPhase {
    InProgress,
    Won { winner: PlayerId },
    Draw,
}

/// Complete game state at a point in time.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct GameState {
    pub config: GameConfig,
    pub turn: TurnNumber,
    pub ships: Vec<Ship>,
    pub phase: MatchPhase,
}

impl GameState {
    /// Create a new game with ships placed in starting positions.
    ///
    /// Player 0 ships: x=50.0, evenly spaced along y-axis, heading=0.0 (right).
    /// Player 1 ships: x=arena_width-50.0, evenly spaced along y-axis, heading=PI (left).
    pub fn new(config: GameConfig) -> Self {
        let n = config.ships_per_player;
        let mut ships = Vec::with_capacity(n as usize * 2);
        let mut next_id: u16 = 0;

        for player in 0u8..2 {
            let x = if player == 0 {
                50.0
            } else {
                config.arena_width - 50.0
            };
            let heading = if player == 0 {
                0.0
            } else {
                std::f32::consts::PI
            };

            for i in 0..n {
                // Evenly spaced along y-axis: divide arena_height into (n+1) segments
                let y = config.arena_height * (i as f32 + 1.0) / (n as f32 + 1.0);
                ships.push(Ship {
                    id: ShipId(next_id),
                    owner: PlayerId(player),
                    position: Vec2::new(x, y),
                    heading,
                    hp: config.ship_starting_hp,
                    mass: 1.0,
                });
                next_id += 1;
            }
        }

        Self {
            config,
            turn: TurnNumber(0),
            ships,
            phase: MatchPhase::InProgress,
        }
    }

    /// Iterator over ships with hp > 0.
    pub fn living_ships(&self) -> impl Iterator<Item = &Ship> {
        self.ships.iter().filter(|s| s.hp > 0.0)
    }

    /// Iterator over living ships belonging to a given player.
    pub fn ships_for_player(&self, player: PlayerId) -> impl Iterator<Item = &Ship> {
        self.ships
            .iter()
            .filter(move |s| s.owner == player && s.hp > 0.0)
    }

    /// Whether the match has ended (won or draw).
    pub fn is_match_over(&self) -> bool {
        !matches!(self.phase, MatchPhase::InProgress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_state() -> GameState {
        GameState::new(GameConfig::default())
    }

    #[test]
    fn new_creates_correct_number_of_ships() {
        let state = default_state();
        assert_eq!(state.ships.len(), 6); // 3 per player
    }

    #[test]
    fn new_player0_ships_on_left() {
        let state = default_state();
        let p0_ships: Vec<&Ship> = state.ships_for_player(PlayerId(0)).collect();
        assert_eq!(p0_ships.len(), 3);
        for ship in &p0_ships {
            assert_eq!(ship.position.x, 50.0);
            assert_eq!(ship.heading, 0.0);
            assert_eq!(ship.owner, PlayerId(0));
        }
    }

    #[test]
    fn new_player1_ships_on_right() {
        let state = default_state();
        let p1_ships: Vec<&Ship> = state.ships_for_player(PlayerId(1)).collect();
        assert_eq!(p1_ships.len(), 3);
        for ship in &p1_ships {
            assert_eq!(ship.position.x, 950.0); // 1000 - 50
            assert_eq!(ship.heading, std::f32::consts::PI);
            assert_eq!(ship.owner, PlayerId(1));
        }
    }

    #[test]
    fn new_ships_evenly_spaced_y() {
        let state = default_state();
        // With 3 ships and arena_height=1000, y positions should be 250, 500, 750
        let p0_ships: Vec<&Ship> = state.ships_for_player(PlayerId(0)).collect();
        assert_eq!(p0_ships[0].position.y, 250.0);
        assert_eq!(p0_ships[1].position.y, 500.0);
        assert_eq!(p0_ships[2].position.y, 750.0);
    }

    #[test]
    fn new_ships_have_correct_hp_and_mass() {
        let state = default_state();
        for ship in &state.ships {
            assert_eq!(ship.hp, 100.0);
            assert_eq!(ship.mass, 1.0);
        }
    }

    #[test]
    fn new_ships_have_unique_ids() {
        let state = default_state();
        let ids: Vec<ShipId> = state.ships.iter().map(|s| s.id).collect();
        for i in 0..ids.len() {
            for j in (i + 1)..ids.len() {
                assert_ne!(ids[i], ids[j], "duplicate ship id");
            }
        }
    }

    #[test]
    fn new_state_is_in_progress() {
        let state = default_state();
        assert_eq!(state.phase, MatchPhase::InProgress);
        assert!(!state.is_match_over());
    }

    #[test]
    fn new_state_turn_is_zero() {
        let state = default_state();
        assert_eq!(state.turn, TurnNumber(0));
    }

    #[test]
    fn is_match_over_for_won() {
        let mut state = default_state();
        state.phase = MatchPhase::Won {
            winner: PlayerId(0),
        };
        assert!(state.is_match_over());
    }

    #[test]
    fn is_match_over_for_draw() {
        let mut state = default_state();
        state.phase = MatchPhase::Draw;
        assert!(state.is_match_over());
    }

    #[test]
    fn living_ships_excludes_dead() {
        let mut state = default_state();
        state.ships[0].hp = 0.0;
        state.ships[2].hp = -5.0;
        assert_eq!(state.living_ships().count(), 4);
    }

    #[test]
    fn ships_for_player_excludes_dead() {
        let mut state = default_state();
        state.ships[0].hp = 0.0; // P0's first ship
        assert_eq!(state.ships_for_player(PlayerId(0)).count(), 2);
        assert_eq!(state.ships_for_player(PlayerId(1)).count(), 3);
    }

    #[test]
    fn json_roundtrip() {
        let state = default_state();
        let json = serde_json::to_string(&state).unwrap();
        let back: GameState = serde_json::from_str(&json).unwrap();
        assert_eq!(state, back);
    }

    #[test]
    fn bincode_roundtrip() {
        let state = default_state();
        let bytes = bincode::serde::encode_to_vec(&state, bincode::config::standard()).unwrap();
        let (back, _len): (GameState, usize) =
            bincode::serde::decode_from_slice(&bytes, bincode::config::standard()).unwrap();
        assert_eq!(state, back);
    }

    #[test]
    fn custom_config_ship_count() {
        let config = GameConfig {
            ships_per_player: 5,
            ..GameConfig::default()
        };
        let state = GameState::new(config);
        assert_eq!(state.ships.len(), 10);
        assert_eq!(state.ships_for_player(PlayerId(0)).count(), 5);
        assert_eq!(state.ships_for_player(PlayerId(1)).count(), 5);
    }
}
