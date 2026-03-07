use std::collections::HashMap;
use std::sync::Mutex;

use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;

use chevron_core::{GameState, PlayerActions, PlayerId, ShipAction};

use crate::ai::AiPlayer;

pub struct RandomAi {
    rng: Mutex<ChaCha8Rng>,
}

impl RandomAi {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Mutex::new(ChaCha8Rng::seed_from_u64(seed)),
        }
    }
}

impl AiPlayer for RandomAi {
    fn name(&self) -> &str {
        "random"
    }

    fn choose_actions(&self, state: &GameState, player: PlayerId) -> PlayerActions {
        let mut rng = self.rng.lock().expect("RandomAi rng lock poisoned");
        let max_force = state.config.max_force;
        let mut actions = HashMap::new();

        for ship in state.ships_for_player(player) {
            let angle: f32 = rng.random::<f32>() * std::f32::consts::TAU;
            let force: f32 = rng.random::<f32>() * max_force;
            actions.insert(
                ship.id,
                ShipAction::Thrust {
                    direction: angle,
                    force,
                },
            );
        }

        PlayerActions {
            player_id: player,
            actions,
        }
    }
}
