use chevron_core::{GameState, PlayerActions, PlayerId};

/// Trait for AI players that can choose actions given a game state.
pub trait AiPlayer: Send + Sync {
    fn name(&self) -> &str;
    fn choose_actions(&self, state: &GameState, player: PlayerId) -> PlayerActions;
}
