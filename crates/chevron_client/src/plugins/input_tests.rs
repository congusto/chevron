#[cfg(test)]
mod tests {
    use bevy::prelude::*;
    use bevy::input::touch::TouchInput;
    use bevy::input::InputSystem;
    use std::collections::HashMap;
    use chevron_core::{PlayerId, ShipAction, ShipId, GameConfig, GameState, Ship};
    use crate::plugins::input::{InputPlugin, PendingOrders, FlingState, InputSource};
    use crate::CoreGameState;
    use crate::game_mode::GameMode;
    use crate::plugins::lobby_ui::OnlinePlayerId;

    fn setup_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(HierarchyPlugin);
        app.add_plugins(InputPlugin);
        app.init_resource::<GameMode>();
        app.init_resource::<OnlinePlayerId>();

        let mut config = GameConfig::default();
        config.max_force = 100.0;
        let mut state = GameState::new(config);
        // Ensure there is at least one ship for player 0 at a known position
        state.ships = vec![Ship {
            id: ShipId(0),
            owner: PlayerId(0),
            position: glam::Vec2::new(100.0, 100.0).into(),
            heading: 0.0,
            hp: 100.0,
        }];
        app.insert_resource(CoreGameState(state));

        // Setup camera
        app.world_mut().spawn((
            Camera2d,
            Transform::from_xyz(0.0, 0.0, 0.0),
            GlobalTransform::default(),
            Camera {
                viewport: Some(bevy::render::camera::Viewport {
                    physical_position: UVec2::ZERO,
                    physical_size: UVec2::new(1000, 1000),
                    depth: 0.0..1.0,
                }),
                ..default()
            },
        ));

        app
    }

    #[test]
    fn test_touch_fling_to_thrust() {
        let mut app = setup_app();
        app.insert_state(crate::AppState::Planning);

        // Touch start on ship (100, 100 in world is 100, 100 in viewport if camera is at 0,0 and no scaling)
        // Wait, Camera2d by default has 0,0 at center of screen.
        // If viewport is 1000x1000, world 100,100 is viewport 600, 400?
        // Actually Camera2d projection maps world to viewport.
        // Let's just use a simple case where we know the mapping.

        // Send TouchInput events
        app.world_mut().send_event(TouchInput {
            phase: bevy::input::touch::TouchPhase::Started,
            position: Vec2::new(600.0, 400.0), // Should map to 100, 100 in world
            force: None,
            id: 1,
        });

        app.update();

        {
            let fling = app.world().resource::<FlingState>();
            assert!(fling.dragging.is_some());
            let (ship_id, _pos, source) = fling.dragging.unwrap();
            assert_eq!(ship_id, ShipId(0));
            assert_eq!(source, InputSource::Touch(1));
        }

        // Move touch
        app.world_mut().send_event(TouchInput {
            phase: bevy::input::touch::TouchPhase::Moved,
            position: Vec2::new(700.0, 400.0), // Should map to 200, 100 in world
            force: None,
            id: 1,
        });

        app.update();

        // Release touch
        app.world_mut().send_event(TouchInput {
            phase: bevy::input::touch::TouchPhase::Ended,
            position: Vec2::new(700.0, 400.0),
            force: None,
            id: 1,
        });

        app.update();

        {
            let orders = app.world().resource::<PendingOrders>();
            let fling = app.world().resource::<FlingState>();
            assert!(fling.dragging.is_none());
            assert!(orders.orders.contains_key(&ShipId(0)));
            if let Some(ShipAction::Thrust { direction, force }) = orders.orders.get(&ShipId(0)) {
                // drag from 100,100 to 200,100 => dist 100 => force 100/5 = 20
                assert!((*force - 20.0).abs() < 0.1);
                assert!((*direction - 0.0).abs() < 0.1);
            } else {
                panic!("Expected Thrust order");
            }
        }
    }
}
