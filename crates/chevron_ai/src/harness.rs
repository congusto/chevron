use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;

use chevron_core::{
    GameConfig, GameState, MatchPhase, PlayerId, ResolvedEvent, TurnResult, resolve_turn,
};

use crate::ai::AiPlayer;

pub struct MatchResult {
    pub winner: Option<PlayerId>,
    pub turns: u32,
    pub total_damage: [f32; 2],
    pub ships_destroyed: [u8; 2],
    pub event_log: Vec<TurnResult>,
}

pub fn run_match(
    ai_0: &dyn AiPlayer,
    ai_1: &dyn AiPlayer,
    config: GameConfig,
    match_seed: u64,
    max_turns: u32,
) -> MatchResult {
    let mut state = GameState::new(config);
    let mut rng = ChaCha8Rng::seed_from_u64(match_seed);
    let mut total_damage = [0.0f32; 2];
    let mut ships_destroyed = [0u8; 2];
    let mut event_log = Vec::new();
    let mut turns_played = 0u32;

    while !state.is_match_over() && turns_played < max_turns {
        let turn_seed: u64 = rng.random();
        let actions_0 = ai_0.choose_actions(&state, PlayerId(0));
        let actions_1 = ai_1.choose_actions(&state, PlayerId(1));

        // Build a lookup of ship owners before the turn resolves
        let owner_lookup: std::collections::HashMap<_, _> =
            state.ships.iter().map(|s| (s.id, s.owner)).collect();

        let result = resolve_turn(&state, &[actions_0, actions_1], turn_seed)
            .expect("resolve_turn failed in harness");

        for event in &result.events {
            match event {
                ResolvedEvent::Collision {
                    ship_a,
                    ship_b,
                    damage_to_a,
                    damage_to_b,
                    ..
                } => {
                    // damage_to_a is damage received by ship_a
                    // attribute it as damage dealt BY the opponent of ship_a
                    if let Some(owner_a) = owner_lookup.get(ship_a) {
                        if let Some(owner_b) = owner_lookup.get(ship_b) {
                            // damage_to_a was dealt by ship_b's owner
                            total_damage[owner_b.0 as usize] += damage_to_a;
                            // damage_to_b was dealt by ship_a's owner
                            total_damage[owner_a.0 as usize] += damage_to_b;
                        }
                    }
                }
                ResolvedEvent::ShipDestroyed { ship_id, .. } => {
                    if let Some(owner) = owner_lookup.get(ship_id) {
                        ships_destroyed[owner.0 as usize] += 1;
                    }
                }
                _ => {}
            }
        }

        state = result.new_state.clone();
        event_log.push(result);
        turns_played += 1;
    }

    let winner = match &state.phase {
        MatchPhase::Won { winner } => Some(*winner),
        MatchPhase::Draw => None,
        MatchPhase::InProgress => {
            // Timed out — winner is whoever has more total HP
            let hp_0: f32 = state.ships_for_player(PlayerId(0)).map(|s| s.hp).sum();
            let hp_1: f32 = state.ships_for_player(PlayerId(1)).map(|s| s.hp).sum();
            if hp_0 > hp_1 {
                Some(PlayerId(0))
            } else if hp_1 > hp_0 {
                Some(PlayerId(1))
            } else {
                None
            }
        }
    };

    MatchResult {
        winner,
        turns: turns_played,
        total_damage,
        ships_destroyed,
        event_log,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::greedy_ai::GreedyAi;
    use crate::random_ai::RandomAi;

    #[test]
    fn no_panics_random_vs_random() {
        let config = GameConfig::default();
        for seed in 0..1000u64 {
            let ai_0 = RandomAi::new(seed * 2);
            let ai_1 = RandomAi::new(seed * 2 + 1);
            let _result = run_match(&ai_0, &ai_1, config.clone(), seed, 200);
        }
    }

    #[test]
    fn greedy_beats_random() {
        let config = GameConfig::default();
        let mut greedy_wins = 0u32;
        for seed in 0..200u64 {
            let greedy = GreedyAi::new();
            let random = RandomAi::new(seed + 1000);
            let result = run_match(&greedy, &random, config.clone(), seed, 200);
            if result.winner == Some(PlayerId(0)) {
                greedy_wins += 1;
            }
        }
        let win_rate = greedy_wins as f64 / 200.0;
        assert!(
            win_rate > 0.60,
            "greedy win rate {:.1}% is not > 60%",
            win_rate * 100.0
        );
    }

    #[test]
    fn determinism() {
        let config = GameConfig::default();
        let seed = 42u64;

        let ai_0a = RandomAi::new(100);
        let ai_1a = RandomAi::new(200);
        let result_a = run_match(&ai_0a, &ai_1a, config.clone(), seed, 200);

        let ai_0b = RandomAi::new(100);
        let ai_1b = RandomAi::new(200);
        let result_b = run_match(&ai_0b, &ai_1b, config.clone(), seed, 200);

        assert_eq!(result_a.winner.map(|p| p.0), result_b.winner.map(|p| p.0));
        assert_eq!(result_a.turns, result_b.turns);
    }

    #[test]
    fn max_turns_ends_gracefully() {
        let config = GameConfig::default();
        let ai_0 = RandomAi::new(0);
        let ai_1 = RandomAi::new(1);
        let result = run_match(&ai_0, &ai_1, config, 999, 3);
        assert!(result.turns <= 3);
    }
}
