use std::{fs, io::Read, path::PathBuf};

use rand::seq::IndexedRandom;
use rand_sfc::Sfc32;

use crate::assets::ASSETS_DIR;

const P: &str = "quiz.json";

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Quiz {
    correct: Vec<String>,
    incorrect: Vec<String>,
}

impl Quiz {
    pub fn load() -> anyhow::Result<Self> {
        let path = PathBuf::from(ASSETS_DIR).join(P);
        let mut f = fs::File::open(&path)?;

        let mut raw = Vec::new();
        f.read_to_end(&mut raw)?;

        let json: Self = serde_json::from_slice(&raw)?;
        Ok(json)
    }

    pub fn correct_message(&self) -> Option<&str> {
        let mut rng: Sfc32 = rand::make_rng();
        self.correct.choose(&mut rng).map(|msg| msg.as_str())
    }

    pub fn incorrect_message(&self) -> Option<&str> {
        let mut rng: Sfc32 = rand::make_rng();
        self.incorrect.choose(&mut rng).map(|msg| msg.as_str())
    }
}
