# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

**Chevron: Space Ram** — a simultaneous-turn tactical space combat game in Rust. See `docs/game_design.md` for mechanics, `docs/architecture.md` for tech stack decisions, and `docs/code_plan.md` for the phased implementation plan.

Phase 0 (workspace scaffold) and Phase 1 (`chevron_core` game logic) are complete. See `docs/code_plan.md` for remaining phases.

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
