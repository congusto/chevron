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
