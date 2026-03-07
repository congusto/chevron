use bevy::prelude::*;

use crate::CoreGameState;

pub struct ArenaPlugin;

impl Plugin for ArenaPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, draw_arena);
    }
}

fn draw_arena(mut gizmos: Gizmos, state: Res<CoreGameState>) {
    let w = state.0.config.arena_width;
    let h = state.0.config.arena_height;
    let border_color = Color::srgba(0.3, 0.3, 0.4, 1.0);

    // Arena boundary rectangle
    gizmos.rect_2d(
        Isometry2d::from_translation(Vec2::new(w / 2.0, h / 2.0)),
        Vec2::new(w, h),
        border_color,
    );

    // Grid dots every 100 units
    let dot_color = Color::srgba(0.15, 0.15, 0.2, 0.5);
    let step = 100.0;
    let mut x = step;
    while x < w {
        let mut y = step;
        while y < h {
            gizmos.circle_2d(
                Isometry2d::from_translation(Vec2::new(x, y)),
                1.5,
                dot_color,
            );
            y += step;
        }
        x += step;
    }
}
