# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

**Chevron: Space Ram** — a simultaneous-turn tactical space combat game in Rust. See `docs/game_design.md` for mechanics, `docs/architecture.md` for tech stack decisions, and `docs/code_plan.md` for the phased implementation plan.

Phases 0–7 are complete. See `docs/code_plan.md` for Phase 8 (Cloud Run + Firestore persistence).

## Commands

```bash
cargo build --workspace
cargo test --workspace
cargo test -p chevron_core         # run only core logic tests
cargo test -p chevron_server -- --test-threads=1
cargo clippy --workspace
cargo fmt --all

cargo run -p chevron_server
cargo run -p chevron_client
cargo run -p chevron_ai --bin cli_sim             # interactive text REPL
cargo run -p chevron_ai --bin simulate -- --matches 1000 --ai1 greedy --ai2 random

# Web (Phase 7):
cd crates/chevron_client && trunk serve
```

## Workspace Layout

```
crates/
├── chevron_core/    # pure game logic — NO Bevy, no rendering (shared by all crates)
├── chevron_server/  # tokio + axum authority server
├── chevron_client/  # Bevy game client
└── chevron_ai/      # headless AI players and simulation harness
```

Dependency direction is strictly one-way: all crates depend on `chevron_core`; nothing depends on `chevron_client`; server and AI do not depend on each other.

## Development Loop

Follow **red-green TDD**:

1. Write a failing test that specifies the exact behaviour.
2. Implement the minimum code to make it pass.
3. Run `cargo clippy --workspace && cargo fmt --all`.
4. Commit.

Never batch up changes without an intermediate green state. For `chevron_core` in particular, every rule and edge case should have a test written before (or alongside) the implementation — not after. The simulation harness in `chevron_ai` lets you run thousands of matches as a higher-level sanity check.

## Rust Code Standards

- **No `unwrap()` in library code.** Use `thiserror` for typed errors and `?` for propagation. `unwrap()` is only acceptable in tests and `main()`.
- **All public `chevron_core` types derive `Serialize, Deserialize, Debug, Clone`.** The entire game state must be serializable for replays and AI self-play.
- **`chevron_core` must never import Bevy.** If you find yourself wanting to add Bevy as a dependency there, stop — the architecture depends on this boundary.
- Prefer explicit types over inference at API boundaries. Use newtypes (`PlayerId(u8)`, `ShipId(u16)`, `TurnNumber(u32)`) to prevent ID mix-ups.
- Use `glam::Vec2` for all 2D math (same lib Bevy uses internally, but standalone).
- Scatter sampling must be uniform over a circle: sample `angle` uniformly and `radius` as `sqrt(uniform) * scatter_radius` — not uniform over a square, not `uniform * scatter_radius`.

## Key API Facts (verified against actual code)

- **`PlayerActions`**: field is `player_id: PlayerId` (not `player`) and `actions: HashMap<ShipId, ShipAction>` (not `Vec`). The code_plan.md spec is wrong on both points.
- **`rand` 0.10**: use `rng.random::<f32>()` not `rng.gen::<f32>()`. `OsRng` for unseeded entropy: `rand::random::<u64>()`.
- **`bincode` 2.0**: use `bincode::serde::encode_to_vec(&val, bincode::config::standard())` and `bincode::serde::decode_from_slice::<T,_>(&bytes, config)` — not the 1.x `serialize`/`deserialize` functions.
- **glam version mismatch**: `chevron_core` uses `glam 0.32`; Bevy 0.18 bundles `glam 0.30`. They are incompatible types. Convert via `.x`/`.y` field access when crossing the boundary.
- **Bevy 0.18 events**: `EventWriter`/`EventReader` removed. Use `commands.trigger(MyEvent)` + `app.add_observer(handler)`.
- **bevy_egui 0.39 scheduling**: egui systems must run in `EguiPrimaryContextPass`, NOT `Update`. Non-egui systems (keyboard input, gizmos) stay in `Update`. Mixing these in one `add_systems` call requires splitting them across two calls.
- **`GreedyAi` arena safety**: cap thrust force so the intended destination stays within arena bounds. The resolver zeros out a ship's force when its position is arena-clamped, which silently removes all damage.
