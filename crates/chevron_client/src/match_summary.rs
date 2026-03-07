use bevy::prelude::*;

use chevron_core::{PlayerId, ResolvedEvent};

use crate::AppState;
use crate::plugins::turn_manager::LastTurnResult;

#[derive(Resource, Default)]
pub struct MatchSummary {
    pub turns_played: u32,
    pub damage_dealt: [f32; 2],
    pub ships_destroyed: [u8; 2],
    pub winner: Option<PlayerId>,
}

pub struct MatchSummaryPlugin;

impl Plugin for MatchSummaryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MatchSummary>()
            .add_systems(OnEnter(AppState::Resolving), accumulate_stats)
            .add_systems(OnEnter(AppState::Menu), reset_summary);
    }
}

fn accumulate_stats(last_result: Res<LastTurnResult>, mut summary: ResMut<MatchSummary>) {
    let Some(result) = &last_result.result else {
        return;
    };

    summary.turns_played = result.turn.0 + 1;

    for event in &result.events {
        match event {
            ResolvedEvent::Collision {
                ship_a,
                ship_b,
                damage_to_a,
                damage_to_b,
                ..
            } => {
                // damage_to_a was dealt BY ship_b's owner, and vice versa
                let owner_a = result
                    .new_state
                    .ships
                    .iter()
                    .find(|s| s.id == *ship_a)
                    .map(|s| s.owner);
                let owner_b = result
                    .new_state
                    .ships
                    .iter()
                    .find(|s| s.id == *ship_b)
                    .map(|s| s.owner);

                if let Some(owner) = owner_b {
                    summary.damage_dealt[owner.0 as usize] += damage_to_a;
                }
                if let Some(owner) = owner_a {
                    summary.damage_dealt[owner.0 as usize] += damage_to_b;
                }
            }
            ResolvedEvent::ShipDestroyed {
                ship_id,
                by_collision_with,
            } => {
                // The destroyer is the owner of by_collision_with ship
                if let Some(killer_id) = by_collision_with {
                    let killer_owner = result
                        .new_state
                        .ships
                        .iter()
                        .find(|s| s.id == *killer_id)
                        .map(|s| s.owner);
                    if let Some(owner) = killer_owner {
                        summary.ships_destroyed[owner.0 as usize] += 1;
                    }
                } else {
                    // Self-destruction or unknown — attribute to the other player
                    let destroyed_owner = result
                        .new_state
                        .ships
                        .iter()
                        .find(|s| s.id == *ship_id)
                        .map(|s| s.owner);
                    if let Some(owner) = destroyed_owner {
                        let other = if owner.0 == 0 { 1 } else { 0 };
                        summary.ships_destroyed[other] += 1;
                    }
                }
            }
            _ => {}
        }
    }

    // Update winner from the new state
    if let chevron_core::MatchPhase::Won { winner } = &result.new_state.phase {
        summary.winner = Some(*winner);
    } else if let chevron_core::MatchPhase::Draw = &result.new_state.phase {
        summary.winner = None;
    }
}

fn reset_summary(mut summary: ResMut<MatchSummary>) {
    *summary = MatchSummary::default();
}
