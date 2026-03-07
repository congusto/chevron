# Tech Stack — Chevron: Space Ram

## Language & Toolchain

- **Rust** (stable toolchain, latest edition)
- **Cargo workspaces** for multi-crate monorepo
- Target MSRV: latest stable (no nightly features required)

## Workspace Crates

```
chevron/
├── Cargo.toml              # workspace root
├── crates/
│   ├── chevron_core/       # pure game logic — NO Bevy dependency
│   ├── chevron_server/     # lightweight multiplayer server
│   ├── chevron_client/     # Bevy-based game client
│   └── chevron_ai/         # AI player implementations
```

### `chevron_core` — Game Logic Crate

The heart of the project. Contains all game rules, state transitions, action resolution, and RNG-seeded simulation. **Must not depend on Bevy or any rendering framework.** This crate is shared by server, client, and AI.

| Dependency | Purpose |
|---|---|
| `serde` + `serde_json` | Serialization of all game types (actions, state, events) |
| `bincode` | Compact binary serialization for network transport |
| `rand` + `rand_chacha` | Deterministic seeded RNG (ChaCha8Rng for reproducibility) |
| `glam` | Math primitives (Vec2, f32 math) — same lib Bevy uses internally, but standalone |
| `thiserror` | Typed error handling |

Key design constraint: every public type in `chevron_core` derives `Serialize, Deserialize, Debug, Clone`. The entire game state and action history is intrinsically API-like — you can dump a full match to JSON, replay it, or feed it to an AI.

### `chevron_server` — Multiplayer Server

Minimal authority server. Responsibilities: lobby management, RNG seed generation, action collection, and state broadcast. Does NOT render anything.

| Dependency | Purpose |
|---|---|
| `tokio` | Async runtime |
| `axum` | HTTP framework (lobby REST endpoints) |
| `tokio-tungstenite` | WebSocket transport for in-game communication |
| `chevron_core` | Shared game logic for server-side resolution |
| `uuid` | Match and player IDs |
| `tracing` + `tracing-subscriber` | Structured logging |

The server is intentionally thin. It collects actions from both players, generates a turn seed, runs `chevron_core::resolve_turn()`, and broadcasts the result. No game logic lives in the server crate itself.

### `chevron_client` — Bevy Game Client

The visual frontend. Pulls in `chevron_core` for local state tracking and prediction. Handles rendering, input, audio, and network communication.

| Dependency | Purpose |
|---|---|
| `bevy` | Game engine (rendering, ECS, input, audio, asset pipeline) |
| `bevy_egui` | Debug UI panels, lobby UI, settings menus |
| `chevron_core` | Shared game logic |
| `tokio-tungstenite` (or `ewebsock`) | WebSocket client (`ewebsock` for WASM compatibility) |
| `bevy_asset_loader` | Structured asset loading states |

For WASM/web builds, the client uses `ewebsock` instead of `tokio-tungstenite` since tokio doesn't run in the browser. The rest of the Bevy stack compiles to WASM natively.

### `chevron_ai` — AI Players

AI implementations that consume `chevron_core` types directly. Can run headless (no Bevy) for training/testing, or be plugged into the client for local AI opponents.

| Dependency | Purpose |
|---|---|
| `chevron_core` | Shared game logic |
| `rand` | Strategy randomization |

AI players implement:
```rust
pub trait AiPlayer: Send + Sync {
    fn name(&self) -> &str;
    fn choose_actions(&self, state: &GameState, player: PlayerId) -> PlayerActions;
}
```
Two implementations ship: `RandomAi` (random direction + force each turn) and `GreedyAi` (aim at nearest enemy at max safe force). The `run_match()` harness runs headless matches; the `simulate` binary runs thousands of them for balance tuning.

## Platform Targets

| Platform | Build Target | Notes |
|---|---|---|
| Linux | `x86_64-unknown-linux-gnu` | Primary dev target |
| macOS | `x86_64-apple-darwin` / `aarch64-apple-darwin` | Native Bevy support |
| Windows | `x86_64-pc-windows-msvc` | Native Bevy support |
| Web | `wasm32-unknown-unknown` | Via `wasm-bindgen` + `trunk` or `wasm-pack` |
| Mobile (stretch) | `aarch64-linux-android` / `aarch64-apple-ios` | Bevy supports these but requires platform-specific setup |

Web builds use `trunk` as the build tool (Bevy's recommended WASM bundler). The client crate will need `#[cfg(target_arch = "wasm32")]` gates for WebSocket implementation swapping.

## Serialization Strategy

All game communication uses a layered serialization approach:

- **Wire format**: `bincode` over WebSocket binary frames (compact, fast)
- **Debug/replay format**: `serde_json` for human-readable match logs
- **API format**: JSON over HTTP for lobby endpoints

Every message between client and server is a typed enum (defined in `chevron_core::protocol`):

```rust
// Client → Server
pub enum ClientMessage {
    JoinLobby { player_name: String },
    SubmitActions(PlayerActions),
    LeaveMatch,
}

// Server → Client
pub enum ServerMessage {
    LobbyJoined { player_id: PlayerId, match_id: String },
    MatchStarted { initial_state: GameState },
    TurnResult(TurnResult),
    MatchOver { winner: Option<PlayerId> },
    Error { message: String },
    WaitingForOpponent,
}
```

## RNG Architecture

The server generates a single `u64` seed per turn. This seed, combined with the submitted actions and current game state, produces fully deterministic resolution via `ChaCha8Rng`. This means:

- **Replays**: given initial state + action log + seed log, any turn can be perfectly reproduced
- **AI self-play**: runs entirely offline, generating its own seeds locally
- **Anti-cheat**: clients cannot predict or manipulate RNG since the seed is generated server-side after actions are locked in
- **Spectating/reconnect**: a client can reconstruct the full match state from the event log

## Testing Strategy

- **`chevron_core`**: extensive unit tests and property-based tests (using `proptest` or `quickcheck`). Every rule, every edge case, tested without any game engine.
- **`chevron_server`**: integration tests with mock clients submitting actions over WebSocket.
- **`chevron_ai`**: simulation harnesses running thousands of AI-vs-AI matches to verify balance and catch logic bugs.
- **`chevron_client`**: manual testing + screenshot regression (Bevy's testing story is still maturing).

## Development Tools

| Tool | Purpose |
|---|---|
| `cargo fmt` | Code formatting |
| `cargo clippy` | Linting |
| `cargo test` | Test runner |
| `trunk` | WASM build tool for web target |
| `just` or `cargo-make` | Task runner for cross-platform build commands |
| `cargo watch` | Auto-rebuild during development |
