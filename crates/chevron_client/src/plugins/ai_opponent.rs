use bevy::prelude::*;

use chevron_ai::{AiPlayer, GreedyAi, RandomAi};
use chevron_core::PlayerId;

use crate::game_mode::{AiDifficulty, GameMode};
use crate::plugins::input::PendingOrders;
use crate::plugins::turn_manager::TurnConfirmed;
use crate::{AppState, CoreGameState};

pub struct AiOpponentPlugin;

impl Plugin for AiOpponentPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(AiThinkTimer(Timer::from_seconds(0.4, TimerMode::Once)))
            .insert_resource(AiThinking(false))
            .add_systems(Update, ai_think_system.run_if(in_state(AppState::Planning)));
    }
}

#[derive(Resource)]
pub struct AiThinkTimer(pub Timer);

#[derive(Resource)]
pub struct AiThinking(pub bool);

fn ai_think_system(
    time: Res<Time>,
    game_mode: Res<GameMode>,
    mut orders: ResMut<PendingOrders>,
    state: Res<CoreGameState>,
    mut timer: ResMut<AiThinkTimer>,
    mut thinking: ResMut<AiThinking>,
    mut commands: Commands,
) {
    let GameMode::VsAi { difficulty } = *game_mode else {
        return;
    };

    // Only act when it's P1's turn (after P0 confirms)
    if !orders.p0_confirmed || orders.current_player != PlayerId(1) {
        thinking.0 = false;
        return;
    }

    // Start thinking timer on first frame
    if !thinking.0 {
        thinking.0 = true;
        timer.0.reset();
        return;
    }

    timer.0.tick(time.delta());
    if !timer.0.is_finished() {
        return;
    }

    // Generate AI actions
    let ai: Box<dyn AiPlayer> = match difficulty {
        AiDifficulty::Random => Box::new(RandomAi::new(rand::random::<u64>())),
        AiDifficulty::Greedy => Box::new(GreedyAi::new()),
    };
    let actions = ai.choose_actions(&state.0, PlayerId(1));

    // Store AI orders
    for (ship_id, action) in actions.actions {
        orders.orders.insert(ship_id, action);
    }

    thinking.0 = false;
    commands.trigger(TurnConfirmed);
}
