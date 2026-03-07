use bevy::prelude::*;

use chevron_core::{PlayerActions, PlayerId, ResolvedEvent, TurnResult, resolve_turn};

use crate::plugins::input::PendingOrders;
use crate::{AppState, CoreGameState};

pub struct TurnManagerPlugin;

impl Plugin for TurnManagerPlugin {
    fn build(&self, app: &mut App) {
        app.add_event::<TurnConfirmed>()
            .add_event::<AnimationComplete>()
            .init_resource::<LastTurnResult>()
            .init_resource::<ResolveTimer>()
            .add_systems(
                Update,
                handle_turn_confirmed.run_if(in_state(AppState::Planning)),
            )
            .add_systems(
                Update,
                (animate_resolve, draw_collision_flashes).run_if(in_state(AppState::Resolving)),
            );
    }
}

#[derive(Event)]
pub struct TurnConfirmed;

#[derive(Event)]
pub struct AnimationComplete;

#[derive(Resource, Default)]
pub struct LastTurnResult {
    pub result: Option<TurnResult>,
}

#[derive(Resource)]
pub struct ResolveTimer {
    pub timer: Timer,
}

impl Default for ResolveTimer {
    fn default() -> Self {
        Self {
            timer: Timer::from_seconds(0.8, TimerMode::Once),
        }
    }
}

fn handle_turn_confirmed(
    mut ev: EventReader<TurnConfirmed>,
    mut state: ResMut<CoreGameState>,
    mut orders: ResMut<PendingOrders>,
    mut last_result: ResMut<LastTurnResult>,
    mut next_state: ResMut<NextState<AppState>>,
    mut resolve_timer: ResMut<ResolveTimer>,
) {
    for _event in ev.read() {
        let seed: u64 = rand::random();

        let actions_p0 = PlayerActions {
            player_id: PlayerId(0),
            actions: orders
                .orders
                .iter()
                .filter(|(id, _)| {
                    state
                        .0
                        .living_ships()
                        .any(|s| s.id == **id && s.owner == PlayerId(0))
                })
                .map(|(id, a)| (*id, a.clone()))
                .collect(),
        };

        let actions_p1 = PlayerActions {
            player_id: PlayerId(1),
            actions: orders
                .orders
                .iter()
                .filter(|(id, _)| {
                    state
                        .0
                        .living_ships()
                        .any(|s| s.id == **id && s.owner == PlayerId(1))
                })
                .map(|(id, a)| (*id, a.clone()))
                .collect(),
        };

        match resolve_turn(&state.0, &[actions_p0, actions_p1], seed) {
            Ok(result) => {
                state.0 = result.new_state.clone();
                last_result.result = Some(result);
                resolve_timer.timer.reset();
                next_state.set(AppState::Resolving);
            }
            Err(e) => {
                warn!("Turn resolution failed: {e}");
            }
        }

        orders.orders.clear();
    }
}

fn animate_resolve(
    time: Res<Time>,
    mut timer: ResMut<ResolveTimer>,
    state: Res<CoreGameState>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    timer.timer.tick(time.delta());
    if timer.timer.finished() {
        if state.0.is_match_over() {
            next_state.set(AppState::GameOver);
        } else {
            next_state.set(AppState::Planning);
        }
    }
}

fn draw_collision_flashes(
    mut gizmos: Gizmos,
    last_result: Res<LastTurnResult>,
    timer: Res<ResolveTimer>,
) {
    let Some(result) = &last_result.result else {
        return;
    };

    // Flash collision points during resolve animation
    let progress = timer.timer.fraction();
    let alpha = (1.0 - progress).max(0.0);

    for event in &result.events {
        if let ResolvedEvent::Collision { point, .. } = event {
            let color = Color::srgba(1.0, 1.0, 0.3, alpha);
            let radius = 15.0 + 20.0 * progress;
            gizmos.circle_2d(Isometry2d::from_translation(*point), radius, color);
        }
        if let ResolvedEvent::ShipDestroyed { ship_id, .. } = event {
            // Find position from move events
            for evt2 in &result.events {
                match evt2 {
                    ResolvedEvent::ShipMoved {
                        ship_id: id, to, ..
                    } if *id == *ship_id => {
                        let color = Color::srgba(1.0, 0.5, 0.0, alpha);
                        gizmos.circle_2d(
                            Isometry2d::from_translation(*to),
                            25.0 + 15.0 * progress,
                            color,
                        );
                    }
                    _ => {}
                }
            }
        }
    }
}
