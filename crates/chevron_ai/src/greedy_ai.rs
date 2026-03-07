use std::collections::HashMap;

use chevron_core::{GameState, PlayerActions, PlayerId, ShipAction};

use crate::ai::AiPlayer;

pub struct GreedyAi;

impl GreedyAi {
    pub fn new() -> Self {
        Self
    }
}

impl AiPlayer for GreedyAi {
    fn name(&self) -> &str {
        "greedy"
    }

    fn choose_actions(&self, state: &GameState, player: PlayerId) -> PlayerActions {
        let max_force = state.config.max_force;
        let enemy_player = PlayerId(if player.0 == 0 { 1 } else { 0 });
        let enemies: Vec<_> = state.ships_for_player(enemy_player).collect();
        let my_ships: Vec<_> = state.ships_for_player(player).collect();
        let mut actions = HashMap::new();

        if enemies.is_empty() {
            for ship in &my_ships {
                actions.insert(ship.id, ShipAction::Hold);
            }
        } else {
            // Assign each ship to the nearest enemy, but spread targets when possible.
            for ship in &my_ships {
                let nearest = enemies
                    .iter()
                    .min_by(|a, b| {
                        let da = (a.position - ship.position).length();
                        let db = (b.position - ship.position).length();
                        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .expect("enemies is non-empty");
                let delta = nearest.position - ship.position;
                let direction = delta.to_angle();
                let distance = delta.length();
                // Use just enough force to reach the target, capped at max.
                let desired_force = distance / state.config.distance_per_force;
                let force = desired_force.min(max_force).max(1.0);
                actions.insert(ship.id, ShipAction::Thrust { direction, force });
            }
        }

        PlayerActions {
            player_id: player,
            actions,
        }
    }
}
