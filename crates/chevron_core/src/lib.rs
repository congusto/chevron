pub mod action;
pub mod config;
pub mod event;
pub mod math;
pub mod protocol;
pub mod resolve;
pub mod state;
pub mod types;

pub use action::{PlayerActions, ShipAction};
pub use config::GameConfig;
pub use event::{ResolvedEvent, TurnResult};
pub use math::{
    clamp_to_arena, closest_point_of_approach, force_decay, intended_destination, scatter_offset,
};
pub use protocol::{ClientMessage, ServerMessage};
pub use resolve::{GameError, resolve_turn};
pub use state::{GameState, MatchPhase, Ship};
pub use types::{PlayerId, ShipId, TurnNumber};
