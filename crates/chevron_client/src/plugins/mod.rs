pub mod ai_opponent;
pub mod arena;
pub mod debug_panel;
pub mod game_over;
pub mod hud;
pub mod input;
#[cfg(test)]
pub mod input_tests;
pub mod lobby_ui;
pub mod menu;
pub mod network;
pub mod ships;
pub mod turn_manager;

pub use ai_opponent::AiOpponentPlugin;
pub use arena::ArenaPlugin;
pub use debug_panel::DebugPanelPlugin;
pub use game_over::GameOverPlugin;
pub use hud::HudPlugin;
pub use input::InputPlugin;
pub use lobby_ui::LobbyUiPlugin;
pub use menu::MenuPlugin;
pub use network::NetworkPlugin;
pub use ships::ShipPlugin;
pub use turn_manager::TurnManagerPlugin;
