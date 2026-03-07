use std::collections::HashMap;

use glam::Vec2;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use crate::action::{PlayerActions, ShipAction};
use crate::event::{ResolvedEvent, TurnResult};
use crate::math;
use crate::state::{GameState, MatchPhase, Ship};
use crate::types::{PlayerId, ShipId, TurnNumber};

/// Errors that can occur during turn resolution.
#[derive(Debug, thiserror::Error)]
pub enum GameError {
    #[error("invalid action: {0}")]
    InvalidAction(String),
    #[error("unknown ship: {0:?}")]
    UnknownShip(ShipId),
    #[error("ship {ship:?} does not belong to player {claimed_by:?}")]
    WrongPlayer { ship: ShipId, claimed_by: PlayerId },
    #[error("missing action for ship {0:?}")]
    MissingAction(ShipId),
}

/// Per-ship working data used during resolution.
struct ShipResolution {
    ship_id: ShipId,
    owner: PlayerId,
    start_pos: Vec2,
    heading: f32,
    hp: f32,
    mass: f32,
    action: ShipAction,
    /// Force after clamping (0 for Hold, 0 if arena-clamped).
    initial_force: f32,
    /// Final position after scatter + arena clamp (before collision resolution).
    final_pos: Vec2,
    /// Scatter offset applied (Vec2::ZERO for Hold).
    scatter_offset: Vec2,
}

/// Collision record between two ships (the pair with the earliest approach).
struct CollisionRecord {
    idx_a: usize,
    idx_b: usize,
    t_a: f32,
    t_b: f32,
}

/// When two collision points are nearly coincident, compute alignment using
/// the movement direction and the direction from the attacker's start to the
/// collision point. This avoids the numerical instability of normalizing a
/// near-zero vector between two collision points.
fn compute_alignment_at_point(attacker_start: Vec2, attacker_end: Vec2, point: Vec2) -> f32 {
    let movement = attacker_end - attacker_start;
    if movement.length_squared() < 1e-10 {
        return 0.0; // Holding ship: no alignment.
    }
    let move_dir = movement.normalize();
    let to_point = point - attacker_start;
    if to_point.length_squared() < 1e-10 {
        return 1.0; // Collision at start position: direct hit.
    }
    let point_dir = to_point.normalize();
    move_dir.dot(point_dir).max(0.0)
}

/// Resolve a single turn given the current game state, player actions, and RNG seed.
///
/// The resolution is fully deterministic for a given (state, actions, seed) triple.
pub fn resolve_turn(
    state: &GameState,
    actions: &[PlayerActions],
    seed: u64,
) -> Result<TurnResult, GameError> {
    let config = &state.config;

    // Build a map from ShipId -> (PlayerId, &ShipAction) for fast lookup.
    let mut action_map: HashMap<ShipId, (PlayerId, &ShipAction)> = HashMap::new();
    for pa in actions {
        for (ship_id, action) in &pa.actions {
            action_map.insert(*ship_id, (pa.player_id, action));
        }
    }

    // Step 1: Validate actions.
    // Collect living ships sorted by ShipId for deterministic ordering.
    let mut living_ships: Vec<&Ship> = state.living_ships().collect();
    living_ships.sort_by_key(|s| s.id);

    // Check every submitted action references a valid ship owned by the claiming player.
    for pa in actions {
        for ship_id in pa.actions.keys() {
            let ship = state.ships.iter().find(|s| s.id == *ship_id);
            match ship {
                None => return Err(GameError::UnknownShip(*ship_id)),
                Some(s) => {
                    if s.owner != pa.player_id {
                        return Err(GameError::WrongPlayer {
                            ship: *ship_id,
                            claimed_by: pa.player_id,
                        });
                    }
                }
            }
        }
    }

    // Check every living ship has an action.
    for ship in &living_ships {
        if !action_map.contains_key(&ship.id) {
            return Err(GameError::MissingAction(ship.id));
        }
    }

    // Steps 2-4: Compute intended destinations, apply scatter, clamp to arena.
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut resolutions: Vec<ShipResolution> = Vec::with_capacity(living_ships.len());

    for ship in &living_ships {
        let (_player_id, action) = action_map[&ship.id];
        let action = action.clone();

        match &action {
            ShipAction::Thrust { direction, force } => {
                let clamped_force = force.clamp(0.0, config.max_force);
                let intended_dest = math::intended_destination(
                    ship.position,
                    *direction,
                    clamped_force,
                    config.distance_per_force,
                );
                let scatter =
                    math::scatter_offset(clamped_force, config.scatter_per_force, &mut rng);
                let unclamped_pos = intended_dest + scatter;
                let clamped_pos =
                    math::clamp_to_arena(unclamped_pos, config.arena_width, config.arena_height);
                let was_clamped = (clamped_pos - unclamped_pos).length_squared() > 1e-10;

                resolutions.push(ShipResolution {
                    ship_id: ship.id,
                    owner: ship.owner,
                    start_pos: ship.position,
                    heading: ship.heading,
                    hp: ship.hp,
                    mass: ship.mass,
                    action,
                    initial_force: if was_clamped { 0.0 } else { clamped_force },
                    final_pos: clamped_pos,
                    scatter_offset: scatter,
                });
            }
            ShipAction::Hold => {
                resolutions.push(ShipResolution {
                    ship_id: ship.id,
                    owner: ship.owner,
                    start_pos: ship.position,
                    heading: ship.heading,
                    hp: ship.hp,
                    mass: ship.mass,
                    action,
                    initial_force: 0.0,
                    final_pos: ship.position,
                    scatter_offset: Vec2::ZERO,
                });
            }
        }
    }

    // Step 5: Detect collisions (all-pairs).
    let n = resolutions.len();
    let mut collisions: Vec<CollisionRecord> = Vec::new();

    for i in 0..n {
        for j in (i + 1)..n {
            let seg_a = (resolutions[i].start_pos, resolutions[i].final_pos);
            let seg_b = (resolutions[j].start_pos, resolutions[j].final_pos);

            let (t_a, t_b, dist) = math::closest_point_of_approach(seg_a, seg_b);

            if dist <= config.collision_radius {
                collisions.push(CollisionRecord {
                    idx_a: i,
                    idx_b: j,
                    t_a,
                    t_b,
                });
            }
        }
    }

    // For each ship, find its earliest collision (smallest t for that ship).
    let mut earliest_collision: Vec<Option<usize>> = vec![None; n];

    for (col_idx, col) in collisions.iter().enumerate() {
        // Check for ship A.
        let update_a = match earliest_collision[col.idx_a] {
            None => true,
            Some(prev_idx) => {
                let prev = &collisions[prev_idx];
                let prev_t = if prev.idx_a == col.idx_a {
                    prev.t_a
                } else {
                    prev.t_b
                };
                col.t_a < prev_t
            }
        };
        if update_a {
            earliest_collision[col.idx_a] = Some(col_idx);
        }

        // Check for ship B.
        let update_b = match earliest_collision[col.idx_b] {
            None => true,
            Some(prev_idx) => {
                let prev = &collisions[prev_idx];
                let prev_t = if prev.idx_a == col.idx_b {
                    prev.t_a
                } else {
                    prev.t_b
                };
                col.t_b < prev_t
            }
        };
        if update_b {
            earliest_collision[col.idx_b] = Some(col_idx);
        }
    }

    // Derive per-ship collision info from the earliest collision records.
    #[derive(Clone)]
    struct ShipCollisionInfo {
        partner_idx: usize,
        t_self: f32,
    }

    let mut ship_collision: Vec<Option<ShipCollisionInfo>> = vec![None; n];

    for (col_idx, col) in collisions.iter().enumerate() {
        if earliest_collision[col.idx_a] == Some(col_idx) {
            ship_collision[col.idx_a] = Some(ShipCollisionInfo {
                partner_idx: col.idx_b,
                t_self: col.t_a,
            });
        }
        if earliest_collision[col.idx_b] == Some(col_idx) {
            ship_collision[col.idx_b] = Some(ShipCollisionInfo {
                partner_idx: col.idx_a,
                t_self: col.t_b,
            });
        }
    }

    // Steps 6-8: Compute damage and recoil for each unique collision pair.
    let mut processed_pairs: Vec<(usize, usize)> = Vec::new();
    let mut damage_map: HashMap<usize, f32> = HashMap::new();
    let mut recoil_pos: HashMap<usize, Vec2> = HashMap::new();
    let mut collision_partner: HashMap<usize, usize> = HashMap::new();
    let mut collision_events: Vec<ResolvedEvent> = Vec::new();

    // Collect unique pairs.
    for (i, entry) in ship_collision.iter().enumerate() {
        if let Some(info) = entry {
            let a = i.min(info.partner_idx);
            let b = i.max(info.partner_idx);
            if !processed_pairs.contains(&(a, b)) {
                processed_pairs.push((a, b));
            }
        }
    }

    for &(idx_a, idx_b) in &processed_pairs {
        let res_a = &resolutions[idx_a];
        let res_b = &resolutions[idx_b];

        // Get t values for each ship from ship_collision info.
        let t_a = ship_collision[idx_a]
            .as_ref()
            .map(|info| info.t_self)
            .unwrap_or(0.0);
        let t_b = ship_collision[idx_b]
            .as_ref()
            .map(|info| info.t_self)
            .unwrap_or(0.0);

        // Step 6: Remaining force at collision point.
        let path_a = (res_a.final_pos - res_a.start_pos).length();
        let dist_a = t_a * path_a;
        let remaining_a = math::force_decay(res_a.initial_force, dist_a, config.decay_rate);

        let path_b = (res_b.final_pos - res_b.start_pos).length();
        let dist_b = t_b * path_b;
        let remaining_b = math::force_decay(res_b.initial_force, dist_b, config.decay_rate);

        // Step 7: Collision points and alignment.
        let collision_point_a = res_a.start_pos + t_a * (res_a.final_pos - res_a.start_pos);
        let collision_point_b = res_b.start_pos + t_b * (res_b.final_pos - res_b.start_pos);

        // When collision points are very close (segments nearly intersect), the
        // direction between them is numerically unstable. In that case, compute
        // alignment using the direction from the attacker's start to the collision
        // point, which is more meaningful geometrically.
        let cp_dist_sq = (collision_point_a - collision_point_b).length_squared();
        let (align_a_on_b, align_b_on_a) = if cp_dist_sq < 1.0 {
            // Collision points are essentially the same location.
            // Use the midpoint as the collision location for both alignment checks.
            let midpoint = (collision_point_a + collision_point_b) * 0.5;
            let a = compute_alignment_at_point(res_a.start_pos, res_a.final_pos, midpoint);
            let b = compute_alignment_at_point(res_b.start_pos, res_b.final_pos, midpoint);
            (a, b)
        } else {
            let a = math::collision_alignment(
                res_a.start_pos,
                res_a.final_pos,
                collision_point_a,
                collision_point_b,
            );
            let b = math::collision_alignment(
                res_b.start_pos,
                res_b.final_pos,
                collision_point_b,
                collision_point_a,
            );
            (a, b)
        };

        let damage_to_b = remaining_a * align_a_on_b * config.damage_multiplier;
        let damage_to_a = remaining_b * align_b_on_a * config.damage_multiplier;

        // Step 8: Recoil positions.
        let total_force = remaining_a + remaining_b + f32::EPSILON;
        let recoil_ratio_a = remaining_b / total_force;
        let recoil_ratio_b = remaining_a / total_force;

        let mut recoil_dir_a = (collision_point_a - collision_point_b).normalize_or_zero();
        let mut recoil_dir_b = (collision_point_b - collision_point_a).normalize_or_zero();

        // If both ships at same point, push A in its movement direction, B opposite.
        if recoil_dir_a == Vec2::ZERO {
            let move_dir_a = (res_a.final_pos - res_a.start_pos).normalize_or_zero();
            if move_dir_a != Vec2::ZERO {
                recoil_dir_a = move_dir_a;
                recoil_dir_b = -move_dir_a;
            } else {
                let move_dir_b = (res_b.final_pos - res_b.start_pos).normalize_or_zero();
                if move_dir_b != Vec2::ZERO {
                    recoil_dir_b = move_dir_b;
                    recoil_dir_a = -move_dir_b;
                } else {
                    // Both holding at the same point: push apart along arbitrary axis.
                    recoil_dir_a = Vec2::X;
                    recoil_dir_b = -Vec2::X;
                }
            }
        }

        let recoil_dist_a = recoil_ratio_a * config.recoil_multiplier;
        let recoil_dist_b = recoil_ratio_b * config.recoil_multiplier;

        let recoil_a = math::clamp_to_arena(
            collision_point_a + recoil_dir_a * recoil_dist_a,
            config.arena_width,
            config.arena_height,
        );
        let recoil_b = math::clamp_to_arena(
            collision_point_b + recoil_dir_b * recoil_dist_b,
            config.arena_width,
            config.arena_height,
        );

        // Accumulate damage.
        *damage_map.entry(idx_a).or_insert(0.0) += damage_to_a;
        *damage_map.entry(idx_b).or_insert(0.0) += damage_to_b;

        // Store recoil positions.
        recoil_pos.insert(idx_a, recoil_a);
        recoil_pos.insert(idx_b, recoil_b);

        // Track collision partners for destruction events.
        collision_partner.insert(idx_a, idx_b);
        collision_partner.insert(idx_b, idx_a);

        // Collision event uses the midpoint between the two collision points.
        let midpoint = (collision_point_a + collision_point_b) * 0.5;

        collision_events.push(ResolvedEvent::Collision {
            ship_a: res_a.ship_id,
            ship_b: res_b.ship_id,
            point: midpoint,
            damage_to_a,
            damage_to_b,
            recoil_to_a: recoil_a,
            recoil_to_b: recoil_b,
        });
    }

    // Steps 9-10: Apply damage, finalise positions, update headings, build new ships.
    let mut new_ships: Vec<Ship> = Vec::with_capacity(resolutions.len());
    let mut destroyed_ships: Vec<(ShipId, Option<ShipId>)> = Vec::new();
    let mut move_events: Vec<ResolvedEvent> = Vec::new();

    for (idx, res) in resolutions.iter().enumerate() {
        let total_damage = damage_map.get(&idx).copied().unwrap_or(0.0);
        let new_hp = res.hp - total_damage;

        let final_position = if let Some(&rpos) = recoil_pos.get(&idx) {
            rpos
        } else {
            res.final_pos
        };

        let new_heading = match &res.action {
            ShipAction::Thrust { direction, .. } => *direction,
            ShipAction::Hold => res.heading,
        };

        // Emit movement/hold events.
        match &res.action {
            ShipAction::Thrust { .. } => {
                move_events.push(ResolvedEvent::ShipMoved {
                    ship_id: res.ship_id,
                    from: res.start_pos,
                    to: final_position,
                    scatter_offset: res.scatter_offset,
                });
            }
            ShipAction::Hold => {
                move_events.push(ResolvedEvent::ShipHeld {
                    ship_id: res.ship_id,
                });
            }
        }

        if new_hp <= 0.0 {
            destroyed_ships.push((
                res.ship_id,
                collision_partner
                    .get(&idx)
                    .map(|&partner_idx| resolutions[partner_idx].ship_id),
            ));
        } else {
            new_ships.push(Ship {
                id: res.ship_id,
                owner: res.owner,
                position: final_position,
                heading: new_heading,
                hp: new_hp,
                mass: res.mass,
            });
        }
    }

    // Build destruction events.
    let mut destroy_events: Vec<ResolvedEvent> = Vec::new();
    for (ship_id, collider) in &destroyed_ships {
        destroy_events.push(ResolvedEvent::ShipDestroyed {
            ship_id: *ship_id,
            by_collision_with: *collider,
        });
    }

    // Step 11: Check win condition.
    let p0_alive = new_ships.iter().any(|s| s.owner == PlayerId(0));
    let p1_alive = new_ships.iter().any(|s| s.owner == PlayerId(1));

    let new_phase = match (p0_alive, p1_alive) {
        (false, false) => MatchPhase::Draw,
        (false, true) => MatchPhase::Won {
            winner: PlayerId(1),
        },
        (true, false) => MatchPhase::Won {
            winner: PlayerId(0),
        },
        (true, true) => MatchPhase::InProgress,
    };

    // Step 12: Build TurnResult.
    // Event order: held, moved, collisions, destructions.
    let mut final_events: Vec<ResolvedEvent> = Vec::new();

    for e in &move_events {
        if matches!(e, ResolvedEvent::ShipHeld { .. }) {
            final_events.push(e.clone());
        }
    }
    for e in &move_events {
        if matches!(e, ResolvedEvent::ShipMoved { .. }) {
            final_events.push(e.clone());
        }
    }
    final_events.extend(collision_events);
    final_events.extend(destroy_events);

    let new_state = GameState {
        config: config.clone(),
        turn: TurnNumber(state.turn.0 + 1),
        ships: new_ships,
        phase: new_phase,
    };

    Ok(TurnResult {
        turn: state.turn,
        seed,
        events: final_events,
        new_state,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{PlayerActions, ShipAction};
    use crate::config::GameConfig;
    use crate::state::{GameState, MatchPhase};
    use crate::types::{PlayerId, ShipId, TurnNumber};
    use glam::Vec2;
    use std::collections::HashMap;

    /// Helper to build PlayerActions for a single player.
    fn make_actions(player: PlayerId, acts: Vec<(ShipId, ShipAction)>) -> PlayerActions {
        let mut actions = HashMap::new();
        for (id, action) in acts {
            actions.insert(id, action);
        }
        PlayerActions {
            player_id: player,
            actions,
        }
    }

    /// Helper: default game state with 3 ships per player.
    fn default_state() -> GameState {
        GameState::new(GameConfig::default())
    }

    /// Helper: create a 1v1 state with 1 ship per player at given positions.
    fn simple_state(pos_a: Vec2, pos_b: Vec2) -> GameState {
        let config = GameConfig {
            ships_per_player: 1,
            ..GameConfig::default()
        };
        let mut state = GameState::new(config);
        state.ships[0].position = pos_a;
        state.ships[1].position = pos_b;
        state
    }

    /// All ships hold.
    fn all_hold(state: &GameState) -> Vec<PlayerActions> {
        let mut p0_acts = HashMap::new();
        let mut p1_acts = HashMap::new();
        for ship in state.living_ships() {
            let entry = if ship.owner == PlayerId(0) {
                &mut p0_acts
            } else {
                &mut p1_acts
            };
            entry.insert(ship.id, ShipAction::Hold);
        }
        vec![
            PlayerActions {
                player_id: PlayerId(0),
                actions: p0_acts,
            },
            PlayerActions {
                player_id: PlayerId(1),
                actions: p1_acts,
            },
        ]
    }

    // ---- two_ships_thrust_apart ----

    #[test]
    fn two_ships_thrust_apart() {
        let state = simple_state(Vec2::new(400.0, 500.0), Vec2::new(600.0, 500.0));

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: std::f32::consts::PI,
                        force: 30.0,
                    },
                )],
            ),
            make_actions(
                PlayerId(1),
                vec![(
                    ShipId(1),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 30.0,
                    },
                )],
            ),
        ];

        let result = resolve_turn(&state, &actions, 42).unwrap();

        let collisions: Vec<_> = result
            .events
            .iter()
            .filter(|e| matches!(e, ResolvedEvent::Collision { .. }))
            .collect();
        assert!(collisions.is_empty(), "Expected no collisions");

        assert_eq!(result.new_state.ships.len(), 2);

        let ship0 = result
            .new_state
            .ships
            .iter()
            .find(|s| s.id == ShipId(0))
            .unwrap();
        assert!(ship0.position.x < 400.0, "Ship 0 should have moved left");

        let ship1 = result
            .new_state
            .ships
            .iter()
            .find(|s| s.id == ShipId(1))
            .unwrap();
        assert!(ship1.position.x > 600.0, "Ship 1 should have moved right");
    }

    // ---- head_on_collision ----

    #[test]
    fn head_on_collision() {
        // Zero scatter so the collision is guaranteed regardless of seed.
        let config = GameConfig {
            ships_per_player: 1,
            scatter_per_force: 0.0,
            ..GameConfig::default()
        };
        let mut state = GameState::new(config);
        state.ships[0].position = Vec2::new(300.0, 500.0);
        state.ships[1].position = Vec2::new(700.0, 500.0);

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 80.0,
                    },
                )],
            ),
            make_actions(
                PlayerId(1),
                vec![(
                    ShipId(1),
                    ShipAction::Thrust {
                        direction: std::f32::consts::PI,
                        force: 80.0,
                    },
                )],
            ),
        ];

        let result = resolve_turn(&state, &actions, 0).unwrap();

        let col_events: Vec<_> = result
            .events
            .iter()
            .filter(|e| matches!(e, ResolvedEvent::Collision { .. }))
            .collect();
        assert!(
            !col_events.is_empty(),
            "Expected a collision for head-on thrust"
        );

        if let ResolvedEvent::Collision {
            damage_to_a,
            damage_to_b,
            ..
        } = &col_events[0]
        {
            assert!(*damage_to_a > 0.0, "Ship A should take damage");
            assert!(*damage_to_b > 0.0, "Ship B should take damage");
        }
    }

    // ---- ram_a_holding_ship ----

    #[test]
    fn ram_a_holding_ship() {
        // Zero scatter so the ram is guaranteed regardless of seed.
        let config = GameConfig {
            ships_per_player: 1,
            scatter_per_force: 0.0,
            ..GameConfig::default()
        };
        let mut state = GameState::new(config);
        state.ships[0].position = Vec2::new(200.0, 500.0);
        state.ships[1].position = Vec2::new(300.0, 500.0);

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 50.0,
                    },
                )],
            ),
            make_actions(PlayerId(1), vec![(ShipId(1), ShipAction::Hold)]),
        ];

        let result = resolve_turn(&state, &actions, 0).unwrap();

        let col_events: Vec<_> = result
            .events
            .iter()
            .filter(|e| matches!(e, ResolvedEvent::Collision { .. }))
            .collect();
        assert!(
            !col_events.is_empty(),
            "Expected a collision when ramming a holding ship"
        );

        if let ResolvedEvent::Collision {
            damage_to_a,
            damage_to_b,
            ..
        } = &col_events[0]
        {
            assert!(
                *damage_to_a < 1e-6,
                "Holding ship should deal ~0 damage, got {damage_to_a}"
            );
            assert!(
                *damage_to_b > 0.0,
                "Rammer should deal damage to holder, got {damage_to_b}"
            );
        }
    }

    // ---- near_miss ----

    #[test]
    fn near_miss() {
        // Parallel paths 10 units apart — within collision_radius (20) but not intersecting.
        // Zero scatter so the separation is exact.
        let config = GameConfig {
            ships_per_player: 1,
            scatter_per_force: 0.0,
            ..GameConfig::default()
        };
        let mut state = GameState::new(config);
        state.ships[0].position = Vec2::new(100.0, 500.0);
        state.ships[1].position = Vec2::new(100.0, 510.0);

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 20.0,
                    },
                )],
            ),
            make_actions(
                PlayerId(1),
                vec![(
                    ShipId(1),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 20.0,
                    },
                )],
            ),
        ];

        let result = resolve_turn(&state, &actions, 0).unwrap();

        let collisions: Vec<_> = result
            .events
            .iter()
            .filter(|e| matches!(e, ResolvedEvent::Collision { .. }))
            .collect();
        assert!(
            !collisions.is_empty(),
            "Paths within collision_radius should collide"
        );
    }

    // ---- clean_miss ----

    #[test]
    fn clean_miss() {
        let state = simple_state(Vec2::new(100.0, 100.0), Vec2::new(900.0, 900.0));

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 20.0,
                    },
                )],
            ),
            make_actions(
                PlayerId(1),
                vec![(
                    ShipId(1),
                    ShipAction::Thrust {
                        direction: std::f32::consts::PI,
                        force: 20.0,
                    },
                )],
            ),
        ];

        let result = resolve_turn(&state, &actions, 42).unwrap();

        let collisions: Vec<_> = result
            .events
            .iter()
            .filter(|e| matches!(e, ResolvedEvent::Collision { .. }))
            .collect();
        assert!(collisions.is_empty(), "Ships far apart should not collide");
    }

    // ---- arena_boundary_clamp ----

    #[test]
    fn arena_boundary_clamp() {
        let state = simple_state(Vec2::new(950.0, 500.0), Vec2::new(100.0, 500.0));

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 100.0,
                    },
                )],
            ),
            make_actions(PlayerId(1), vec![(ShipId(1), ShipAction::Hold)]),
        ];

        let result = resolve_turn(&state, &actions, 42).unwrap();

        let ship0 = result
            .new_state
            .ships
            .iter()
            .find(|s| s.id == ShipId(0))
            .unwrap();
        assert!(
            ship0.position.x <= 1000.0 && ship0.position.x >= 0.0,
            "Ship should be clamped to arena"
        );
        assert!(
            ship0.position.y <= 1000.0 && ship0.position.y >= 0.0,
            "Ship should be clamped to arena"
        );
    }

    // ---- ship_destruction ----

    #[test]
    fn ship_destruction() {
        // Use zero scatter to guarantee collision: put ships close, thrust directly at target.
        let config = GameConfig {
            ships_per_player: 1,
            scatter_per_force: 0.0,
            ..GameConfig::default()
        };
        let mut state = GameState::new(config);
        state.ships[0].position = Vec2::new(200.0, 500.0);
        state.ships[1].position = Vec2::new(300.0, 500.0);
        state.ships[1].hp = 1.0;

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 80.0,
                    },
                )],
            ),
            make_actions(PlayerId(1), vec![(ShipId(1), ShipAction::Hold)]),
        ];

        let result = resolve_turn(&state, &actions, 77).unwrap();

        let destroyed: Vec<_> = result
            .events
            .iter()
            .filter(|e| matches!(e, ResolvedEvent::ShipDestroyed { .. }))
            .collect();
        assert!(!destroyed.is_empty(), "Ship with 1 HP should be destroyed");

        let ship1 = result.new_state.ships.iter().find(|s| s.id == ShipId(1));
        assert!(
            ship1.is_none(),
            "Destroyed ship should be absent from new state"
        );
    }

    // ---- win_condition ----

    #[test]
    fn win_condition() {
        // Use zero scatter to guarantee collision.
        let config = GameConfig {
            ships_per_player: 1,
            scatter_per_force: 0.0,
            ..GameConfig::default()
        };
        let mut state = GameState::new(config);
        state.ships[0].position = Vec2::new(200.0, 500.0);
        state.ships[1].position = Vec2::new(300.0, 500.0);
        state.ships[1].hp = 1.0;

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 80.0,
                    },
                )],
            ),
            make_actions(PlayerId(1), vec![(ShipId(1), ShipAction::Hold)]),
        ];

        let result = resolve_turn(&state, &actions, 77).unwrap();

        match &result.new_state.phase {
            MatchPhase::Won { winner } => {
                assert_eq!(*winner, PlayerId(0), "Player 0 should win");
            }
            other => panic!("Expected Won phase, got {other:?}"),
        }
    }

    // ---- mutual_destruction ----

    #[test]
    fn mutual_destruction() {
        // Zero scatter so the head-on collision is guaranteed.
        let config = GameConfig {
            ships_per_player: 1,
            scatter_per_force: 0.0,
            ..GameConfig::default()
        };
        let mut state = GameState::new(config);
        state.ships[0].position = Vec2::new(300.0, 500.0);
        state.ships[1].position = Vec2::new(700.0, 500.0);
        state.ships[0].hp = 1.0;
        state.ships[1].hp = 1.0;

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 80.0,
                    },
                )],
            ),
            make_actions(
                PlayerId(1),
                vec![(
                    ShipId(1),
                    ShipAction::Thrust {
                        direction: std::f32::consts::PI,
                        force: 80.0,
                    },
                )],
            ),
        ];

        let result = resolve_turn(&state, &actions, 0).unwrap();

        assert_eq!(result.new_state.phase, MatchPhase::Draw);
        assert!(result.new_state.ships.is_empty());
    }

    // ---- determinism ----

    #[test]
    fn determinism() {
        let state = default_state();

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![
                    (
                        ShipId(0),
                        ShipAction::Thrust {
                            direction: 0.5,
                            force: 60.0,
                        },
                    ),
                    (ShipId(1), ShipAction::Hold),
                    (
                        ShipId(2),
                        ShipAction::Thrust {
                            direction: 1.0,
                            force: 30.0,
                        },
                    ),
                ],
            ),
            make_actions(
                PlayerId(1),
                vec![
                    (
                        ShipId(3),
                        ShipAction::Thrust {
                            direction: 3.14,
                            force: 70.0,
                        },
                    ),
                    (
                        ShipId(4),
                        ShipAction::Thrust {
                            direction: 2.5,
                            force: 40.0,
                        },
                    ),
                    (ShipId(5), ShipAction::Hold),
                ],
            ),
        ];

        let result1 = resolve_turn(&state, &actions, 999).unwrap();
        let result2 = resolve_turn(&state, &actions, 999).unwrap();

        assert_eq!(
            result1, result2,
            "Same inputs + seed must produce identical results"
        );
    }

    // ---- full_match ----

    #[test]
    fn full_match() {
        // Zero scatter + greedy targeting (aim at nearest enemy each turn) guarantees
        // ships always converge and the match terminates. Fixed east/west directions
        // fail because recoil pushes ships past each other and they diverge.
        let config = GameConfig {
            scatter_per_force: 0.0,
            ..GameConfig::default()
        };
        let mut state = GameState::new(config);
        let mut turn_count = 0;
        let max_turns = 50;

        while !state.is_match_over() && turn_count < max_turns {
            let ship_positions: Vec<(ShipId, PlayerId, Vec2)> = state
                .living_ships()
                .map(|s| (s.id, s.owner, s.position))
                .collect();

            let mut p0_acts = HashMap::new();
            let mut p1_acts = HashMap::new();

            for &(id, owner, pos) in &ship_positions {
                // Aim at the nearest enemy.
                let direction = ship_positions
                    .iter()
                    .filter(|&&(_, o, _)| o != owner)
                    .min_by(|&&(_, _, pa), &&(_, _, pb)| {
                        (pa - pos)
                            .length()
                            .partial_cmp(&(pb - pos).length())
                            .unwrap()
                    })
                    .map(|&(_, _, enemy_pos)| (enemy_pos - pos).to_angle())
                    .unwrap_or(0.0);

                let action = ShipAction::Thrust {
                    direction,
                    force: 80.0,
                };

                if owner == PlayerId(0) {
                    p0_acts.insert(id, action);
                } else {
                    p1_acts.insert(id, action);
                }
            }

            let actions = vec![
                PlayerActions {
                    player_id: PlayerId(0),
                    actions: p0_acts,
                },
                PlayerActions {
                    player_id: PlayerId(1),
                    actions: p1_acts,
                },
            ];

            let seed = turn_count as u64 * 1337 + 42;
            let result = resolve_turn(&state, &actions, seed).unwrap();
            state = result.new_state;
            turn_count += 1;
        }

        assert!(
            state.is_match_over(),
            "Greedy ships with zero scatter must converge and end the match (lasted {turn_count} turns)"
        );
        assert!(turn_count >= 1, "Match should last at least 1 turn");
    }

    // ---- recoil_pushes_ships_apart ----

    #[test]
    fn recoil_pushes_ships_apart() {
        // Zero scatter for deterministic collision point.
        // Equal-force head-on collision: each ship pushed ~15 units back → 30 units apart,
        // which is > collision_radius (20). If recoil is wrong, ships stay inside the
        // collision radius and would immediately re-collide next turn.
        let config = GameConfig {
            ships_per_player: 1,
            scatter_per_force: 0.0,
            ..GameConfig::default()
        };
        let mut state = GameState::new(config);
        state.ships[0].position = Vec2::new(450.0, 500.0);
        state.ships[1].position = Vec2::new(550.0, 500.0);

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 60.0,
                    },
                )],
            ),
            make_actions(
                PlayerId(1),
                vec![(
                    ShipId(1),
                    ShipAction::Thrust {
                        direction: std::f32::consts::PI,
                        force: 60.0,
                    },
                )],
            ),
        ];

        let result = resolve_turn(&state, &actions, 0).unwrap();

        let recoils: Vec<_> = result
            .events
            .iter()
            .filter_map(|e| {
                if let ResolvedEvent::Collision {
                    recoil_to_a,
                    recoil_to_b,
                    ..
                } = e
                {
                    Some((*recoil_to_a, *recoil_to_b))
                } else {
                    None
                }
            })
            .collect();

        assert!(!recoils.is_empty(), "Expected a collision");

        let (recoil_a, recoil_b) = recoils[0];
        let dist = (recoil_a - recoil_b).length();

        // Ships must be pushed outside the collision radius so they don't immediately
        // re-collide on the next turn.
        assert!(
            dist > 20.0, // collision_radius
            "Recoil must separate ships beyond collision_radius (20.0), got {dist:.2}"
        );

        // Both final positions must be within the arena.
        assert!(
            recoil_a.x >= 0.0 && recoil_a.x <= 1000.0 && recoil_a.y >= 0.0 && recoil_a.y <= 1000.0,
            "Ship A recoil position out of arena: {recoil_a}"
        );
        assert!(
            recoil_b.x >= 0.0 && recoil_b.x <= 1000.0 && recoil_b.y >= 0.0 && recoil_b.y <= 1000.0,
            "Ship B recoil position out of arena: {recoil_b}"
        );
    }

    // ---- alignment_glancing_hit ----

    #[test]
    fn alignment_glancing_hit() {
        // Zero scatter throughout so collision geometry is exact.
        //
        // Head-on: A moves east directly into B (holding).
        //   movement = (1,0), direction-to-B = (1,0) → alignment = 1.0 → full damage.
        //
        // Perpendicular pass: A moves east past B (holding 10 units north of A's path).
        //   movement = (1,0), direction-to-B at collision = (0,1) → alignment = 0.0 → zero damage.
        //
        // This verifies the alignment factor meaningfully scales damage — not just that
        // two different scenarios differ by some epsilon.
        let config = GameConfig {
            ships_per_player: 1,
            scatter_per_force: 0.0,
            ..GameConfig::default()
        };

        // Head-on: A at (200,500) thrusts east, B holds at (600,500).
        let mut state_headon = GameState::new(config.clone());
        state_headon.ships[0].position = Vec2::new(200.0, 500.0);
        state_headon.ships[1].position = Vec2::new(600.0, 500.0);

        let actions_headon = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 80.0,
                    },
                )],
            ),
            make_actions(PlayerId(1), vec![(ShipId(1), ShipAction::Hold)]),
        ];
        let result_headon = resolve_turn(&state_headon, &actions_headon, 0).unwrap();

        // Perpendicular pass: A moves east, B holds 10 units off A's path — within
        // collision_radius but perpendicular to A's movement direction.
        let mut state_perp = GameState::new(config);
        state_perp.ships[0].position = Vec2::new(200.0, 500.0);
        state_perp.ships[1].position = Vec2::new(600.0, 510.0); // 10 units north of A's path

        let actions_perp = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 80.0,
                    },
                )],
            ),
            make_actions(PlayerId(1), vec![(ShipId(1), ShipAction::Hold)]),
        ];
        let result_perp = resolve_turn(&state_perp, &actions_perp, 0).unwrap();

        let damage_to_b = |result: &TurnResult| -> f32 {
            result
                .events
                .iter()
                .filter_map(|e| {
                    if let ResolvedEvent::Collision { damage_to_b, .. } = e {
                        Some(*damage_to_b)
                    } else {
                        None
                    }
                })
                .sum()
        };

        let headon_damage = damage_to_b(&result_headon);
        let perp_damage = damage_to_b(&result_perp);

        assert!(
            headon_damage > 0.0,
            "Head-on should deal damage, got {headon_damage}"
        );
        // Perpendicular: alignment=0.0, so damage must be exactly 0.
        assert!(
            perp_damage < 1e-6,
            "Perpendicular pass should deal ~0 damage (alignment=0.0), got {perp_damage}"
        );
        assert!(
            headon_damage > perp_damage,
            "Head-on ({headon_damage:.2}) must exceed perpendicular ({perp_damage:.2})"
        );
    }

    // ---- validation error tests ----

    #[test]
    fn error_missing_action() {
        let state = simple_state(Vec2::new(100.0, 500.0), Vec2::new(900.0, 500.0));

        let actions = vec![
            make_actions(PlayerId(0), vec![(ShipId(0), ShipAction::Hold)]),
            make_actions(PlayerId(1), vec![]),
        ];

        let result = resolve_turn(&state, &actions, 42);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("missing action"));
    }

    #[test]
    fn error_unknown_ship() {
        let state = simple_state(Vec2::new(100.0, 500.0), Vec2::new(900.0, 500.0));

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![
                    (ShipId(0), ShipAction::Hold),
                    (ShipId(99), ShipAction::Hold),
                ],
            ),
            make_actions(PlayerId(1), vec![(ShipId(1), ShipAction::Hold)]),
        ];

        let result = resolve_turn(&state, &actions, 42);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("unknown ship"));
    }

    #[test]
    fn error_wrong_player() {
        let state = simple_state(Vec2::new(100.0, 500.0), Vec2::new(900.0, 500.0));

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![
                    (ShipId(0), ShipAction::Hold),
                    (ShipId(1), ShipAction::Hold), // belongs to P1
                ],
            ),
            make_actions(PlayerId(1), vec![(ShipId(1), ShipAction::Hold)]),
        ];

        let result = resolve_turn(&state, &actions, 42);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("does not belong"));
    }

    // ---- misc tests ----

    #[test]
    fn turn_number_increments() {
        let state = simple_state(Vec2::new(100.0, 500.0), Vec2::new(900.0, 500.0));
        assert_eq!(state.turn, TurnNumber(0));

        let actions = all_hold(&state);
        let result = resolve_turn(&state, &actions, 42).unwrap();
        assert_eq!(result.new_state.turn, TurnNumber(1));
    }

    #[test]
    fn hold_ships_stay_put() {
        let state = simple_state(Vec2::new(100.0, 500.0), Vec2::new(900.0, 500.0));
        let pos0 = state.ships[0].position;
        let pos1 = state.ships[1].position;

        let actions = all_hold(&state);
        let result = resolve_turn(&state, &actions, 42).unwrap();

        let new0 = result
            .new_state
            .ships
            .iter()
            .find(|s| s.id == ShipId(0))
            .unwrap();
        let new1 = result
            .new_state
            .ships
            .iter()
            .find(|s| s.id == ShipId(1))
            .unwrap();
        assert_eq!(new0.position, pos0);
        assert_eq!(new1.position, pos1);
    }

    #[test]
    fn heading_updates_on_thrust() {
        let state = simple_state(Vec2::new(100.0, 500.0), Vec2::new(900.0, 500.0));
        let original_heading_1 = state.ships[1].heading;

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 1.23,
                        force: 10.0,
                    },
                )],
            ),
            make_actions(PlayerId(1), vec![(ShipId(1), ShipAction::Hold)]),
        ];

        let result = resolve_turn(&state, &actions, 42).unwrap();

        let new0 = result
            .new_state
            .ships
            .iter()
            .find(|s| s.id == ShipId(0))
            .unwrap();
        let new1 = result
            .new_state
            .ships
            .iter()
            .find(|s| s.id == ShipId(1))
            .unwrap();

        assert!(
            (new0.heading - 1.23).abs() < 1e-6,
            "Heading should update to thrust direction"
        );
        assert_eq!(new1.heading, original_heading_1, "Hold heading unchanged");
    }

    #[test]
    fn force_clamped_silently() {
        let state = simple_state(Vec2::new(100.0, 500.0), Vec2::new(900.0, 500.0));

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![(
                    ShipId(0),
                    ShipAction::Thrust {
                        direction: 0.0,
                        force: 999.0,
                    },
                )],
            ),
            make_actions(PlayerId(1), vec![(ShipId(1), ShipAction::Hold)]),
        ];

        let result = resolve_turn(&state, &actions, 42);
        assert!(result.is_ok(), "Over-max force should be silently clamped");
    }

    // ---- multi_collision_accumulates_damage ----

    #[test]
    fn multi_collision_accumulates_damage() {
        // Two attackers (B from the left, C from the right) both ram A (holding at center).
        // A must take damage from both collisions — verifies the damage accumulation path.
        //
        // Layout (zero scatter, ships_per_player=2):
        //   ShipId(0) = A (P0) holds at (500, 500) with high HP
        //   ShipId(1) = B (P0) thrusts east  from (300, 500) → (700, 500)
        //   ShipId(2) = C (P1) thrusts west  from (700, 500) → (300, 500)
        //   ShipId(3) = D (P1) holds far away — no involvement
        //
        // B and C both have A as their earliest collision (t ≈ 0.5 for each).
        // A's earliest is whichever is processed first, but C still records A as its
        // earliest, producing two distinct collision pairs: (A,B) and (A,C).
        let config = GameConfig {
            ships_per_player: 2,
            scatter_per_force: 0.0,
            ..GameConfig::default()
        };
        let mut state = GameState::new(config);

        for ship in state.ships.iter_mut() {
            match ship.id {
                ShipId(0) => {
                    ship.position = Vec2::new(500.0, 500.0);
                    ship.hp = 1000.0; // survive both hits
                }
                ShipId(1) => ship.position = Vec2::new(300.0, 500.0),
                ShipId(2) => ship.position = Vec2::new(700.0, 500.0),
                ShipId(3) => ship.position = Vec2::new(500.0, 900.0), // bystander, not involved
                _ => {}
            }
        }

        let actions = vec![
            make_actions(
                PlayerId(0),
                vec![
                    (ShipId(0), ShipAction::Hold),
                    (
                        ShipId(1),
                        ShipAction::Thrust {
                            direction: 0.0,
                            force: 80.0,
                        },
                    ),
                ],
            ),
            make_actions(
                PlayerId(1),
                vec![
                    (
                        ShipId(2),
                        ShipAction::Thrust {
                            direction: std::f32::consts::PI,
                            force: 80.0,
                        },
                    ),
                    (ShipId(3), ShipAction::Hold),
                ],
            ),
        ];

        let result = resolve_turn(&state, &actions, 0).unwrap();

        // Collect damage dealt to A across all collision events.
        let damage_to_a: Vec<f32> = result
            .events
            .iter()
            .filter_map(|e| match e {
                ResolvedEvent::Collision {
                    ship_a,
                    ship_b,
                    damage_to_a,
                    damage_to_b,
                    ..
                } => {
                    if *ship_a == ShipId(0) {
                        Some(*damage_to_a)
                    } else if *ship_b == ShipId(0) {
                        Some(*damage_to_b)
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect();

        assert_eq!(
            damage_to_a.len(),
            2,
            "A must appear in exactly 2 collision events (one with B, one with C)"
        );

        let total: f32 = damage_to_a.iter().sum();
        assert!(total > 0.0, "A must take damage from both attackers");

        // A's HP in the new state must reflect the combined damage.
        let a_new = result
            .new_state
            .ships
            .iter()
            .find(|s| s.id == ShipId(0))
            .expect("A should survive (started with 1000 HP)");

        assert!(
            (1000.0 - a_new.hp - total).abs() < 0.01,
            "A's HP reduction ({:.2}) must equal sum of collision damages ({total:.2})",
            1000.0 - a_new.hp
        );
    }
}
