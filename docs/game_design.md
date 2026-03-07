# Game Design — Chevron: Space Ram

## Overview

Chevron is a simultaneous-turn tactical game where players command fleets of chevron-shaped spaceships on a 2D arena. All players issue orders secretly, then all movement resolves at once. The objective is to ram enemy ships, depleting their hit points through kinetic impacts. The last player with surviving ships wins the match.

The core tension: **thrust is both your weapon and your liability.** More thrust means more speed and harder hits, but also more positional uncertainty. Conservative movement is precise but weak. Aggressive movement is devastating but unpredictable.

The secondary tension: **approach angle matters.** A clean nose-on ram is far more damaging than a glancing sideswipe. The chevron shape isn't just cosmetic — the pointy end is the dangerous end.

## Core Concepts

### Ships

Each ship is a chevron-shaped vessel with the following attributes:

| Attribute | Description |
|---|---|
| `hp` | Hit points. Ship is destroyed at 0. Starting value: **100** |
| `position` | 2D coordinate (Vec2) on the arena |
| `heading` | Direction the chevron is pointing (radians) |
| `mass` | Affects collision recoil. All ships start with equal mass: **1.0** |

Ships have no persistent velocity between turns — they are stationary until given a thrust order. This keeps the mental model clean: each turn is a fresh decision, not a momentum-management puzzle.

### The Arena

A bounded 2D rectangular space. Ships that would move outside the arena are clamped to the boundary and lose all remaining force (they "crash into the wall" and stop). The arena should be sized so that ships can cross roughly half of it in one high-thrust move — this means most engagements happen over 2-4 turns of approach.

Suggested starting dimensions: **1000 × 1000** units, with ships starting on opposite edges.

### Turns

Each turn follows this sequence:

1. **Order Phase** — All players simultaneously (and secretly) assign one `ShipAction` to each of their living ships.
2. **Lock Phase** — The server collects all actions and generates the turn's RNG seed.
3. **Resolution Phase** — All movement is simulated simultaneously in a single deterministic step using the shared `chevron_core` resolver.
4. **Result Phase** — The server broadcasts the resolved events (movements, collisions, damage, destructions) and the updated game state to all players.

There is no real-time element. Players can take as long as they want to issue orders (with an optional configurable turn timer for competitive play).

## Input: The Fling

Orders are issued via a **click-and-drag "fling" gesture**. The player clicks on a ship, drags in the desired direction, and releases. A single gesture captures both direction and force:

- **Direction**: the angle from the ship to the drag endpoint.
- **Force**: proportional to the drag distance. A short drag = low force. A long drag = high force (capped at `MAX_FORCE`).

### Visual Feedback During Fling

As the player drags, the UI displays real-time feedback:

1. **Direction line**: a line from the ship to the cursor, showing the intended thrust vector.
2. **Intended destination marker**: a dot or crosshair at the projected landing point (`position + direction * force * DISTANCE_PER_FORCE`).
3. **Scatter cone / circle**: a translucent circle around the intended destination whose radius grows with force (`force * SCATTER_PER_FORCE`). This is the region where the ship *could* end up. At low force, the circle is tiny (precise). At high force, it's large (uncertain). This is the single most important piece of UI feedback — it makes the risk/reward of force immediately visceral.
4. **Force meter**: a small bar or number near the cursor showing the current force value and the corresponding scatter radius.
5. **Colour gradient**: the direction line shifts colour as force increases — e.g., green (precise) through yellow to red (wild) — reinforcing the uncertainty tradeoff.

Right-click or press H to set a ship to "Hold" (stay in place).

Once all ships have orders, a "Confirm" button (or Enter key) locks in the turn. In hotseat mode, the screen transitions to the other player. In online mode, the orders are sent to the server.

## Actions

Each ship receives exactly one action per turn:

```rust
enum ShipAction {
    Thrust {
        direction: f32,     // radians, absolute heading
        force: f32,         // 0.0 to MAX_FORCE (e.g., 100.0)
    },
    Hold,                   // stay in place, do nothing
}
```

### `Thrust`

The ship attempts to move in the given direction with the given force. Two things happen:

1. **Movement**: The ship moves along the direction vector. The *intended distance* is proportional to force: `intended_distance = force * DISTANCE_PER_FORCE` (e.g., `force=100` → `intended_distance=500` units).

2. **Positional Scatter**: The *actual* landing position is offset from the intended position by a random scatter amount. The scatter radius is proportional to force: `scatter_radius = force * SCATTER_PER_FORCE` (e.g., `force=100` → scatter within a `±150` unit radius). The actual offset is sampled uniformly from a circle of that radius using the turn's seeded RNG. Low force = precise. High force = wild.

After resolving the final position, the ship's heading is updated to match the thrust direction.

### `Hold`

The ship stays exactly where it is. No scatter. No heading change. It is still vulnerable to being rammed. A holding ship has 0 remaining force for damage purposes — it's a sitting duck, but at least it knows exactly where it is.

## Force & Damage

### Remaining Force (Decay)

When a ship thrusts, its force **decays over the path it travels.** The remaining force at any point along its trajectory determines how much damage it would deal if it collides with something at that point.

The decay function is **inverse square root** (slow initial decay, then flattening):

```
remaining_force(distance_traveled) = initial_force / sqrt(1 + distance_traveled * DECAY_RATE)
```

Where `DECAY_RATE` is a tuning constant (suggested starting value: **0.01**).

This produces the following behaviour:

| Scenario | Remaining Force | Tactical Implication |
|---|---|---|
| Short-range, high thrust | Very high | Devastating ram — but scattered landing |
| Long-range, high thrust | Moderate | Reaches far targets but hits softer |
| Short-range, low thrust | Low | Precise positioning, weak ram |
| Long-range, low thrust | Very low | Barely a nudge on arrival |

**Why inverse sqrt instead of alternatives:**

- **Linear decay** (`force - k*distance`): Too punishing at range, force hits zero and goes negative, needs clamping. Not interesting.
- **Exponential decay** (`force * e^(-k*distance)`): Drops too fast — long-range rams become meaningless. The game becomes purely about point-blank engagements.
- **Logarithmic decay** (`force - ln(1 + k*distance)`): Goes negative at large distances, requires clamping. Creates hard cutoff that feels arbitrary.
- **Inverse sqrt** (`force / sqrt(1 + k*distance)`): Good middle ground. Close rams are clearly superior, but long-range isn't hopeless. Asymptotically approaches zero but never reaches it — no clamping needed. Creates interesting positional tension.

Recommendation: implement the decay function as a configurable strategy pattern so you can A/B test with AI self-play.

### Collision Detection

During the resolution phase, all ship trajectories are computed simultaneously. The resolver checks for **path intersections** — not just final-position overlap.

Each ship's movement is modelled as a line segment from start position to (scattered) final position. The collision check:

1. For every pair of ships (including friendly pairs), check if their movement segments come within `COLLISION_RADIUS` of each other (suggested: **20** units — roughly ship size).
2. If two segments intersect or pass within collision radius, find the **closest point of approach** along both segments.
3. Both ships take damage based on the *other* ship's remaining force at the collision point, modified by alignment (see below).
4. Both ships experience **recoil** from the collision point (see below).
5. If multiple collisions would occur for a single ship, resolve the **earliest** collision (closest to start of path) first.

### Damage Calculation: Alignment Matters

Damage is not just about remaining force — it's about **how cleanly the hit connects.** A head-on ram deals full damage. A glancing sideswipe deals much less.

The alignment factor is computed from the dot product of the attacker's movement direction and the direction toward the target at the collision point:

```
movement_dir = normalize(attacker_end - attacker_start)
to_target_dir = normalize(target_collision_point - attacker_collision_point)
alignment = max(0.0, dot(movement_dir, to_target_dir))
```

This gives:
- `alignment ≈ 1.0` for a direct head-on ram (movement vector points straight at the target)
- `alignment ≈ 0.5` for a ~60° glancing angle
- `alignment ≈ 0.0` for perpendicular or diverging paths (passing by, not hitting)

The final damage formula:

```
damage_dealt = opponent_remaining_force * alignment * DAMAGE_MULTIPLIER
```

**Tactical implications:**
- Charging directly at an enemy maximises damage, but also makes you predictable.
- Angled approaches are safer (less damage taken if the enemy also rams you) but deal less damage.
- A ship thrusting *past* an enemy (perpendicular path) barely damages it even at high force — you need to be pointed at your target.
- The chevron shape is mechanically meaningful: the "nose" of the ship is the business end.

A holding ship has 0 remaining force, so it deals no damage when rammed (but still takes full damage from the rammer's aligned force).

### Collision Recoil

When two ships collide, they don't just stop — they **bounce apart.** Both ships are pushed away from the collision point based on the relative force and mass.

```
// For ship A colliding with ship B:
force_ratio_on_a = b_remaining_force / (a_remaining_force + b_remaining_force + EPSILON)
recoil_direction_a = normalize(a_collision_point - b_collision_point)
recoil_distance_a = force_ratio_on_a * RECOIL_MULTIPLIER

a_final_position = a_collision_point + recoil_direction_a * recoil_distance_a
```

Where `RECOIL_MULTIPLIER` is a tuning constant (suggested: **30.0**).

If one ship has much more remaining force than the other, the lighter-force ship gets pushed further. Two equal-force ships bounce apart equally. A holding ship (0 force) gets pushed maximally.

**Recoil positions are clamped to the arena bounds.** Recoil does not cause additional collisions (keep it simple for V1 — chain collisions could be a future feature).

**Tactical implications:**
- Ramming an enemy pushes them somewhere new. You can ram ships into walls or into unfavourable positions.
- Being rammed repositions you — next turn, you're somewhere you didn't plan to be.
- Head-on mutual rams result in both ships bouncing backward roughly equally, creating distance.
- A high-force ram into a holding target sends the target flying while the rammer barely moves.

### Ship Destruction

When a ship's HP reaches 0 or below, it is destroyed. Destroyed ships are removed from play immediately. Their debris does not affect future turns (keep it simple for now).

## Match Structure

### Setup

- **Players**: 2 (expandable to more later)
- **Ships per player**: 3 (configurable)
- **Starting positions**: Ships are placed in a line formation along each player's edge of the arena, evenly spaced.

### Win Condition

A player wins when all opposing ships are destroyed. If both players lose their last ships on the same turn (mutual destruction), the match is a draw.

### Match Flow

```
1. Players connect to server and join lobby
2. Server creates match, assigns player IDs
3. Server sends initial GameState to both players
4. Loop:
   a. Both players submit actions for all their ships (fling input / AI)
   b. Server generates turn seed
   c. Server resolves turn using chevron_core
   d. Server broadcasts TurnResult to both players
   e. If win/draw condition met → match over
5. Server sends MatchOver message
```

## AI Players

AI players interact with the game through the exact same interface as human players — they receive a `GameState` and produce a `Vec<ShipAction>`. This is the "silver lever" design: AI and human inputs are indistinguishable at the protocol level.

### AI Self-Play

AI-vs-AI matches run without any server or rendering:

```rust
let mut state = GameState::new(config);
let mut rng = ChaCha8Rng::seed_from_u64(match_seed);

loop {
    let actions_p1 = ai_1.choose_actions(&state, &mut rng);
    let actions_p2 = ai_2.choose_actions(&state, &mut rng);
    let seed = rng.next_u64();
    let result = resolve_turn(&state, &actions_p1, &actions_p2, seed);
    state = result.new_state;
    if state.is_match_over() { break; }
}
```

This loop runs in milliseconds. You can simulate thousands of matches per second for balance testing, AI training, or fuzz-testing the game logic.

### AI Difficulty Tiers (Future)

| Tier | Strategy |
|---|---|
| **Random** | Random thrust direction and force each turn. Useful as a baseline. |
| **Greedy** | Always thrust toward the nearest enemy at max force. Aggressive but predictable. |
| **Cautious** | Moderate force, tries to maintain optimal ramming distance. Avoids mutual destruction. |
| **Tactical** | Evaluates multiple move options, considers scatter probability and alignment angles, avoids being rammed while setting up clean nose-on rams. |

Start with Random and Greedy. They are trivial to implement and immediately useful for testing.

## Tuning Constants (Starting Values)

All of these should be defined in a `GameConfig` struct that can be serialized/deserialized, making it easy to experiment:

| Constant | Value | Description |
|---|---|---|
| `MAX_FORCE` | 100.0 | Maximum thrust force per action |
| `DISTANCE_PER_FORCE` | 5.0 | Units of intended distance per unit of force |
| `SCATTER_PER_FORCE` | 1.5 | Scatter radius per unit of force |
| `DECAY_RATE` | 0.01 | Force decay constant for remaining-force calculation |
| `COLLISION_RADIUS` | 20.0 | Distance threshold for collision detection |
| `DAMAGE_MULTIPLIER` | 1.0 | Scales remaining force × alignment into HP damage |
| `RECOIL_MULTIPLIER` | 30.0 | Scales collision force ratio into recoil distance |
| `SHIP_STARTING_HP` | 100.0 | Initial hit points per ship |
| `SHIPS_PER_PLAYER` | 3 | Number of ships each player controls |
| `ARENA_WIDTH` | 1000.0 | Arena horizontal extent |
| `ARENA_HEIGHT` | 1000.0 | Arena vertical extent |

## Visual Design Notes (for client implementation)

- Ships are **chevron/arrow shapes** pointing in their heading direction. Player 1 in one colour (blue family), Player 2 in another (red family).
- During the **order phase**, the fling UI shows: direction line, intended destination marker, scatter circle, force meter with colour gradient (green → yellow → red).
- During the **result phase**: ships animate along their paths, collision points flash with an impact effect, recoil pushes are shown as a secondary slide animation after the impact.
- **Movement paths** are shown as dashed lines from start to end position during playback.
- **HP bars** float above each ship, scaling with remaining HP.
- **Destroyed ships** fade out or show a brief explosion effect.
- The arena has a subtle **starfield or dot grid** background for spatial reference.

## Future Exploration: Angle Uncertainty

The current design uses **positional scatter** — the ship's landing *position* deviates from the intended point. An alternative model worth exploring in V2 is **angle uncertainty**, where the ship's *heading itself* deviates:

```
actual_angle = intended_angle ± (force * ANGLE_UNCERTAINTY_COEFFICIENT)
```

In this model, the ship always travels the full intended distance but might veer off course. The trajectory itself becomes the uncertain element rather than the endpoint.

**Why this is interesting and worth revisiting:**

- **Thematic fit**: at high thrust, your engines are burning wild and your heading drifts. This feels more physically intuitive than "you arrive in roughly the right area but randomly offset."
- **Different tactical texture**: with positional scatter, you can line up a perfect angle on a target and just overshoot/undershoot. With angle scatter, your heading itself is unreliable — you might veer into something you weren't aiming at, creating unintended collisions and chaotic emergent moments.
- **Interaction with alignment damage**: since damage now depends on approach angle, angle uncertainty would directly affect damage output, not just positioning. A ship with angle scatter might deliver a glancing blow instead of a head-on ram, even if it reaches the right distance. This creates a tighter coupling between the uncertainty mechanic and the damage model.
- **Visual clarity**: a scatter cone radiating from the ship (possible heading angles) might be easier to reason about than a circle at the destination, especially at long range where the circle could be huge and abstract.

**Why we're starting with positional scatter instead:**

- Simpler to implement and test.
- Easier to visualise (circle at destination vs. cone of possible headings).
- Decoupled from the damage system — you can tune scatter and alignment damage independently.
- Less chaotic in early playtesting when the core loop is still being validated.

The `GameConfig` struct should be designed with the option to add `angle_scatter_coefficient` later. The resolver could support both scatter models as a configurable strategy. Run AI self-play comparisons between the two models once V1 is stable.

## Future Expansion Ideas (Out of Scope for V1)

- **Angle uncertainty**: alternative scatter model (see section above)
- **Chain collisions**: recoil can trigger secondary collisions
- **Shields**: absorb a fixed amount of damage, recharge when holding
- **Ship types**: light (fast, fragile, low mass), heavy (slow, tanky, high mass), standard
- **Terrain**: asteroids that block movement or cause collisions
- **Fog of war**: limited sensor range, can't see distant enemy positions
- **More players**: free-for-all or team-based with 3-4 players
- **Abilities**: EMP (disable a ship for a turn), afterburner (boost force with no scatter penalty), etc.
- **Tip damage bonus**: extra damage when the collision point is near the chevron's nose
