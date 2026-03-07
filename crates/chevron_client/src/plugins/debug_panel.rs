use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use crate::{AppState, CoreGameState};

pub struct DebugPanelPlugin;

impl Plugin for DebugPanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .init_resource::<DebugPanelVisible>()
            .init_resource::<DebugOverlays>()
            .add_systems(Update, toggle_debug_panel)
            .add_systems(
                EguiPrimaryContextPass,
                debug_panel_ui.run_if(resource_equals(DebugPanelVisible(true))),
            )
            .add_systems(
                Update,
                draw_debug_overlays.run_if(resource_equals(DebugPanelVisible(true))),
            );
    }
}

#[derive(Resource, Default, PartialEq)]
pub struct DebugPanelVisible(pub bool);

#[derive(Resource, Default)]
pub struct DebugOverlays {
    pub show_collision_radii: bool,
    pub show_scatter_circles: bool,
    pub show_movement_vectors: bool,
}

fn toggle_debug_panel(keys: Res<ButtonInput<KeyCode>>, mut visible: ResMut<DebugPanelVisible>) {
    if keys.just_pressed(KeyCode::F1) {
        visible.0 = !visible.0;
    }
}

#[allow(clippy::too_many_arguments)]
fn debug_panel_ui(
    mut contexts: EguiContexts,
    mut core_state: ResMut<CoreGameState>,
    diagnostics: Res<DiagnosticsStore>,
    mut overlays: ResMut<DebugOverlays>,
) {
    let Ok(ctx) = contexts.ctx_mut() else { return };

    egui::Window::new("Debug Panel")
        .anchor(egui::Align2::RIGHT_TOP, [-10.0, 10.0])
        .resizable(false)
        .collapsible(true)
        .show(ctx, |ui| {
            // FPS
            if let Some(fps) = diagnostics
                .get(&FrameTimeDiagnosticsPlugin::FPS)
                .and_then(|d| d.smoothed())
            {
                ui.label(format!("FPS: {fps:.0}"));
            }
            ui.separator();

            // GameConfig sliders
            ui.heading("Game Config");
            let config = &mut core_state.0.config;
            ui.add(egui::Slider::new(&mut config.max_force, 10.0..=500.0).text("Max Force"));
            ui.add(
                egui::Slider::new(&mut config.scatter_per_force, 0.0..=10.0).text("Scatter/Force"),
            );
            ui.add(
                egui::Slider::new(&mut config.collision_radius, 5.0..=100.0)
                    .text("Collision Radius"),
            );
            ui.add(egui::Slider::new(&mut config.damage_multiplier, 0.1..=5.0).text("Damage Mult"));
            ui.add(
                egui::Slider::new(&mut config.recoil_multiplier, 1.0..=100.0).text("Recoil Mult"),
            );

            ui.separator();

            // Overlay toggles
            ui.heading("Overlays");
            ui.checkbox(&mut overlays.show_collision_radii, "Show collision radii");
            ui.checkbox(&mut overlays.show_scatter_circles, "Show scatter circles");
            ui.checkbox(&mut overlays.show_movement_vectors, "Show movement vectors");
        });
}

fn draw_debug_overlays(
    mut gizmos: Gizmos,
    state: Option<Res<CoreGameState>>,
    overlays: Res<DebugOverlays>,
    app_state: Res<State<AppState>>,
) {
    let Some(state) = state else { return };

    if *app_state.get() != AppState::Planning && *app_state.get() != AppState::Resolving {
        return;
    }

    for ship in state.0.living_ships() {
        let pos = Vec2::new(ship.position.x, ship.position.y);

        if overlays.show_collision_radii {
            let color = Color::srgba(1.0, 1.0, 0.0, 0.3);
            gizmos.circle_2d(
                Isometry2d::from_translation(pos),
                state.0.config.collision_radius,
                color,
            );
        }

        if overlays.show_movement_vectors {
            let heading_dir = Vec2::from_angle(ship.heading);
            let arrow_end = pos + heading_dir * 30.0;
            gizmos.line_2d(pos, arrow_end, Color::srgba(0.5, 0.5, 1.0, 0.5));
        }
    }
}
