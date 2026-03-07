# Phased Code Plan — Chevron: Space Ram

This plan is designed for an async coding agent to follow phase by phase. Each phase produces a **working, interactable artifact** — something a human can touch, run, and feel. Later phases build on earlier ones without rewriting core architecture.

**Critical architectural constraint repeated throughout**: `chevron_core` has **ZERO Bevy dependency**. It is a pure Rust library of plain structs and functions. It does not use Bevy's ECS, Bevy's math types, or any Bevy crate. The Bevy ECS lives only in the client crate, which wraps `chevron_core` types as Bevy components and resources.

---

## Phase 0 — Workspace Scaffold

**Goal**: Set up the Cargo workspace with all four crates, CI-ready, compiling with no logic yet.

### Tasks

1. Create workspace `Cargo.toml` at the repo root with members: `crates/chevron_core`, `crates/chevron_server`, `crates/chevron_client`, `crates/chevron_ai`.

2. Create `chevron_core/Cargo.toml` with dependencies:
   - `serde` (with `derive` feature), `serde_json`, `bincode`
   - `rand`, `rand_chacha`
   - `glam` (with `serde` feature) — standalone math lib, NOT pulled from Bevy
   - `thiserror`
   - **No Bevy dependency. Enforce this with a comment at the top of `Cargo.toml`:**
     ```toml
     # ARCHITECTURAL CONSTRAINT: This crate must NEVER depend on Bevy.
     # It is a pure logic library shared by server, client, and AI.
     ```

3. Create `chevron_server/Cargo.toml` with dependencies: `chevron_core` (path), `tokio` (full features), `axum`, `tokio-tungstenite`, `uuid` (v4 feature), `tracing`, `tracing-subscriber`, `serde`, `serde_json`.

4. Create `chevron_client/Cargo.toml` with dependencies: `chevron_core` (path), `bevy`, `bevy_egui`, `serde`, `serde_json`, `bincode`. Add conditional dependency: `ewebsock` for `target_arch = "wasm32"`, `tokio-tungstenite` otherwise.

5. Create `chevron_ai/Cargo.toml` with dependencies: `chevron_core` (path), `rand`, `rand_chacha`.

6. Each crate gets a minimal `lib.rs` (or `main.rs` for server/client) that compiles. Client and server have `fn main() {}` stubs. The `chevron_ai` crate also gets a `bin/simulate.rs` stub and a `bin/cli_sim.rs` stub.

7. Add a root `justfile` with commands:
   ```just
   build:
       cargo build --workspace
   test:
       cargo test --workspace
   clippy:
       cargo clippy --workspace -- -D warnings
   fmt:
       cargo fmt --all
   check:
       cargo fmt --all -- --check && cargo clippy --workspace -- -D warnings && cargo test --workspace
   run-server:
       cargo run -p chevron_server
   run-client:
       cargo run -p chevron_client
   run-cli:
       cargo run -p chevron_ai --bin cli_sim
   simulate *ARGS:
       cargo run -p chevron_ai --bin simulate -- {{ARGS}}
   build-wasm:
       cd crates/chevron_client && trunk build --release
   deploy-server:
       cargo build -p chevron_server --release --target x86_64-unknown-linux-gnu
       gcloud compute scp target/x86_64-unknown-linux-gnu/release/chevron_server chevron-server:~/
       gcloud compute ssh chevron-server -- 'pkill chevron_server; nohup ./chevron_server --port 8080 > server.log 2>&1 &'
   deploy-client: build-wasm
       git worktree add /tmp/chevron-pages gh-pages
       rm -rf /tmp/chevron-pages/*
       cp -r crates/chevron_client/dist/* /tmp/chevron-pages/
       cd /tmp/chevron-pages && git add -A && git commit -m "deploy" && git push
       git worktree remove /tmp/chevron-pages
   ```

8. Verify `cargo build --workspace` and `cargo test --workspace` pass.

### Artifact

A compiling workspace with four empty crates, a task runner, and `just check` passing green.

### Verification

```bash
just check
```

---

## Phase 1 — Core Types, Resolution Engine & CLI REPL

**Goal**: Build the complete pure game logic in `chevron_core` — data model, serialization, turn resolution, and all supporting math — then prove it works with a playable CLI tool. This is the most important phase. Everything else is plumbing around this.

### Design Decisions (for the agent to internalise)

**No persistent velocity.** Ships are stationary between turns. Each turn is a fresh thrust decision. There is no momentum, no drift. This keeps the mental model clean for a simultaneous-turn game. If you find yourself adding a `Velocity` component, stop — it's wrong.

**Serialization strategy:**
- **Wire format**: `bincode` over WebSocket binary frames (compact, fast)
- **Debug/replay format**: `serde_json` for human-readable match logs and the CLI REPL
- **API format**: JSON over HTTP for lobby REST endpoints
- Every public type derives `Serialize, Deserialize, Debug, Clone, PartialEq`. No exceptions.

**Force decay function**: inverse square root: `remaining = initial_force / sqrt(1.0 + distance_traveled * decay_rate)`. This asymptotically approaches zero but never reaches it — no clamping needed, no negative force edge cases. Implement it behind a trait/function pointer so alternative curves can be swapped in later for balance testing, but the default is inverse sqrt.

### Tasks

#### 1A — Data Model

1. **`types.rs`** — Foundational newtypes:
   ```rust
   #[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
   pub struct PlayerId(pub u8);

   #[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
   pub struct ShipId(pub u16);

   #[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
   pub struct TurnNumber(pub u32);
   ```

2. **`config.rs`** — `GameConfig` with `Default` using starting values from `game_design.md`:
   ```rust
   #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
   pub struct GameConfig {
       pub max_force: f32,           // 100.0
       pub distance_per_force: f32,  // 5.0
       pub scatter_per_force: f32,   // 1.5
       pub decay_rate: f32,          // 0.01
       pub collision_radius: f32,    // 20.0
       pub damage_multiplier: f32,   // 1.0
       pub recoil_multiplier: f32,   // 30.0
       pub ship_starting_hp: f32,    // 100.0
       pub ships_per_player: u8,     // 3
       pub arena_width: f32,         // 1000.0
       pub arena_height: f32,        // 1000.0
   }
   ```

3. **`state.rs`** — Game state (plain Rust structs, NOT Bevy ECS components):
   ```rust
   #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
   pub struct Ship {
       pub id: ShipId,
       pub owner: PlayerId,
       pub position: Vec2,
       pub heading: f32,
       pub hp: f32,
   }

   #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
   pub struct GameState {
       pub config: GameConfig,
       pub turn: TurnNumber,
       pub ships: Vec<Ship>,
       pub phase: MatchPhase,
   }

   #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
   pub enum MatchPhase {
       WaitingForActions,
       Resolved,
       MatchOver { winner: Option<PlayerId> },
   }
   ```
   Implement `GameState::new(config: GameConfig) -> GameState` — factory that places ships in starting positions (evenly spaced along each player's edge).

4. **`action.rs`** — Player actions:
   ```rust
   #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
   pub enum ShipAction {
       Thrust { direction: f32, force: f32 },
       Hold,
   }

   #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
   pub struct PlayerActions {
       pub player: PlayerId,
       pub actions: Vec<(ShipId, ShipAction)>,
   }
   ```

5. **`event.rs`** — Resolved events and turn result:
   ```rust
   #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
   pub enum ResolvedEvent {
       ShipMoved {
           ship: ShipId,
           from: Vec2,
           to: Vec2,
           intended_target: Vec2,
           remaining_force_at_dest: f32,
       },
       Collision {
           ship_a: ShipId,
           ship_b: ShipId,
           point: Vec2,
           alignment_a: f32,        // 0.0 (glancing) to 1.0 (head-on) for ship A's attack angle
           alignment_b: f32,        // same for ship B
           damage_to_a: f32,        // after alignment modifier
           damage_to_b: f32,        // after alignment modifier
           recoil_a: Vec2,          // final position of ship A after recoil
           recoil_b: Vec2,          // final position of ship B after recoil
       },
       ShipDestroyed { ship: ShipId },
       ShipHeld { ship: ShipId },
   }

   #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
   pub struct TurnResult {
       pub turn: TurnNumber,
       pub seed: u64,
       pub events: Vec<ResolvedEvent>,
       pub new_state: GameState,
   }
   ```

6. **`protocol.rs`** — Network messages (defined now, used later):
   ```rust
   #[derive(Serialize, Deserialize, Debug, Clone)]
   pub enum ClientMessage {
       JoinLobby { player_name: String },
       SubmitActions(PlayerActions),
       LeaveMatch,
   }

   #[derive(Serialize, Deserialize, Debug, Clone)]
   pub enum ServerMessage {
       LobbyJoined { player_id: PlayerId, match_id: String },
       MatchStarted { initial_state: GameState },
       TurnResult(TurnResult),
       MatchOver { winner: Option<PlayerId> },
       Error { message: String },
       WaitingForOpponent,
   }
   ```

7. **`lib.rs`** — Re-export all modules publicly.

8. **Serialization round-trip tests**: For every type, create an instance, serialize to JSON, deserialize back, assert equality. Repeat with bincode. This validates the data model is clean before any logic exists.

#### 1B — Turn Resolution Engine

9. **`math.rs`** — Isolated math functions, each independently testable:
   ```rust
   /// Compute remaining force after travelling `distance` from initial `force`.
   /// Uses inverse sqrt decay: force / sqrt(1 + distance * decay_rate)
   pub fn remaining_force(force: f32, distance: f32, decay_rate: f32) -> f32

   /// Sample a scatter offset for a given force. Returns a Vec2 offset
   /// uniformly distributed within a circle of radius `force * scatter_per_force`.
   pub fn sample_scatter(force: f32, scatter_per_force: f32, rng: &mut impl Rng) -> Vec2

   /// Compute the closest point of approach between two line segments.
   /// Returns (t_a, t_b, distance) where t values are parametric [0,1].
   pub fn closest_approach_segments(
       a_start: Vec2, a_end: Vec2,
       b_start: Vec2, b_end: Vec2,
   ) -> (f32, f32, f32)

   /// Compute the alignment factor for a collision. Returns 0.0 (glancing/parallel)
   /// to 1.0 (direct head-on ram). Based on the dot product of the attacker's
   /// movement direction and the direction toward the target at the collision point.
   /// alignment = max(0.0, dot(normalize(end - start), normalize(target_pos - self_pos)))
   pub fn collision_alignment(
       attacker_start: Vec2, attacker_end: Vec2,
       attacker_collision_point: Vec2, target_collision_point: Vec2,
   ) -> f32

   /// Compute recoil positions for two colliding ships.
   /// Each ship is pushed away from the collision point proportional to the
   /// opposing ship's remaining force. Returns (new_pos_a, new_pos_b).
   /// recoil_distance = (opponent_force / (self_force + opponent_force + EPSILON)) * recoil_multiplier
   /// Recoil positions are clamped to arena bounds.
   pub fn compute_recoil(
       a_pos: Vec2, b_pos: Vec2,
       a_remaining_force: f32, b_remaining_force: f32,
       recoil_multiplier: f32,
       arena_width: f32, arena_height: f32,
   ) -> (Vec2, Vec2)

   /// Clamp a position to arena bounds.
   pub fn clamp_to_arena(pos: Vec2, width: f32, height: f32) -> Vec2
   ```

10. **`resolve.rs`** — The main resolution function:
    ```rust
    pub fn resolve_turn(
        state: &GameState,
        actions: &[PlayerActions],
        seed: u64,
    ) -> Result<TurnResult, GameError>
    ```
    Implementation steps within this function:
    - **Validate actions**: every living ship has exactly one action, force clamped to `[0, max_force]`, ships exist and belong to the claiming player.
    - **Compute intended destinations**: for each `Thrust`, `intended = position + direction_vec * force * distance_per_force`.
    - **Apply scatter**: seed `ChaCha8Rng` with `seed`, call `sample_scatter()` for each thrusting ship in a deterministic order (sorted by ShipId).
    - **Clamp to arena bounds**.
    - **Detect collisions** (all-pairs): use `closest_approach_segments()` between all ship movement segments. For `Hold` ships, the segment is zero-length (point). If distance < `collision_radius`, record the collision and the parametric `t` value for each ship. If a ship has multiple collisions, keep only the earliest (smallest `t`).
    - **Compute damage**: for each collision:
      1. Compute each ship's `remaining_force()` at the collision point.
      2. Compute `collision_alignment()` for each ship — how head-on their approach angle is (0.0 = glancing, 1.0 = direct ram).
      3. `damage_to_a = b_remaining * b_alignment * damage_multiplier` and vice versa. Holding ships have 0 remaining force and 0 alignment.
    - **Compute recoil**: for each collision, call `compute_recoil()` to determine where both ships end up after bouncing apart. Ships are pushed away from the collision point proportional to the opponent's force relative to total force. Recoil positions clamped to arena bounds.
    - **Apply damage**: subtract from HP. If HP ≤ 0, mark destroyed.
    - **Update positions**: non-colliding ships move to scattered destination. Colliding ships move to their **recoil positions** (not the collision point).
    - **Update headings**: for thrusting ships, set heading to thrust direction.
    - **Remove destroyed ships**.
    - **Check win condition**: one player has ships → they win. No players → draw. Both → continue.
    - **Build `TurnResult`** with events in order: held, moved, collisions, destructions.

11. **`error.rs`** — `GameError` enum using `thiserror`:
    ```rust
    #[derive(Debug, thiserror::Error)]
    pub enum GameError {
        #[error("missing action for ship {0:?}")]
        MissingAction(ShipId),
        #[error("ship {0:?} does not exist")]
        InvalidShip(ShipId),
        #[error("ship {0:?} does not belong to player {1:?}")]
        WrongOwner(ShipId, PlayerId),
        #[error("match is already over")]
        MatchOver,
    }
    ```

#### 1C — Testing (Heavy Unit Test Focus)

This is the testing pyramid base. Be thorough.

12. **Math function tests** (`tests/math_tests.rs`):
    - `remaining_force(100.0, 0.0, 0.01)` == 100.0 (no travel, no decay)
    - `remaining_force(100.0, 100.0, 0.01)` ≈ 70.7 (verify against hand calculation)
    - `remaining_force(100.0, 10000.0, 0.01)` is small but positive (never zero, never negative)
    - `remaining_force(0.0, anything, anything)` == 0.0
    - `sample_scatter` with force=0 returns Vec2::ZERO
    - `sample_scatter` statistical test: run 10000 samples, verify all fall within expected radius, verify rough circular distribution (no square bias)
    - `closest_approach_segments` with parallel non-intersecting segments → distance > 0
    - `closest_approach_segments` with crossing segments → distance ≈ 0, t values at intersection
    - `closest_approach_segments` with one zero-length segment (holding ship) → correct distance to point
    - `clamp_to_arena` at boundaries and corners
    - `collision_alignment` with head-on approach (ships moving directly at each other) → ≈ 1.0
    - `collision_alignment` with perpendicular paths → ≈ 0.0
    - `collision_alignment` with 45° approach → ≈ 0.7
    - `collision_alignment` with holding ship (zero-length segment) → 0.0
    - `compute_recoil` with equal forces → both ships pushed apart equally
    - `compute_recoil` with one holding ship (0 force) → holding ship pushed maximally, rammer barely moves
    - `compute_recoil` clamps to arena bounds

13. **Resolution tests** (`tests/resolve_tests.rs`):
    - **Determinism**: same inputs + same seed = identical output. Run twice, `assert_eq!`.
    - **No collision**: two ships thrust in opposite directions. Verify final positions are near expected (with known seed and scatter).
    - **Head-on collision**: two ships thrust directly at each other. Both take high damage (alignment ≈ 1.0). Both recoil backward.
    - **Glancing collision**: two ships cross paths at a steep angle. Both take reduced damage (alignment < 0.5). Recoil pushes them apart laterally.
    - **Ram a holding ship**: rammer deals damage proportional to remaining force × alignment. Holder deals 0 damage but takes damage. Holder is pushed far by recoil; rammer barely moves.
    - **Recoil positioning**: after a collision, verify both ships end up at their recoil positions (not the collision point). Verify recoil is clamped to arena bounds.
    - **Near miss**: ships pass within `collision_radius`. Collision detected.
    - **Clean miss**: ships pass far apart. No collision.
    - **Arena boundary**: ship thrusts off edge. Position clamped, remaining force at destination is correct.
    - **Ship destruction**: reduce HP to 0. Ship removed, `ShipDestroyed` event emitted.
    - **Win condition**: destroy all of one player's ships. `MatchPhase::MatchOver` with correct winner.
    - **Mutual destruction (draw)**: both players' last ships destroy each other simultaneously. `winner: None`.
    - **Multi-collision priority**: ship A could collide with both B and C. Only earliest collision resolves.
    - **Full match integration test**: play 10+ turns with hardcoded actions until a win or draw. Verify no panics, final state is valid.

14. **Serialization integration tests**: create a `TurnResult`, serialize to JSON, print it, verify it's human-readable and round-trips cleanly. Same with bincode.

#### 1D — CLI REPL (Phase Artifact)

15. **`chevron_ai/src/bin/cli_sim.rs`** — Interactive CLI simulator:
    - On launch, create a `GameState::new(GameConfig::default())`.
    - Print the arena state as text: ship positions, HP, headings.
    - Prompt the user to enter actions for Player 1's ships (direction in degrees, force as a number). Accept "hold" as shorthand.
    - Prompt for Player 2's ships (or type "ai" to let a random AI choose for Player 2).
    - Generate a seed (from system RNG), resolve the turn, print the full event log:
      ```
      Turn 3 (seed: 8827364519):
        Ship P1-0: moved (100, 200) → (340, 180), scatter offset (12, -8), remaining force: 63.2
        Ship P1-1: hold at (500, 500)
        Ship P2-0: moved (800, 200) → (520, 210), remaining force: 41.7
        COLLISION: P1-0 ↔ P2-0 at (430, 195)
          P1-0 alignment: 0.94 (near head-on), P2-0 alignment: 0.87
          P1-0 takes 36.3 dmg (41.7 × 0.87), P2-0 takes 59.4 dmg (63.2 × 0.94)
          Recoil: P1-0 → (412, 188), P2-0 → (448, 202)
        Ship P2-0 HP: 100.0 → 40.6
        Ship P1-0 HP: 100.0 → 63.7
      ```
    - Print the updated state and loop.
    - On match end, print the winner and exit.
    - Accept `--seed <N>` flag for reproducible matches.

### Artifact

**A playable CLI REPL.** You run `just run-cli`, enter coordinates and forces, and watch the game logic play out in text. You can feel the scatter, see collisions resolve, and verify the math intuitively before any rendering exists.

### Verification

```bash
just check
just run-cli
# Play a match via text input, verify output is sensible
# Run with fixed seed, replay same inputs, verify identical output
```

---

## Phase 2 — AI Players & Simulation Harness

**Goal**: Build AI opponents and a headless simulation harness. Stress-test the core logic with thousands of matches. This phase exists before any UI because AI self-play is your most powerful testing and balance tool.

### Tasks

1. **`chevron_ai/src/trait.rs`** — The AI trait:
   ```rust
   pub trait AiPlayer: Send + Sync {
       fn name(&self) -> &str;
       fn choose_actions(&self, state: &GameState, player: PlayerId) -> PlayerActions;
   }
   ```
   Note: AI does not receive the game's RNG — it can use internal randomness (its own RNG) for decision-making, but the game seed is separate and authoritative.

2. **`chevron_ai/src/random_ai.rs`** — `RandomAi`:
   - For each living ship, pick a random direction (0..2π) and random force (0..max_force).
   - Uses its own `ChaCha8Rng` seeded at construction.

3. **`chevron_ai/src/greedy_ai.rs`** — `GreedyAi`:
   - For each ship, find the nearest enemy ship.
   - Thrust directly toward it at maximum force.
   - Simple, aggressive, deterministic (no internal RNG needed).

4. **`chevron_ai/src/harness.rs`** — Match simulation harness:
   ```rust
   pub struct MatchResult {
       pub winner: Option<PlayerId>,
       pub turns: u32,
       pub total_damage: [f32; 2],    // damage dealt by each player
       pub ships_destroyed: [u8; 2],  // ships destroyed by each player
       pub event_log: Vec<TurnResult>, // full replay
   }

   pub fn run_match(
       ai_1: &dyn AiPlayer,
       ai_2: &dyn AiPlayer,
       config: GameConfig,
       match_seed: u64,
       max_turns: u32,
   ) -> MatchResult
   ```
   Runs a complete match headless: generate AI actions, generate turn seeds from a match-level RNG seeded by `match_seed`, call `resolve_turn()`, repeat until match ends or `max_turns` reached.

5. **`chevron_ai/src/bin/simulate.rs`** — CLI simulation runner:
   ```
   Usage: simulate --matches 1000 --ai1 greedy --ai2 random [--config path/to/config.json]
   ```
   Runs N matches, prints:
   ```
   Results (1000 matches, greedy vs random):
     Greedy wins:  782 (78.2%)
     Random wins:  194 (19.4%)
     Draws:         24 (2.4%)
     Avg turns:    8.3
     Avg damage (greedy): 187.4
     Avg damage (random):  96.1
   ```
   Accepts optional `--config` flag to load a `GameConfig` from JSON for balance experimentation.

### Tests

- **No panics**: run 10,000 Random-vs-Random matches. Zero panics. This is a fuzz test for the core logic.
- **Greedy beats Random**: 1000 matches, verify Greedy win rate is significantly above 50% (e.g., >65%).
- **Determinism**: run a match with fixed `match_seed`, record result. Run again with same seed, assert identical `MatchResult`.
- **Max turns**: verify that if `max_turns` is reached, the match ends gracefully (draw or winner by remaining HP — define the rule and implement it).

### Artifact

**A headless simulation CLI.** Run `just simulate --matches 1000 --ai1 greedy --ai2 random` and get a statistical summary. Use this to tune `GameConfig` values — if Greedy wins 99% of the time, scatter is too low. If Random wins 50%, the game is too chaotic.

### Verification

```bash
just check
just simulate --matches 1000 --ai1 greedy --ai2 random
just simulate --matches 1000 --ai1 random --ai2 random
# Verify stats are reasonable, no panics, Greedy > Random
```

---

## Phase 3 — Bevy Client: Rendering & Hotseat Play

**Goal**: Hook up Bevy rendering to visualise the game, build input handling, and deliver a playable hotseat (two players, one screen) experience. No networking, no AI opponent yet in the client — just two humans taking turns.

### Architecture Note for the Agent

The Bevy client wraps `chevron_core` types — it does NOT duplicate them. The pattern is:

```rust
// In chevron_client — a Bevy Resource wrapping the core state
#[derive(Resource)]
struct CoreGameState(chevron_core::GameState);

// Ship visuals are Bevy entities that REFERENCE core Ship data by ShipId.
// The core state is the source of truth. Bevy entities are the visual layer.
#[derive(Component)]
struct ShipVisual {
    ship_id: chevron_core::ShipId,
}
```

The core `GameState` is a Bevy `Resource`. Bevy systems read from it to sync visuals. Input systems write player actions, then call `resolve_turn()` from `chevron_core`, then update the resource. The Bevy ECS is the **presentation layer**, not the game logic layer.

### Tasks

1. **`main.rs`** — Bevy app setup:
   - Window title "Chevron: Space Ram", reasonable default resolution (1280×720).
   - App states: `AppState::Menu`, `AppState::Planning`, `AppState::Resolving`, `AppState::GameOver`.
   - 2D orthographic camera centered on the arena.
   - Background colour: dark space-like colour.

2. **`plugins/arena.rs`** — Arena rendering plugin:
   - Draw arena boundary as a rectangle outline.
   - Subtle dot grid for spatial reference (one dot every 100 units).
   - Scale camera to fit the full arena with some margin.

3. **`plugins/ships.rs`** — Ship rendering plugin:
   - On state change to `Planning`, sync Bevy entities to the `CoreGameState`:
     - Spawn a chevron-shaped mesh for each ship (construct from a `Triangle` or 3-vertex `Mesh`). The chevron should be an arrow/V shape pointing in the heading direction.
     - Colour by player (e.g., blue vs red).
     - Rotate sprite to match heading.
     - Small HP bar above each ship (coloured rectangle, scales with HP percentage).
   - On state change to `Resolving`, animate ships in sequence:
     - **Movement phase** (~0.5s): Lerp position from start to collision point (or final destination if no collision).
     - **Impact phase** (~0.2s): Flash effect at collision points. Show a brief alignment indicator (e.g., brighter flash for head-on hits).
     - **Recoil phase** (~0.3s): Lerp colliding ships from collision point to their recoil positions.
     - **Destruction phase**: Fade-out and despawn destroyed ships with explosion effect.

4. **`plugins/input.rs`** — Fling input plugin:
   - In `Planning` state, the current player issues orders via click-and-drag:
     - **Click and hold** on a ship to select it and begin the fling gesture.
     - **Drag** away from the ship. The drag vector defines both direction (angle from ship to cursor) and force (drag distance mapped to 0..MAX_FORCE, capped).
     - **While dragging**, display real-time visual feedback:
       - A **direction line** from the ship to the cursor.
       - An **intended destination marker** (crosshair/dot) at the projected landing point.
       - A **scatter circle**: translucent circle at the destination whose radius = `force * SCATTER_PER_FORCE`. This is the key feedback element — it grows as the player drags further, making the uncertainty tradeoff visceral and immediate.
       - A **force indicator** near the cursor showing current force value. The direction line colour shifts from green (low force, precise) through yellow to red (high force, wild).
     - **Release** to commit the order for that ship.
     - **Right-click** or press **H** on a selected ship to set "Hold".
     - **Click a ship with an existing order** to re-issue (overwrite the previous fling).
     - When all ships have orders, show "Confirm" button (or press Enter).
   - After P1 confirms, the screen shows "Player 2's turn" and P2 issues orders the same way (P1's orders are hidden).
   - Hotseat mode: both players use the same screen, taking turns. Simple and honest.

5. **`plugins/turn_manager.rs`** — Turn orchestration:
   - Collect `PlayerActions` from both players.
   - Generate a local seed (from system RNG for hotseat mode).
   - Call `chevron_core::resolve_turn()`.
   - Update the `CoreGameState` resource.
   - Transition to `Resolving` state (triggers animation).
   - After animation completes, check for match end → `GameOver` or loop back to `Planning`.

6. **`plugins/hud.rs`** — Minimal HUD (bevy_egui):
   - Turn counter.
   - Ship status panel (list of ships with HP).
   - Current player indicator during planning.
   - "Confirm turn" button.

7. **`plugins/game_over.rs`** — Game over screen:
   - Winner announcement text.
   - "Play Again" button (resets state) and "Quit" button.

### Testing Focus: Integration Tests

- Verify that the fling gesture correctly maps drag distance and angle to `ShipAction::Thrust { direction, force }` — direction = angle from ship to release point, force = clamped drag distance / scale factor.
- Verify that after `resolve_turn()`, the `CoreGameState` resource contains the expected new state.
- Manual testing: launch, play a full hotseat match, verify animations look correct and game ends properly.

### Artifact

**A local hotseat game.** Two humans share a screen. Player 1 drags to aim and set force for each ship, confirms. Player 2 does the same. Hit resolve and watch the chevrons fly, collide, and explode. Play until someone wins.

### Verification

```bash
just run-client
# Play a full hotseat match between two humans on one screen
```

---

## Phase 4 — Multiplayer Server

**Goal**: Build the lightweight authoritative server that hosts lobbies and relays game turns. The server is a trusted third party — it generates RNG seeds after actions are locked in, preventing client-side manipulation.

### Architecture Note

The server uses a **client-server model with an authoritative server**, not peer-to-peer. This is a deliberate choice because RNG integrity matters for this game (the scatter mechanic means manipulating the seed gives a real advantage). The server:

1. Collects actions from both players
2. Generates the turn seed (from `OsRng`) AFTER both players have submitted
3. Calls `resolve_turn()` from `chevron_core` (the server links the same logic crate)
4. Broadcasts the `TurnResult` to both players

The server is the single source of truth. Clients can run local prediction but must accept the server's authoritative state.

### Tasks

1. **`lobby.rs`** — Lobby management:
   - In-memory lobby: players connect via WebSocket, send `JoinLobby`, get assigned a `PlayerId`.
   - When two players are in the lobby, a match starts automatically.
   - Send `MatchStarted { initial_state }` to both players.
   - State machine: `Waiting → InMatch → Complete`.

2. **`match_runner.rs`** — Server-side match coordination:
   - Hold the authoritative `GameState` for each active match.
   - Receive `SubmitActions` from both players.
   - When both have submitted: generate turn seed from `OsRng`, call `resolve_turn()`, send `TurnResult` to both.
   - Detect match end, send `MatchOver`.
   - **Timeout handling**: if a player doesn't submit within 60 seconds (configurable), auto-submit `Hold` for all their ships. Broadcast a warning message. This prevents stuck matches.

3. **`network.rs`** — WebSocket handler:
   - Accept WebSocket upgrade at `GET /ws`.
   - Deserialize incoming `ClientMessage` (bincode).
   - Route to lobby or match runner.
   - Serialize and send `ServerMessage` (bincode).
   - Handle disconnections: if a player disconnects mid-match, their opponent wins by forfeit.

4. **`main.rs`** — Server entry point:
   - Axum router: `GET /health` (health check), `GET /ws` (WebSocket upgrade).
   - Configurable bind address and port (default `0.0.0.0:8080`).
   - Structured logging with `tracing`.
   - Accept `--config <path>` for custom `GameConfig` JSON.

### Tests

- **Integration test**: spin up server in-process, connect two mock WebSocket clients (using `tokio-tungstenite`), play a full match by submitting actions and receiving results. Verify the match completes with a valid winner.
- **Disconnection test**: one client disconnects mid-match. Verify the other receives `MatchOver` with a win.
- **Invalid action test**: submit actions for nonexistent ships. Verify `ServerMessage::Error` is returned.
- **Timeout test**: one client never submits. Verify `Hold` is auto-submitted after timeout and the match progresses.

### Deployment — GCP e2-micro (Always Free)

Deploy at the end of this phase so Phase 6 client work can test against the real server.

**Instance setup (one-time):**
```bash
# Create VM in a free-tier region (us-west1, us-central1, or us-east1 only)
gcloud compute instances create chevron-server \
  --machine-type=e2-micro \
  --zone=us-west1-b \
  --image-family=debian-12 \
  --image-project=debian-cloud \
  --tags=chevron-ws

# Open WebSocket port
gcloud compute firewall-rules create allow-chevron-ws \
  --allow=tcp:8080 \
  --target-tags=chevron-ws

# Get the external IP (share this with your friend)
gcloud compute instances describe chevron-server \
  --zone=us-west1-b \
  --format='get(networkInterfaces[0].accessConfigs[0].natIP)'
```

**Add a deploy task to the justfile:**
```just
deploy-server:
    cargo build -p chevron_server --release --target x86_64-unknown-linux-gnu
    gcloud compute scp target/x86_64-unknown-linux-gnu/release/chevron_server chevron-server:~/
    gcloud compute ssh chevron-server -- 'pkill chevron_server; nohup ./chevron_server --port 8080 > server.log 2>&1 &'
```

**Smoke test after deploy:**
```bash
# websocat lets you poke the WebSocket manually
websocat ws://<INSTANCE_IP>:8080/ws
```

### Artifact

**A runnable multiplayer server deployed to GCP.** Two WebSocket clients can connect to the live instance and play a full match.

### Verification

```bash
just run-server
# In another terminal, run integration tests:
cargo test -p chevron_server -- --test-threads=1
# Then deploy and verify the health endpoint responds:
just deploy-server
curl http://<INSTANCE_IP>:8080/health
```

---

## Phase 5 — AI in the Client (Single-Player PvE)

**Goal**: Wire the AI from Phase 2 into the Bevy client so a solo player can play against AI opponents. This also validates that the AI trait integrates cleanly with the game loop.

### Tasks

1. **`plugins/ai_opponent.rs`** — AI opponent plugin:
   - Add a `GameMode` resource: `Hotseat`, `VsAi { ai: Box<dyn AiPlayer> }`, `Online`.
   - In `VsAi` mode, after Player 1 confirms their orders, the AI immediately generates Player 2's actions (no second planning phase).
   - The AI's `choose_actions()` is called with the current `GameState` — it sees the same state the human sees, but does NOT see the human's orders for this turn (simultaneous play).

2. **Menu screen** — Add mode selection before match start:
   - "Hotseat (2 players)" → existing flow
   - "vs AI" → select difficulty (Random / Greedy) → start match
   - "Online" → greyed out / placeholder for Phase 6

3. **AI thinking delay** — Add a brief artificial delay (0.3-0.5s) before AI orders are submitted, so it doesn't feel instant. Show "AI is thinking..." text.

4. **AI difficulty display** — Show which AI the player is facing in the HUD.

### Tests

- Play a full match against GreedyAi via the Bevy client. Verify the AI submits valid actions every turn and the game resolves correctly.
- Play against RandomAi. Verify you can win consistently (sanity check that the game is playable and the AI isn't accidentally cheating).

### Artifact

**A single-player game against AI.** Launch, select "vs AI", choose difficulty, and play a full match against a competent (or chaotic) opponent.

### Verification

```bash
just run-client
# Select "vs AI", play a match, verify AI responds and game completes
```

---

## Phase 6 — Bevy Client: Networking & Online Play

**Goal**: Connect the Bevy client to the multiplayer server. Two players on different machines can play a match over the network.

### Tasks

1. **`plugins/network/mod.rs`** — Network manager plugin:
   - Establish WebSocket connection to server on match start.
   - Send `ClientMessage::SubmitActions` when the player confirms their turn.
   - Receive `ServerMessage` and update `CoreGameState` resource.
   - Handle connection errors, disconnections, and reconnection (best-effort).

2. **`plugins/network/native.rs`** — Native implementation:
   - Use `tokio-tungstenite` on a background `tokio` task.
   - Communicate with Bevy main thread via channels (`crossbeam-channel` or `std::sync::mpsc`).

3. **`plugins/network/wasm.rs`** — WASM implementation:
   - Use `ewebsock` for browser-compatible WebSocket.
   - Same channel-based communication pattern.

4. **Platform gate**: `#[cfg(target_arch = "wasm32")]` selects the WASM implementation, native otherwise.

5. **`plugins/lobby_ui.rs`** — Lobby screen (bevy_egui):
   - Server address input (default `ws://localhost:8080/ws`).
   - Player name input.
   - "Find Match" button → sends `JoinLobby`.
   - "Waiting for opponent..." indicator.
   - Transition to `Planning` state on `MatchStarted`.

6. **Online mode flow**:
   - In `GameMode::Online`, after the player confirms orders, send them to the server and show "Waiting for opponent..."
   - On receiving `TurnResult` from the server, update `CoreGameState` and transition to `Resolving`.
   - The server's state is authoritative — if the client's predicted state diverges, replace it with the server's `new_state`.

7. **Update menu** — Enable the "Online" option, connecting the lobby UI flow.

### Tests

- Start server, start two Bevy clients, join lobby, play a full networked match.
- Test with simulated latency (insert a 200ms delay in the WebSocket handler) — verify the game still works, just slower.

### Artifact

**Networked multiplayer.** Open the game on your machine, send the server address to a friend, and play a synchronised match over the internet.

### Verification

```bash
# Terminal 1:
just run-server
# Terminal 2:
just run-client
# Terminal 3 (or another machine):
just run-client
# Both join, play a networked match
```

---

## Phase 7 — Web Build & Polish

**Goal**: Get the game running in a web browser via WASM, and polish the overall experience.

### Tasks

1. **WASM build pipeline**:
   - Set up `trunk` with `crates/chevron_client/index.html`.
   - Verify compilation to `wasm32-unknown-unknown` and game runs in Chrome/Firefox.
   - Handle asset loading for WASM (embedded assets via `include_bytes!` or `bevy_embedded_assets`).
   - `Trunk.toml` with asset directory mapping and optimisation settings.

2. **Visual polish**:
   - Smooth camera: zoom (scroll wheel), pan (middle-click drag).
   - Turn replay: "Replay" button to re-watch the last turn's resolution animation.
   - Starfield or particle background for atmosphere.
   - Improve collision effects: screen shake, particle burst.
   - Ship destruction: break-apart animation or explosion sprite.

3. **Match summary screen**:
   - Displayed on game over: turns played, damage dealt per player, ships destroyed, highlight "MVP ship" (most damage dealt).

4. **Audio** (optional but recommended):
   - Thrust whoosh (pitch scales with force).
   - Collision impact (volume scales with damage).
   - Ship destruction boom.
   - Subtle ambient space drone.

5. **Settings/debug panel** (bevy_egui):
   - Adjust `GameConfig` values live for balance testing.
   - Toggle debug overlays: show collision radii, scatter circles, movement vectors.
   - FPS counter.

6. **Quality of life**:
   - Undo last order (during planning, before confirm).
   - Keyboard shortcuts: number keys to select ships, Enter to confirm.
   - Tooltip showing exact force value and scatter radius on hover during planning.

### Deployment — GitHub Pages

The WASM build is a static artifact (HTML + JS + WASM) that lives on GitHub Pages. All deploy steps run locally — no CI/CD pipelines.

**One-time setup:**
1. Enable GitHub Pages in repo settings → source: `gh-pages` branch, root `/`.
2. Install `trunk`: `cargo install trunk`
3. Install the WASM target: `rustup target add wasm32-unknown-unknown`
4. Add `crates/chevron_client/Trunk.toml`:
   ```toml
   [build]
   target = "index.html"
   dist = "dist"
   public_url = "/chevron/"   # match your repo name
   ```

**Add deploy tasks to the justfile:**
```just
build-wasm:
    cd crates/chevron_client && trunk build --release

deploy-client: build-wasm
    # Push dist/ to the gh-pages branch
    git worktree add /tmp/chevron-pages gh-pages
    rm -rf /tmp/chevron-pages/*
    cp -r crates/chevron_client/dist/* /tmp/chevron-pages/
    cd /tmp/chevron-pages && git add -A && git commit -m "deploy" && git push
    git worktree remove /tmp/chevron-pages
```

Run `just deploy-client` from your local machine whenever you want to publish. The client's server address input should default to `ws://localhost:8080/ws` for local dev — players enter the GCP instance IP to connect to a live server.

### Artifact

**A polished, web-playable game.** Open a browser, load the GitHub Pages URL, enter a friend's server address, and play Chevron over the network. Also runs natively on Linux, macOS, and Windows.

### Verification

```bash
# Local dev:
cd crates/chevron_client && trunk serve
# Open browser to http://localhost:8080, play a match

# Deploy to GitHub Pages:
just deploy-client
# Open https://<your-username>.github.io/chevron/
```

---

## Phase 8 — Cloud Run Deployment & Firestore Persistence

**Goal**: Deploy the server to GCP Cloud Run with a CI/CD pipeline, and add Firestore-backed match persistence so active matches survive container restarts and redeploys.

### Tasks

#### 8A — Containerise the Server

1. **`Dockerfile`** at the repo root:
   ```dockerfile
   # Build stage
   FROM rust:1.87-slim AS builder
   WORKDIR /app
   COPY . .
   RUN cargo build --release -p chevron_server

   # Runtime stage
   FROM debian:bookworm-slim
   RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
   COPY --from=builder /app/target/release/chevron_server /usr/local/bin/
   EXPOSE 8080
   CMD ["chevron_server", "--port", "8080"]
   ```

2. **`$PORT` env var support** — Cloud Run injects the port via `$PORT`. Update `main.rs` to read it:
   ```rust
   #[arg(long, default_value = "8080", env = "PORT")]
   port: u16,
   ```

3. **`.dockerignore`** — exclude `target/`, `.git/`, and `docs/` to keep build context small.

#### 8B — CI Pipeline (GitHub Actions)

4. **`.github/workflows/ci.yml`** — runs on every push and pull request:
   - `cargo fmt --all --check`
   - `cargo clippy --workspace -- -D warnings`
   - `cargo test --workspace --test-threads=1` (server integration tests require sequential execution)

5. **`.github/workflows/deploy.yml`** — runs on push to `main` only:
   - Authenticate to GCP via Workload Identity Federation (keyless — no long-lived service account JSON in secrets).
   - Build and push image to Artifact Registry: `REGION-docker.pkg.dev/PROJECT/chevron/server:SHA`.
   - Deploy to Cloud Run:
     ```bash
     gcloud run deploy chevron-server \
       --image REGION-docker.pkg.dev/PROJECT/chevron/server:$SHA \
       --region REGION \
       --platform managed \
       --allow-unauthenticated \
       --timeout 3600 \
       --min-instances 0 \
       --max-instances 1
     ```
   - `--max-instances 1` enforces the single-match-at-a-time constraint at the infrastructure level.
   - `--timeout 3600` prevents Cloud Run from cutting long matches at the default 5-minute limit.

#### 8C — Firestore Match Persistence

The goal is that an active match survives a container restart or redeploy. Clients reconnect with their `match_id` and resume seamlessly.

6. **Add `google-cloud-firestore` (or `firestore` crate) to `chevron_server/Cargo.toml`**. Feature-gate it behind `persistence` so local dev without GCP credentials still works:
   ```toml
   [features]
   default = []
   persistence = ["dep:google-cloud-firestore"]
   ```

7. **`crates/chevron_server/src/store.rs`** — a thin persistence trait so the match runner doesn't care about the backend:
   ```rust
   #[async_trait]
   pub trait MatchStore: Send + Sync {
       async fn save(&self, match_id: &str, state: &GameState) -> Result<(), StoreError>;
       async fn load(&self, match_id: &str) -> Result<Option<GameState>, StoreError>;
       async fn delete(&self, match_id: &str) -> Result<(), StoreError>;
   }
   ```
   Provide two implementations:
   - `MemoryStore` — `HashMap` behind a `Mutex`, used in tests and local dev (no feature flag needed).
   - `FirestoreStore` — writes the bincode-encoded `GameState` as a base64 blob to a Firestore document at `matches/{match_id}`. Gated behind the `persistence` feature.

8. **Wire the store into `AppState`**:
   ```rust
   pub struct AppState {
       pub lobby: Mutex<Lobby>,
       pub active_match: Mutex<Option<Match>>,
       pub store: Arc<dyn MatchStore>,
   }
   ```
   `build_app` takes a `store: Arc<dyn MatchStore>` parameter. `main.rs` selects the implementation based on whether the `persistence` feature is compiled in and a `FIRESTORE_PROJECT_ID` env var is set.

9. **Persist on every turn result** — in `match_runner.rs`, after `resolve_turn` succeeds and before broadcasting `TurnResult` to clients, call `store.save(match_id, &new_state).await`. On match over, call `store.delete(match_id).await`.

10. **Reconnect flow** — extend `ClientMessage::JoinLobby` to carry an optional `resume_match_id: Option<String>`. If provided, `network.rs` calls `store.load(match_id)` and re-sends `MatchStarted { initial_state }` to the reconnecting client so they can resume from the last committed turn. If not found, treat as a fresh join.

#### 8D — Justfile & Local Dev

11. **Add deploy tasks to `justfile`**:
    ```just
    docker-build:
        docker build -t chevron-server .

    docker-run: docker-build
        docker run -p 8080:8080 chevron-server

    deploy-server:
        gcloud run deploy chevron-server \
            --source . \
            --region us-central1 \
            --allow-unauthenticated \
            --timeout 3600 \
            --max-instances 1
    ```
    `gcloud run deploy --source .` uses Cloud Build to build the image remotely — no local Docker daemon required.

### Tests

- **`MemoryStore` unit tests**: save → load roundtrip, delete removes the entry, load on missing key returns `None`.
- **`FirestoreStore` integration test**: skipped unless `FIRESTORE_PROJECT_ID` and `FIRESTORE_EMULATOR_HOST` env vars are set (use the Firestore emulator locally).
- **Reconnect integration test**: start a match, simulate one turn, drop the client connection, reconnect with `resume_match_id`, assert the client receives `MatchStarted` with the post-turn state.
- **Existing server integration tests** must continue to pass — they use `MemoryStore` and are unaffected by the `persistence` feature.

### Artifact

**A deployed server on Cloud Run.** `git push` to `main` triggers CI (test + lint), then CD (build image, push to Artifact Registry, deploy to Cloud Run). Active matches persist across deploys. The `just deploy-server` command lets you deploy manually from a local machine without CI.

### Verification

```bash
# Local smoke test with Docker:
just docker-run
# In another terminal:
websocat ws://localhost:8080/ws  # or point the Bevy client at it

# Check CI passes on push to main, then:
curl https://YOUR-CLOUD-RUN-URL/health   # → "ok"

# Reconnect test:
# 1. Start a match, resolve one turn
# 2. Restart the server container (or redeploy)
# 3. Reconnect with resume_match_id — verify state is restored
```

---

## Phase 9 — Match Configuration & Customisation

**Goal**: Players can tune a match before it starts — number of ships, turn timer, fog of war, and hazards — via an in-client config screen. The server honours the config and broadcasts it to all participants.

### Background

`GameConfig` already holds tuning constants but is fixed at startup. This phase makes it a first-class negotiated parameter: one player proposes a config in the lobby, the other accepts, and the server creates the match with those settings. AI self-play and the simulation harness both pick up the same config struct.

### Tasks

#### 9A — Extend `GameConfig` in `chevron_core`

1. Add fields to `GameConfig` in `crates/chevron_core/src/config.rs`:
   ```rust
   pub ships_per_player: u8,          // default 3, range 1–6
   pub turn_timer_secs: Option<u32>,  // None = unlimited; Some(n) = n seconds per turn
   pub fog_of_war: bool,              // default false; enables Phase 12 filtering
   pub hazards_enabled: bool,         // default false; enables Phase 11 asteroids
   ```
   Keep all existing fields. Add a `GameConfig::default()` impl that reproduces the current hardcoded values plus the new field defaults.

2. Add validation: `GameConfig::validate() -> Result<(), ConfigError>` — rejects configs where `ships_per_player == 0` or `turn_timer_secs == Some(0)`.

3. Add `ConfigError` to `error.rs` using `thiserror`.

#### 9B — Protocol Changes in `chevron_core`

4. Extend `ClientMessage` in `protocol.rs`:
   ```rust
   ClientMessage::ProposeConfig { config: GameConfig }
   ClientMessage::AcceptConfig
   ```

5. Extend `ServerMessage`:
   ```rust
   ServerMessage::ConfigProposed { config: GameConfig }  // broadcast when host proposes
   ServerMessage::ConfigAccepted                         // broadcast when guest accepts
   ```
   `MatchStarted` already carries `initial_state: GameState`; the config is embedded in `GameState::config`, so no extra field needed.

#### 9C — Server Lobby Changes

6. In `chevron_server/src/lobby.rs`, track a `pending_config: Option<GameConfig>` on the lobby. When the host sends `ProposeConfig`, store it and broadcast `ConfigProposed` to all connected clients. When the guest sends `AcceptConfig`, advance to match creation using the pending config (falling back to `GameConfig::default()` if none was proposed).

7. If `turn_timer_secs` is `Some(n)`, start a per-turn `tokio::time::sleep` in `match_runner.rs`. When the timer fires, auto-submit `ShipAction::Hold` for any ships whose player has not yet submitted actions for that turn. Log the timeout with `tracing::warn!`.

#### 9D — Client Config Screen

8. Add a new `AppState::ConfigScreen` variant (between `MainMenu` and `InGame`/`Lobby`).

9. Add `config_screen.rs` plugin under `chevron_client/src/plugins/`. Render an egui panel (in `EguiPrimaryContextPass`) with:
   - **Ships per player**: numeric stepper, 1–6.
   - **Turn timer**: toggle + text field for seconds (disabled when toggled off).
   - **Fog of war**: checkbox (greyed out with tooltip "Coming in a future phase" until Phase 12 is complete; the field is still sent so the server accepts it).
   - **Hazards**: checkbox (same treatment until Phase 11).
   - **"Start with these settings"** button → sends `ProposeConfig` then `AcceptConfig` in local/AI mode, or `ProposeConfig` and waits in online mode.
   - **"Use defaults"** button → skips to game with `GameConfig::default()`.

10. Show the config screen when starting a local game (vs AI or hotseat). In online mode, the host sees the full editor; the guest sees a read-only summary with an "Accept" button.

#### 9E — AI Harness & CLI

11. Update `chevron_ai/src/harness.rs` `run_match()` to accept an optional `GameConfig` parameter (default to `GameConfig::default()`). Pass it to `GameState::new(config)`.

12. Update `simulate.rs` CLI flags to expose `--ships-per-player <N>` and `--turn-timer <secs>`.

### Tests

- `GameConfig::validate()` unit tests: valid configs pass, zero ships and zero timer fail.
- `ProposeConfig` / `AcceptConfig` round-trip serialization test.
- Server integration test: host proposes 5 ships, guest accepts, verify `initial_state.ships` count is 10.
- Harness test: `run_match()` with `ships_per_player = 1` completes without panic.

### Artifact

**A pre-match config screen.** Before starting a game, players can dial in ships, timers, and toggle upcoming features. Defaults reproduce the existing Phase 7 experience exactly, so nothing regresses.

---

## Phase 10 — Replay System

**Goal**: Every match is automatically recorded. Replays can be saved to disk (or memory in WASM) and played back in the client with play/pause/step controls.

### Background

Because `chevron_core` is a pure deterministic function — `resolve_turn(state, actions, seed) → TurnResult` — a complete replay is just the initial state plus an ordered list of `(actions, seed)` pairs. Re-running the resolver from scratch reconstructs every intermediate state exactly. No delta compression, no state snapshots beyond the first.

### Tasks

#### 10A — `Replay` Type in `chevron_core`

1. Add `crates/chevron_core/src/replay.rs`:
   ```rust
   #[derive(Debug, Clone, Serialize, Deserialize)]
   pub struct ReplayTurn {
       pub actions: Vec<PlayerActions>,  // one per player
       pub seed: u64,
   }

   #[derive(Debug, Clone, Serialize, Deserialize)]
   pub struct Replay {
       pub version: u32,          // schema version, start at 1
       pub config: GameConfig,
       pub initial_state: GameState,
       pub turns: Vec<ReplayTurn>,
   }
   ```

2. Add `Replay::reconstruct(&self) -> Vec<GameState>` — replays all turns in order, returning a `Vec` where index 0 is `initial_state` and index `n` is the state after turn `n`. Useful for the viewer to seek to any turn instantly.

3. Add `Replay::validate(&self) -> Result<(), ReplayError>` — re-runs the resolver and checks the final state matches `turns.last()`. Guards against corrupt replays.

4. Re-export `Replay`, `ReplayTurn`, `ReplayError` from `lib.rs`.

#### 10B — Server Records Replays

5. In `chevron_server/src/match_runner.rs`, build a `Replay` incrementally: capture `initial_state` at match start, push a `ReplayTurn` after each `resolve_turn` call. On match over, serialise the replay to JSON (`serde_json::to_string_pretty`) and write it to `replays/<match_id>.json` (create the directory if it doesn't exist). Log the path with `tracing::info!`.

6. Extend `ServerMessage`:
   ```rust
   ServerMessage::ReplayAvailable { match_id: String }
   ```
   Sent to both clients after `MatchOver`. Clients can request the replay file via a new HTTP endpoint.

7. Add `GET /replays/:match_id` to the axum router in `main.rs` — returns the replay JSON file. Returns 404 if not found.

#### 10C — Client Replay Viewer

8. Add `AppState::ReplayViewer` variant.

9. Add `replay_viewer.rs` plugin. State:
   ```rust
   #[derive(Resource)]
   struct ReplayViewerState {
       replay: Replay,
       states: Vec<GameState>,   // pre-reconstructed on load
       current_turn: usize,
       playing: bool,
       playback_timer: Timer,    // fires every ~0.8s when playing
   }
   ```

10. Viewer controls (egui in `EguiPrimaryContextPass`):
    - **|◀** (first turn), **◀** (prev turn), **▶/⏸** (play/pause), **▶|** (next turn), **▶|** (last turn).
    - Turn counter: "Turn 3 / 7".
    - **"Load replay"** button — opens a file dialog (native: `rfd` crate; WASM: `<input type="file">`). Parse JSON into `Replay`, call `Replay::reconstruct()`, enter viewer.
    - **"Save replay"** button — only active when `ReplayAvailable` was received; downloads the JSON.

11. The viewer renders each state using the existing `arena.rs` and `ships.rs` plugins (read from `ReplayViewerState::states[current_turn]`). No fling input is active. All ships rendered as their final positions for that turn.

12. Add **"Watch replay"** button to the match summary / game-over screen. If a replay is in memory (offline match), it's available immediately. If online, wait for `ReplayAvailable` then enable the button.

#### 10D — Offline Match Auto-Record

13. In the AI opponent plugin (`ai_opponent.rs`) and the hotseat turn manager, build the `Replay` in a Bevy `Resource` alongside the match. On match over, write to `replays/local_<timestamp>.json` (native only; skip silently on WASM).

### Tests

- `Replay::reconstruct()` — replay a known 3-turn match, assert final state matches expected.
- `Replay::validate()` — a mutated turn seed causes validation to return `Err`.
- Serialization round-trip: `Replay → JSON → Replay` preserves all fields.
- Server integration test: complete a match, assert `GET /replays/<match_id>` returns 200 with valid JSON.

### Artifact

**Watchable match replays.** Every completed match produces a `.json` replay file. Load it in the client and scrub through every turn with the viewer controls. Share the file with anyone who has the client build.

---

## Phase 11 — Environmental Hazards (Asteroids)

**Goal**: The arena contains asteroids — static obstacles that block movement, deal collision damage, and can be destroyed by sufficiently powerful rams. Hazards make positioning richer and create natural chokepoints.

### Background

Asteroids participate in the resolver's existing collision detection: a ship's movement segment is checked against asteroid circles the same way it's checked against other ships. The main difference is asteroids don't move (no scatter, no thrust), and damage is one-directional — the ship takes damage from its own remaining force, not the asteroid's. Asteroids can optionally be destructible (they have HP) or indestructible (infinite HP).

### Tasks

#### 11A — `Hazard` Types in `chevron_core`

1. Add `crates/chevron_core/src/hazard.rs`:
   ```rust
   pub type HazardId = u16;

   #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
   pub enum HazardKind {
       Asteroid { hp: f32 },       // destructible
       DeepSpaceRock,              // indestructible (hp = f32::INFINITY conceptually)
   }

   #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
   pub struct Hazard {
       pub id: HazardId,
       pub position: Vec2,
       pub radius: f32,            // collision radius in arena units
       pub kind: HazardKind,
   }
   ```

2. Add `hazards: Vec<Hazard>` to `GameState`. `GameState::new(config)` populates an empty `Vec`; hazards are injected by the server or client when starting a match with `hazards_enabled = true`.

3. Add `HazardDamageEvent { ship_id: ShipId, hazard_id: HazardId, damage: f32 }` and `HazardDestroyedEvent { hazard_id: HazardId }` to `event.rs`.

#### 11B — Resolver Integration

4. In `resolve.rs`, after computing each ship's scattered final position and before ship-vs-ship collision detection, run `detect_hazard_collisions`:
   - For each ship that is thrusting, check its movement segment against all hazard circles.
   - Use the same closest-point-of-approach logic as ship-vs-ship, but only the ship moves.
   - On intersection: the ship stops at the collision point (its final position becomes the collision point, clamped to arena bounds); the ship takes `remaining_force_at_collision * DAMAGE_MULTIPLIER` damage; if the hazard is `Asteroid`, reduce its HP by the same amount.
   - If hazard HP ≤ 0, add it to a `destroyed_hazards` set and emit `HazardDestroyedEvent`. Remove destroyed hazards from `new_state.hazards`.
   - A ship already stopped by a hazard collision is skipped in ship-vs-ship collision (it has zero remaining force).

5. Return `HazardDamageEvent`s and `HazardDestroyedEvent`s in `TurnResult`.

6. Sort hazard iteration by `HazardId` for deterministic order.

#### 11C — Default Hazard Layouts

7. Add `crates/chevron_core/src/hazard_presets.rs` with two preset layouts:
   - `asteroid_belt(config: &GameConfig) -> Vec<Hazard>` — a diagonal band of 6–8 asteroids across the arena centre.
   - `fortress(config: &GameConfig) -> Vec<Hazard>` — a ring of 8 indestructible rocks around the arena centre.

8. In `GameState::new()`, if `config.hazards_enabled` is true, populate `hazards` using `asteroid_belt` by default. The map editor (Phase 13) will override this.

#### 11D — Client Rendering

9. In `chevron_client/src/plugins/arena.rs`, add a `spawn_hazards` system that runs `OnEnter(AppState::InGame)`. For each hazard in the initial state, spawn a Bevy entity with:
   - `Mesh2d` — an approximate polygon (8-sided for asteroids, jagged for rocks). Use `RegularPolygon` mesh with `sides: 7` as a reasonable asteroid shape.
   - `MeshMaterial2d` — grey-brown colour (`Color::srgb(0.55, 0.45, 0.35)`).
   - Transform scaled to `hazard.radius`.
   - `HazardVisual { hazard_id: HazardId }` component.

10. Add a `sync_hazards` system in `Update`: remove entities whose `hazard_id` is no longer in the current `GameState::hazards` (destroyed). Animate destruction with a brief scale-to-zero tween (use a `DestroyedTimer(Timer)` component, not a third-party tween crate).

11. Add HP bar rendering for destructible asteroids (same pattern as ship HP bars).

#### 11E — Config Screen Integration

12. Wire the **Hazards** checkbox in the config screen (Phase 9) to actually enable hazards now that they exist. Remove the "coming soon" greyed-out state.

### Tests

- Hazard collision stops ship at correct position (scatter set to 0.0 for determinism).
- Hazard damage calculation matches `remaining_force * DAMAGE_MULTIPLIER`.
- Asteroid HP depletes correctly; asteroid is removed from state when HP ≤ 0.
- Indestructible rock takes no HP damage.
- `HazardId` iteration is deterministic across runs.
- Serialization round-trip for `GameState` with hazards.
- AI harness: 1000-match sim with `hazards_enabled = true` completes without panic.

### Artifact

**Asteroid fields.** Start a match with hazards enabled and navigate around (or through) a diagonal belt of destructible asteroids. High-force rams obliterate them; glancing blows chip their HP. Positioning now has a spatial dimension beyond "where is the enemy."

---

## Phase 12 — Fog of War

**Goal**: Each player can only see enemy ships and hazards within their sensor range. Ships outside sensor range are invisible — their position is unknown until they come close enough. This transforms the game from perfect information to a game of hidden positioning and scouting.

### Background

The server already has full game state. Fog of war is purely a **server-side filtering concern**: instead of broadcasting the raw `GameState`, the server sends each player a `GameStateView` that omits or redacts entities beyond their sensor range. The `chevron_core` resolver still operates on the full state. Only presentation is filtered.

### Tasks

#### 12A — `GameStateView` in `chevron_core`

1. Add `crates/chevron_core/src/view.rs`:
   ```rust
   #[derive(Debug, Clone, Serialize, Deserialize)]
   pub enum ShipVisibility {
       Visible(Ship),
       LastKnown { position: Vec2, turn_last_seen: TurnNumber },
       Unknown,  // never seen or too long ago to show ghost
   }

   #[derive(Debug, Clone, Serialize, Deserialize)]
   pub struct GameStateView {
       pub turn: TurnNumber,
       pub viewer_id: PlayerId,
       pub own_ships: Vec<Ship>,                           // always full data
       pub enemy_ships: Vec<(ShipId, ShipVisibility)>,    // filtered
       pub hazards: Vec<Hazard>,                           // only visible hazards
       pub match_phase: MatchPhase,
   }
   ```

2. Add `GameState::to_view(viewer_id: PlayerId, config: &GameConfig) -> GameStateView` — computes visibility based on `config.sensor_range`. If `config.fog_of_war` is false, all entities are `Visible`. If true, filter by distance from any of the viewer's living ships.

3. Add `sensor_range: f32` to `GameConfig` (default: `f32::MAX`, i.e. full visibility). Validate in `GameConfig::validate()` that it's positive.

4. Add `ghost_turn_limit: u32` to `GameConfig` (default: 3) — how many turns a `LastKnown` ghost persists before becoming `Unknown`.

#### 12B — Server Sends Per-Player Views

5. In `match_runner.rs`, replace the `ServerMessage::TurnResult { new_state }` broadcast with two separate sends:
   - Player 1 receives `TurnResult { view: new_state.to_view(player1_id, &config) }`.
   - Player 2 receives `TurnResult { view: new_state.to_view(player2_id, &config) }`.

6. Similarly, `MatchStarted` sends each player their own `GameStateView` (not the full state) when `fog_of_war` is enabled.

7. The resolver still uses `GameState` (full information) internally. `GameStateView` never enters `resolve.rs`.

8. Track `last_seen: HashMap<ShipId, TurnNumber>` per player in `match_runner.rs` to compute `LastKnown` and `Unknown` thresholds.

#### 12C — Client Rendering

9. Extend the client `CoreGameState` resource to store `GameStateView` instead of `GameState` when online (fog enabled). In local/AI mode, derive a full-visibility view from `GameState` by calling `to_view` with `fog_of_war: false`.

10. In `ships.rs`, add a `FogState` component:
    ```rust
    enum FogState { Visible, Ghost { alpha: f32 }, Hidden }
    ```
    Update ship mesh alpha and HP bar visibility based on `FogState` each frame.

11. `LastKnown` ghost ships render at their last known position with 40% opacity and a dashed outline (shader or mesh trick — a transparent mesh overlay). No HP bar.

12. `Unknown` ships: entity still exists in Bevy ECS (to avoid flicker on re-entry), but `Visibility::Hidden`.

13. During the fling order phase, the player can still fling toward a ghost position — the intention is valid even if the target has moved.

#### 12D — Config Screen Integration

14. Wire the **Fog of War** checkbox in the config screen. Remove the "coming soon" state. Show a **Sensor range** slider (50–1000 units) that appears when fog is enabled. `sensor_range = 1000` is effectively full visibility.

### Tests

- `GameState::to_view()` with `fog_of_war: false` returns all ships as `Visible`.
- `to_view()` with a ship 600 units away and `sensor_range: 500` returns `LastKnown` or `Unknown`.
- Ghost expiry: after `ghost_turn_limit` turns without sighting, enemy becomes `Unknown`.
- Own ships are always `Visible` regardless of sensor range.
- Serialization round-trip for `GameStateView`.
- AI harness: `run_match()` with `fog_of_war: true` — AI receives `GameStateView`, must handle `Unknown` enemies gracefully (e.g., `GreedyAi` falls back to last known position or arena centre).

### Artifact

**Fog of war.** Enable it in the config screen and your opponent's ships vanish until they come within sensor range. Ghosts linger briefly at the last known position then fade. The tactical puzzle shifts from "where should I aim" to "where *is* the enemy."

---

## Phase 13 — Map Editor

**Goal**: An in-client visual editor lets players place asteroids, define starting zones, and set arena dimensions. Custom maps are saved as JSON and loaded when starting a match. Several built-in presets ship with the game.

### Background

Phase 11 introduced hazards and `hazard_presets.rs`. Phase 13 makes those presets editable by the player and adds arena-layout as a first-class concept separate from `GameConfig` (which holds rules, not geometry).

### Tasks

#### 13A — `MapLayout` in `chevron_core`

1. Add `crates/chevron_core/src/map.rs`:
   ```rust
   #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
   pub struct StartZone {
       pub center: Vec2,
       pub spread: f32,   // ships spread this far apart along the perpendicular axis
   }

   #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
   pub struct HazardDef {
       pub position: Vec2,
       pub radius: f32,
       pub kind: HazardKind,
   }

   #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
   pub struct MapLayout {
       pub name: String,
       pub arena_width: f32,
       pub arena_height: f32,
       pub hazard_defs: Vec<HazardDef>,
       pub start_zones: [StartZone; 2],
   }
   ```

2. Add `MapLayout::to_hazards(&self) -> Vec<Hazard>` — assigns sequential `HazardId`s starting from 0.

3. Add `MapLayout::place_ships(&self, config: &GameConfig) -> (Vec<Vec2>, Vec<Vec2>)` — returns starting positions for each player's ships, evenly spaced within their `StartZone`. Replaces the hardcoded edge-placement logic in `GameState::new()`.

4. Add built-in presets as constants in `map.rs`:
   - `MapLayout::open_field()` — empty arena, ships on opposite edges. Reproduces current default.
   - `MapLayout::asteroid_belt()` — diagonal band of 7 destructible asteroids.
   - `MapLayout::fortress()` — ring of 8 indestructible rocks around the centre.
   - `MapLayout::tight_quarters()` — smaller 600×600 arena with several clustered asteroids.

5. `GameState::new_from_map(config: &GameConfig, map: &MapLayout) -> GameState` — replaces `GameState::new()` for map-aware initialisation. `GameState::new()` remains as a convenience wrapper calling `new_from_map` with `MapLayout::open_field()`.

#### 13B — Editor Plugin

6. Add `AppState::MapEditor` variant.

7. Add `map_editor.rs` plugin. Editor state:
   ```rust
   #[derive(Resource)]
   struct MapEditorState {
       layout: MapLayout,
       selected_tool: EditorTool,
       selected_hazard: Option<usize>,  // index into layout.hazard_defs
   }

   #[derive(Debug, Clone, PartialEq)]
   enum EditorTool { PlaceAsteroid, PlaceRock, EraseHazard, MoveStartZone(usize) }
   ```

8. Render the arena preview using the existing mesh rendering code (share `arena.rs` logic). In the editor, ships are replaced by translucent start-zone rectangles.

9. Left-click in arena:
   - `PlaceAsteroid`/`PlaceRock`: add a `HazardDef` at the cursor world position. Radius set by a slider in the egui sidebar (default 30.0).
   - `EraseHazard`: remove the hazard nearest the cursor (within click radius).
   - `MoveStartZone(i)`: drag to reposition zone centre.

10. Egui sidebar (in `EguiPrimaryContextPass`):
    - **Tool selector** — radio buttons for the four tools.
    - **Hazard radius** slider.
    - **Arena size** — width/height numeric inputs (300–2000, step 50).
    - **Map name** text field.
    - **Presets** dropdown — loads one of the four built-in layouts into the editor.
    - **Save map** — serialise `MapLayout` to JSON. Native: write to `maps/<name>.json`. WASM: trigger browser download.
    - **Load map** — file picker (native: `rfd`; WASM: `<input type="file">`).
    - **Play with this map** — transition to config screen with the map queued.

11. Add **"Edit map"** button to the main menu and config screen. Transition to `AppState::MapEditor`, pre-loading the current map (or `MapLayout::open_field()` if none).

#### 13C — Server & Online Map Sharing

12. When the host sends `ProposeConfig`, also send the map layout:
    ```rust
    ClientMessage::ProposeConfig { config: GameConfig, map: MapLayout }
    ```
    The server stores the `MapLayout` alongside the config and uses `GameState::new_from_map(config, map)` to initialise the match. Guest receives `ConfigProposed { config, map }` and can preview the map before accepting.

13. Extend the server's `GET /replays/:match_id` response to include the map layout so replays can be viewed with the correct arena geometry.

#### 13D — Replace Hardcoded Layout

14. Remove the hardcoded starting position logic from `GameState::new()` and `GameState::new_from_map()`. The only source of ship starting positions is `MapLayout::place_ships()`.

15. Update all existing tests that construct `GameState::new(config)` — they now use `MapLayout::open_field()` implicitly and should pass unchanged.

### Tests

- `MapLayout::to_hazards()` assigns sequential `HazardId`s.
- `MapLayout::place_ships()` with `ships_per_player = 3` returns 3 distinct non-overlapping positions per zone.
- `new_from_map` with `tight_quarters` layout produces arena bounds matching the map.
- All four preset layouts serialise and deserialise without data loss.
- Editor integration test: place 3 hazards, erase 1, verify `layout.hazard_defs.len() == 2`.
- Existing `GameState::new(config)` tests continue to pass (open field is the default).

### Artifact

**A map editor.** Draw your own asteroid field, resize the arena, save it as a JSON file, and share it with a friend. Load it before a match starts. The four built-in presets give players variety out of the box; the editor gives them creative ownership of the battleground.

---

## Implementation Guidelines for the Coding Agent

### Hard Rules

1. **`chevron_core` has ZERO Bevy dependency.** If you find yourself importing anything from `bevy` in `chevron_core`, you have made an architectural error. Stop and reconsider. The crate uses `glam` for math (the same library Bevy uses internally, but as a standalone dependency). It uses `serde` for serialization. It uses `rand` + `rand_chacha` for RNG. That's it.

2. **No persistent velocity.** Ships have `position` and `heading`, not velocity. Each turn is a fresh thrust decision. If you add a velocity field to `Ship`, you have misunderstood the design.

3. **All public types derive `Serialize, Deserialize, Debug, Clone, PartialEq`.** No exceptions. If a type can't derive these, reconsider its design.

4. **Use `thiserror` for all error types.** No `unwrap()` in library code. `unwrap()` is acceptable only in tests and `main()` functions.

5. **Deterministic RNG order.** When iterating over ships to apply scatter or resolve collisions, always iterate in a deterministic order (sorted by `ShipId`). Do not rely on HashMap iteration order.

### Crate Dependency Graph

```
chevron_core  ← chevron_server
              ← chevron_client
              ← chevron_ai
```

`chevron_core` depends on nothing project-internal. All other crates depend on it. No crate depends on `chevron_client`. `chevron_server` and `chevron_ai` do not depend on each other.

### Serialization Strategy

| Context | Format | Crate |
|---|---|---|
| Network transport (WebSocket) | Binary | `bincode` |
| Match replay files | JSON | `serde_json` |
| CLI REPL output | JSON (pretty-printed) | `serde_json` |
| Lobby HTTP endpoints | JSON | `serde_json` |
| Config files | JSON | `serde_json` |

### File Organisation

```
chevron_core/src/
├── lib.rs           # public re-exports
├── types.rs         # PlayerId, ShipId, TurnNumber
├── config.rs        # GameConfig
├── state.rs         # GameState, Ship, MatchPhase
├── action.rs        # ShipAction, PlayerActions
├── event.rs         # ResolvedEvent, TurnResult
├── math.rs          # force decay, scatter, collision math
├── resolve.rs       # resolve_turn() orchestration
├── protocol.rs      # ClientMessage, ServerMessage
├── error.rs         # GameError
└── tests/
    ├── math_tests.rs
    ├── resolve_tests.rs
    └── serialization_tests.rs

chevron_ai/src/
├── lib.rs
├── trait.rs         # AiPlayer trait
├── random_ai.rs
├── greedy_ai.rs
├── harness.rs       # run_match()
└── bin/
    ├── cli_sim.rs   # interactive CLI REPL
    └── simulate.rs  # batch simulation runner

chevron_server/src/
├── main.rs
├── lobby.rs
├── match_runner.rs
└── network.rs

chevron_client/src/
├── main.rs
└── plugins/
    ├── mod.rs
    ├── arena.rs
    ├── ships.rs
    ├── input.rs
    ├── turn_manager.rs
    ├── hud.rs
    ├── game_over.rs
    ├── ai_opponent.rs
    ├── lobby_ui.rs
    └── network/
        ├── mod.rs
        ├── native.rs
        └── wasm.rs
```

### Testing Pyramid

| Layer | What | Where | Volume |
|---|---|---|---|
| **Unit** | Math functions, serialization round-trips, action validation | `chevron_core/tests/` | Hundreds of tests |
| **Integration** | Turn resolution with various scenarios, AI harness, server with mock clients | `chevron_core/tests/`, `chevron_server/tests/` | Dozens of tests |
| **System/E2E** | Full match via CLI REPL, AI simulation batches, networked client-server play | `chevron_ai/bin/`, manual testing | Automated simulations + manual |

### Compile & Test Cadence

After every task:
```bash
cargo fmt --all
cargo clippy --workspace -- -D warnings
cargo test --workspace
```

If any of these fail, fix before moving on. Do not accumulate tech debt across tasks.

### Commit Cadence

Commit after each completed task within a phase. Tag each phase completion:
```bash
git tag phase-0-complete
git tag phase-1-complete
# etc.
```
