use bevy::prelude::*;

#[derive(Resource, Default, Debug, Clone, PartialEq, Eq)]
pub enum GameMode {
    #[default]
    Hotseat,
    VsAi {
        difficulty: AiDifficulty,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiDifficulty {
    Random,
    Greedy,
}
