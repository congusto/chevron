use clap::Parser;

use chevron_ai::ai::AiPlayer;
use chevron_ai::{GreedyAi, RandomAi, run_match};
use chevron_core::GameConfig;

#[derive(Parser)]
#[command(name = "simulate", about = "Run headless AI vs AI matches")]
struct Cli {
    #[arg(long)]
    matches: u32,
    #[arg(long)]
    ai1: String,
    #[arg(long)]
    ai2: String,
    #[arg(long)]
    seed: Option<u64>,
    #[arg(long, default_value_t = 200)]
    max_turns: u32,
}

fn make_ai(name: &str, seed: u64) -> Box<dyn AiPlayer> {
    match name {
        "random" => Box::new(RandomAi::new(seed)),
        "greedy" => Box::new(GreedyAi::new()),
        _ => {
            eprintln!("Unknown AI: {name}. Options: random, greedy");
            std::process::exit(1);
        }
    }
}

fn main() {
    let cli = Cli::parse();
    let config = GameConfig::default();
    let base_seed = cli.seed.unwrap_or_else(|| {
        use rand::RngExt;
        rand::rng().random::<u64>()
    });

    let mut wins = [0u32; 2];
    let mut draws = 0u32;
    let mut total_turns = 0u64;
    let mut total_damage = [0.0f64; 2];

    for i in 0..cli.matches {
        let match_seed = base_seed.wrapping_add(i as u64);
        let ai1 = make_ai(&cli.ai1, match_seed * 3);
        let ai2 = make_ai(&cli.ai2, match_seed * 3 + 1);
        let result = run_match(
            ai1.as_ref(),
            ai2.as_ref(),
            config.clone(),
            match_seed,
            cli.max_turns,
        );

        match result.winner {
            Some(p) if p.0 == 0 => wins[0] += 1,
            Some(_) => wins[1] += 1,
            None => draws += 1,
        }
        total_turns += result.turns as u64;
        total_damage[0] += result.total_damage[0] as f64;
        total_damage[1] += result.total_damage[1] as f64;
    }

    let n = cli.matches as f64;
    let avg_turns = total_turns as f64 / n;
    let avg_dmg_1 = total_damage[0] / n;
    let avg_dmg_2 = total_damage[1] / n;

    println!(
        "Results ({} matches, {} vs {}):",
        cli.matches, cli.ai1, cli.ai2
    );
    println!(
        "  {} wins:  {} ({:.1}%)",
        cli.ai1,
        wins[0],
        wins[0] as f64 / n * 100.0
    );
    println!(
        "  {} wins:  {} ({:.1}%)",
        cli.ai2,
        wins[1],
        wins[1] as f64 / n * 100.0
    );
    println!(
        "  Draws:         {} ({:.1}%)",
        draws,
        draws as f64 / n * 100.0
    );
    println!("  Avg turns:    {avg_turns:.1}");
    println!("  Avg damage dealt by ai1: {avg_dmg_1:.1}");
    println!("  Avg damage dealt by ai2: {avg_dmg_2:.1}");
}
