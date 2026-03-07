use bevy::prelude::*;

use chevron_core::protocol::{ClientMessage, ServerMessage};
use chevron_core::{PlayerActions, PlayerId, ResolvedEvent, TurnResult, resolve_turn};

use crate::game_mode::GameMode;
use crate::plugins::input::PendingOrders;
use crate::plugins::lobby_ui::OnlinePlayerId;
use crate::plugins::network::{NetworkChannel, ServerMessageReceived};
use crate::{AppState, CoreGameState};

pub struct TurnManagerPlugin;

impl Plugin for TurnManagerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LastTurnResult>()
            .init_resource::<ResolveTimer>()
            .init_resource::<OnlineWaitingForServer>()
            .add_observer(handle_turn_confirmed)
            .add_observer(handle_online_server_message)
            .add_systems(
                Update,
                (animate_resolve, draw_collision_flashes).run_if(in_state(AppState::Resolving)),
            )
            .add_systems(
                Update,
                detect_online_disconnect.run_if(in_state(AppState::Planning)),
            );
    }
}

#[derive(Event)]
pub struct TurnConfirmed;

#[derive(Resource, Default)]
pub struct LastTurnResult {
    pub result: Option<TurnResult>,
}

#[derive(Resource, Default)]
pub struct OnlineWaitingForServer(pub bool);

#[derive(Resource)]
pub struct ResolveTimer {
    pub timer: Timer,
}

impl Default for ResolveTimer {
    fn default() -> Self {
        Self {
            timer: Timer::from_seconds(1.0, TimerMode::Once),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_turn_confirmed(
    _trigger: On<TurnConfirmed>,
    state: ResMut<CoreGameState>,
    mut orders: ResMut<PendingOrders>,
    mut last_result: ResMut<LastTurnResult>,
    mut next_state: ResMut<NextState<AppState>>,
    mut resolve_timer: ResMut<ResolveTimer>,
    game_mode: Res<GameMode>,
    network: Res<NetworkChannel>,
    online_player: Res<OnlinePlayerId>,
    mut online_waiting: ResMut<OnlineWaitingForServer>,
) {
    if *game_mode == GameMode::Online {
        // Online mode: send actions to server, wait for result
        let my_id = online_player.0.unwrap_or(PlayerId(0));
        let actions = PlayerActions {
            player_id: my_id,
            actions: orders
                .orders
                .iter()
                .filter(|(id, _)| {
                    state
                        .0
                        .living_ships()
                        .any(|s| s.id == **id && s.owner == my_id)
                })
                .map(|(id, a)| (*id, a.clone()))
                .collect(),
        };
        network.send(ClientMessage::SubmitActions(actions));
        online_waiting.0 = true;
        orders.orders.clear();
        return;
    }

    // Local mode (Hotseat / VsAi): resolve locally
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
            // Defer state application — animation reads old state for start positions
            // and applies new_state only when the timer fires in animate_resolve.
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

#[allow(clippy::too_many_arguments)]
fn handle_online_server_message(
    trigger: On<ServerMessageReceived>,
    current_state: Res<State<AppState>>,
    game_mode: Res<GameMode>,
    _core_state: ResMut<CoreGameState>,
    mut last_result: ResMut<LastTurnResult>,
    mut next_state: ResMut<NextState<AppState>>,
    mut resolve_timer: ResMut<ResolveTimer>,
    mut online_waiting: ResMut<OnlineWaitingForServer>,
    mut orders: ResMut<PendingOrders>,
    online_player: Res<OnlinePlayerId>,
) {
    if *game_mode != GameMode::Online {
        return;
    }

    // Only handle gameplay messages when in Planning or (still in Planning but waiting)
    let app_state = current_state.get();
    if *app_state != AppState::Planning {
        return;
    }

    match &trigger.event().0 {
        ServerMessage::TurnResult(result) => {
            // Defer state application — same as local mode.
            last_result.result = Some(result.clone());
            resolve_timer.timer.reset();
            online_waiting.0 = false;
            orders.orders.clear();
            orders.current_player = online_player.0.unwrap_or(PlayerId(0));
            orders.p0_confirmed = false;
            next_state.set(AppState::Resolving);
        }
        ServerMessage::MatchOver { winner: _ } => {
            online_waiting.0 = false;
            next_state.set(AppState::GameOver);
        }
        ServerMessage::WaitingForOpponent => {
            online_waiting.0 = true;
        }
        ServerMessage::Error { message } => {
            warn!("Server error during match: {message}");
            online_waiting.0 = false;
        }
        _ => {}
    }
}

fn detect_online_disconnect(
    game_mode: Res<GameMode>,
    network: Res<NetworkChannel>,
    online_waiting: Res<OnlineWaitingForServer>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    if *game_mode == GameMode::Online && online_waiting.0 && !network.is_connected() {
        next_state.set(AppState::GameOver);
    }
}

fn animate_resolve(
    time: Res<Time>,
    mut timer: ResMut<ResolveTimer>,
    mut state: ResMut<CoreGameState>,
    last_result: Res<LastTurnResult>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    timer.timer.tick(time.delta());
    if timer.timer.is_finished() {
        // Apply the new game state now that animation is complete.
        if let Some(result) = &last_result.result {
            state.0 = result.new_state.clone();
        }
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

    let progress = timer.timer.fraction();
    let alpha = (1.0 - progress).max(0.0);

    for event in &result.events {
        if let ResolvedEvent::Collision { point, .. } = event {
            let color = Color::srgba(1.0, 1.0, 0.3, alpha);
            let radius = 15.0 + 20.0 * progress;
            let bev_point = Vec2::new(point.x, point.y);
            gizmos.circle_2d(Isometry2d::from_translation(bev_point), radius, color);
        }
        if let ResolvedEvent::ShipDestroyed { ship_id, .. } = event {
            for evt2 in &result.events {
                if let ResolvedEvent::ShipMoved {
                    ship_id: id, to, ..
                } = evt2
                    && *id == *ship_id
                {
                    let color = Color::srgba(1.0, 0.5, 0.0, alpha);
                    let bev_to = Vec2::new(to.x, to.y);
                    gizmos.circle_2d(
                        Isometry2d::from_translation(bev_to),
                        25.0 + 15.0 * progress,
                        color,
                    );
                }
            }
        }
    }
}
