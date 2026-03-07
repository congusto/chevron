pub mod game_mode;
pub mod match_summary;
mod plugins;

use bevy::prelude::*;
use bevy_egui::EguiPlugin;

use chevron_core::{GameConfig, GameState};

use game_mode::GameMode;
use match_summary::MatchSummaryPlugin;
use plugins::{
    AiOpponentPlugin, ArenaPlugin, DebugPanelPlugin, GameOverPlugin, HudPlugin, InputPlugin,
    LobbyUiPlugin, MenuPlugin, NetworkPlugin, ShipPlugin, TurnManagerPlugin,
};

#[derive(Resource)]
pub struct CoreGameState(pub GameState);

#[derive(States, Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    Menu,
    Lobby,
    Planning,
    Resolving,
    GameOver,
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Chevron: Space Ram".into(),
                resolution: (1280u32, 720u32).into(),
                fit_canvas_to_parent: true,
                ..default()
            }),
            ..default()
        }))
        .add_plugins(EguiPlugin::default())
        .init_state::<AppState>()
        .init_resource::<GameMode>()
        .init_resource::<plugins::lobby_ui::OnlinePlayerId>()
        .add_plugins((
            MenuPlugin,
            ArenaPlugin,
            ShipPlugin,
            InputPlugin,
            TurnManagerPlugin,
            HudPlugin,
            GameOverPlugin,
            AiOpponentPlugin,
            NetworkPlugin,
            LobbyUiPlugin,
            MatchSummaryPlugin,
            DebugPanelPlugin,
        ))
        .add_systems(Startup, (setup_camera, setup_game_state))
        .insert_resource(ClearColor(Color::srgb(0.02, 0.02, 0.08)))
        .run();
}

fn setup_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Transform::from_xyz(500.0, 500.0, 999.0),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: bevy::camera::ScalingMode::AutoMin {
                min_width: 1100.0,
                min_height: 1100.0,
            },
            ..OrthographicProjection::default_2d()
        }),
    ));
}

fn setup_game_state(mut commands: Commands) {
    let state = GameState::new(GameConfig::default());
    commands.insert_resource(CoreGameState(state));
}
