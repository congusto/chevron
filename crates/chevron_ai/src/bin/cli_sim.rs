use std::collections::HashMap;
use std::io::{self, BufRead, Write};

use clap::Parser;
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;

use chevron_ai::RandomAi;
use chevron_ai::ai::AiPlayer;
use chevron_core::{
    GameConfig, GameState, PlayerId, ResolvedEvent, ShipAction, ShipId, resolve_turn,
};

#[derive(Parser)]
#[command(name = "cli_sim", about = "Interactive REPL for Chevron matches")]
struct Cli {
    #[arg(long)]
    seed: Option<u64>,
}

fn print_state(state: &GameState) {
    println!("\n=== Turn {} ===", state.turn.0);
    for ship in &state.ships {
        let alive = if ship.hp > 0.0 { "" } else { " [DEAD]" };
        println!(
            "  Ship P{}-{}: pos ({:.0},{:.0}) heading {:.1}deg HP {:.1}{alive}",
            ship.owner.0,
            ship.id.0,
            ship.position.x,
            ship.position.y,
            ship.heading.to_degrees(),
            ship.hp,
        );
    }
    println!();
}

fn print_events(result: &chevron_core::TurnResult, state_before: &GameState) {
    println!("Turn {} (seed: {}):", result.turn.0, result.seed);
    for event in &result.events {
        match event {
            ResolvedEvent::ShipMoved {
                ship_id,
                from,
                to,
                scatter_offset,
            } => {
                let owner = state_before
                    .ships
                    .iter()
                    .find(|s| s.id == *ship_id)
                    .map(|s| s.owner.0)
                    .unwrap_or(255);
                println!(
                    "  Ship P{owner}-{}: moved ({:.0},{:.0}) -> ({:.0},{:.0}), scatter ({:.0},{:.0})",
                    ship_id.0, from.x, from.y, to.x, to.y, scatter_offset.x, scatter_offset.y,
                );
            }
            ResolvedEvent::ShipHeld { ship_id } => {
                let owner = state_before
                    .ships
                    .iter()
                    .find(|s| s.id == *ship_id)
                    .map(|s| s.owner.0)
                    .unwrap_or(255);
                let pos = state_before
                    .ships
                    .iter()
                    .find(|s| s.id == *ship_id)
                    .map(|s| s.position)
                    .unwrap_or_default();
                println!(
                    "  Ship P{owner}-{}: hold at ({:.0},{:.0})",
                    ship_id.0, pos.x, pos.y
                );
            }
            ResolvedEvent::Collision {
                ship_a,
                ship_b,
                point,
                damage_to_a,
                damage_to_b,
                recoil_to_a,
                recoil_to_b,
            } => {
                let oa = state_before
                    .ships
                    .iter()
                    .find(|s| s.id == *ship_a)
                    .map(|s| s.owner.0)
                    .unwrap_or(255);
                let ob = state_before
                    .ships
                    .iter()
                    .find(|s| s.id == *ship_b)
                    .map(|s| s.owner.0)
                    .unwrap_or(255);
                println!(
                    "  COLLISION: P{oa}-{} <-> P{ob}-{} at ({:.0},{:.0})",
                    ship_a.0, ship_b.0, point.x, point.y,
                );
                println!(
                    "    P{oa}-{} takes {damage_to_a:.1} dmg, P{ob}-{} takes {damage_to_b:.1} dmg",
                    ship_a.0, ship_b.0,
                );
                println!(
                    "    Recoil: P{oa}-{} -> ({:.0},{:.0}), P{ob}-{} -> ({:.0},{:.0})",
                    ship_a.0, recoil_to_a.x, recoil_to_a.y, ship_b.0, recoil_to_b.x, recoil_to_b.y,
                );
            }
            ResolvedEvent::ShipDestroyed { ship_id, .. } => {
                let owner = state_before
                    .ships
                    .iter()
                    .find(|s| s.id == *ship_id)
                    .map(|s| s.owner.0)
                    .unwrap_or(255);
                println!("  Ship P{owner}-{} destroyed!", ship_id.0);
            }
        }
    }
}

fn prompt_actions(
    state: &GameState,
    player: PlayerId,
    random_ai: &RandomAi,
    stdin: &io::Stdin,
) -> HashMap<ShipId, ShipAction> {
    let mut actions = HashMap::new();
    let ai_actions = random_ai.choose_actions(state, player);

    for ship in state.ships_for_player(player) {
        loop {
            print!(
                "Ship P{}-{}: thrust <dir_deg> <force> | hold | ai > ",
                player.0, ship.id.0
            );
            io::stdout().flush().unwrap();

            let mut line = String::new();
            if stdin.lock().read_line(&mut line).unwrap() == 0 {
                println!("\nEOF received, exiting.");
                std::process::exit(0);
            }
            let line = line.trim();

            if line == "hold" {
                actions.insert(ship.id, ShipAction::Hold);
                break;
            } else if line == "ai" {
                if let Some(action) = ai_actions.actions.get(&ship.id) {
                    actions.insert(ship.id, action.clone());
                    match action {
                        ShipAction::Thrust { direction, force } => {
                            println!(
                                "  (AI chose: thrust {:.1}deg {:.1})",
                                direction.to_degrees(),
                                force
                            );
                        }
                        ShipAction::Hold => {
                            println!("  (AI chose: hold)");
                        }
                    }
                    break;
                } else {
                    actions.insert(ship.id, ShipAction::Hold);
                    break;
                }
            } else if line.starts_with("thrust ") {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() == 3 {
                    if let (Ok(dir_deg), Ok(force)) =
                        (parts[1].parse::<f32>(), parts[2].parse::<f32>())
                    {
                        actions.insert(
                            ship.id,
                            ShipAction::Thrust {
                                direction: dir_deg.to_radians(),
                                force,
                            },
                        );
                        break;
                    }
                }
                println!("  Invalid input. Try: thrust 45 80");
            } else {
                println!("  Invalid command. Try: thrust <dir_deg> <force> | hold | ai");
            }
        }
    }
    actions
}

fn main() {
    let cli = Cli::parse();
    let config = GameConfig::default();
    let mut state = GameState::new(config);

    let mut seed_rng: Option<ChaCha8Rng> = cli.seed.map(|s| ChaCha8Rng::seed_from_u64(s));

    let random_ai_0 = RandomAi::new(cli.seed.unwrap_or(0).wrapping_add(100));
    let random_ai_1 = RandomAi::new(cli.seed.unwrap_or(0).wrapping_add(200));

    let stdin = io::stdin();

    loop {
        print_state(&state);

        if state.is_match_over() {
            match &state.phase {
                chevron_core::MatchPhase::Won { winner } => {
                    println!("Player {} wins!", winner.0);
                }
                chevron_core::MatchPhase::Draw => {
                    println!("Match ended in a draw!");
                }
                _ => {}
            }
            break;
        }

        println!("--- Player 0 actions ---");
        let actions_0 = prompt_actions(&state, PlayerId(0), &random_ai_0, &stdin);

        println!("--- Player 1 actions ---");
        let actions_1 = prompt_actions(&state, PlayerId(1), &random_ai_1, &stdin);

        let turn_seed: u64 = match &mut seed_rng {
            Some(rng) => rng.random(),
            None => rand::rng().random(),
        };

        let pa_0 = chevron_core::PlayerActions {
            player_id: PlayerId(0),
            actions: actions_0,
        };
        let pa_1 = chevron_core::PlayerActions {
            player_id: PlayerId(1),
            actions: actions_1,
        };

        let state_before = state.clone();
        match resolve_turn(&state, &[pa_0, pa_1], turn_seed) {
            Ok(result) => {
                println!();
                print_events(&result, &state_before);
                state = result.new_state;

                println!("\nUpdated HP:");
                for ship in &state.ships {
                    if ship.hp > 0.0 {
                        println!("  P{}-{}: {:.1} HP", ship.owner.0, ship.id.0, ship.hp);
                    }
                }
            }
            Err(e) => {
                println!("Error resolving turn: {e}");
            }
        }
    }
}
