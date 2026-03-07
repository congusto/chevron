use bevy::prelude::*;

#[derive(Resource, Default, Debug, Clone, PartialEq, Eq)]
pub enum GameMode {
    #[default]
    Hotseat,
    VsAi {
        difficulty: AiDifficulty,
    },
    Online,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiDifficulty {
    Random,
    Greedy,
}
