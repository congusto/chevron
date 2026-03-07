pub mod ai_opponent;
pub mod arena;
pub mod game_over;
pub mod hud;
pub mod input;
pub mod menu;
pub mod ships;
pub mod turn_manager;

pub use ai_opponent::AiOpponentPlugin;
pub use arena::ArenaPlugin;
pub use game_over::GameOverPlugin;
pub use hud::HudPlugin;
pub use input::InputPlugin;
pub use menu::MenuPlugin;
pub use ships::ShipPlugin;
pub use turn_manager::TurnManagerPlugin;
