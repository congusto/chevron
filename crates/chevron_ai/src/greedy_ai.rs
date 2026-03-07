use std::collections::HashMap;

use glam::Vec2;

use chevron_core::{GameState, PlayerActions, PlayerId, ShipAction, ShipId};

use crate::ai::AiPlayer;

pub struct GreedyAi;

impl Default for GreedyAi {
    fn default() -> Self {
        Self
    }
}

impl GreedyAi {
    pub fn new() -> Self {
        Self
    }
}

fn arena_safe_force(
    position: Vec2,
    direction: f32,
    max_force: f32,
    dpf: f32,
    scatter_per_force: f32,
    arena_w: f32,
    arena_h: f32,
) -> f32 {
    let dx = direction.cos();
    let dy = direction.sin();

    let max_dist_x = if dx > 0.001 {
        (arena_w - position.x) / dx
    } else if dx < -0.001 {
        -position.x / dx
    } else {
        f32::MAX
    };
    let max_dist_y = if dy > 0.001 {
        (arena_h - position.y) / dy
    } else if dy < -0.001 {
        -position.y / dy
    } else {
        f32::MAX
    };

    let max_travel = max_dist_x.min(max_dist_y).max(0.0);
    let safe = max_travel / (dpf + scatter_per_force * 1.2);
    safe.min(max_force).max(1.0)
}

impl AiPlayer for GreedyAi {
    fn name(&self) -> &str {
        "greedy"
    }

    fn choose_actions(&self, state: &GameState, player: PlayerId) -> PlayerActions {
        let max_force = state.config.max_force;
        let dpf = state.config.distance_per_force;
        let scat = state.config.scatter_per_force;
        let arena_w = state.config.arena_width;
        let arena_h = state.config.arena_height;
        let enemy_player = PlayerId(if player.0 == 0 { 1 } else { 0 });
        let mut enemies: Vec<_> = state.ships_for_player(enemy_player).collect();
        let mut my_ships: Vec<_> = state.ships_for_player(player).collect();
        let mut actions = HashMap::new();

        if enemies.is_empty() {
            for ship in &my_ships {
                actions.insert(ship.id, ShipAction::Hold);
            }
        } else {
            // Sort both by y for lane-based assignment
            my_ships.sort_by(|a, b| {
                a.position
                    .y
                    .partial_cmp(&b.position.y)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            enemies.sort_by(|a, b| {
                a.position
                    .y
                    .partial_cmp(&b.position.y)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

            // When we outnumber the enemy, target the weakest
            let focus_target = if my_ships.len() > enemies.len() {
                enemies
                    .iter()
                    .min_by(|a, b| a.hp.partial_cmp(&b.hp).unwrap_or(std::cmp::Ordering::Equal))
            } else {
                None
            };

            // Track assignments for direction offset when sharing targets
            let mut target_counts: HashMap<ShipId, u32> = HashMap::new();
            let mut assignments: Vec<(ShipId, Vec2, ShipId)> = Vec::new(); // my_id, my_pos, target_id

            for (i, ship) in my_ships.iter().enumerate() {
                let target = if i < enemies.len() {
                    // 1:1 lane matching
                    enemies[i]
                } else {
                    // Extra ships target weakest enemy
                    focus_target.expect("should have focus target")
                };
                *target_counts.entry(target.id).or_insert(0) += 1;
                assignments.push((ship.id, ship.position, target.id));
            }

            let mut target_processed: HashMap<ShipId, u32> = HashMap::new();
            let enemy_map: HashMap<ShipId, Vec2> =
                enemies.iter().map(|e| (e.id, e.position)).collect();

            for (ship_id, ship_pos, target_id) in &assignments {
                let target_pos = enemy_map[target_id];
                let base_direction = (target_pos - *ship_pos).to_angle();
                let count = target_counts[target_id];
                let processed = target_processed.entry(*target_id).or_insert(0);

                let direction = if count > 1 {
                    let offset_range = 0.8;
                    let step = offset_range / count as f32;
                    let offset = -offset_range / 2.0 + step * (*processed as f32 + 0.5);
                    base_direction + offset
                } else {
                    base_direction
                };
                *processed += 1;

                let force =
                    arena_safe_force(*ship_pos, direction, max_force, dpf, scat, arena_w, arena_h);
                actions.insert(*ship_id, ShipAction::Thrust { direction, force });
            }
        }

        PlayerActions {
            player_id: player,
            actions,
        }
    }
}
