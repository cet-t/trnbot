use std::ops::Range;

use hashbrown::HashSet;
use serenity::model::{
    Colour,
    channel::Message,
    colour::colours::{
        branding::{GREEN, RED, YELLOW},
        roles::{DARK_GREY, ORANGE, PURPLE},
    },
    id::UserId,
};

pub const BASE_URL: &str = "https://quiz-works.com/detail";
pub const INDEX_RANGE: Range<i64> = 1..19344;

const DIFF_COLOURS: &[(f32, Colour)] = &[
    (1.5, GREEN),
    (2.0, YELLOW),
    (3.0, ORANGE),
    (4.0, RED),
    (4.5, PURPLE),
];
const DIFF_COLOUR_INSANE: Colour = PURPLE;
const DIFF_COLOUR_INVALID: Colour = DARK_GREY;

pub fn diff_to_colour(diff: Option<f32>) -> Colour {
    let Some(diff) = diff else {
        return DIFF_COLOUR_INVALID;
    };

    for (t, c) in DIFF_COLOURS {
        if *t <= diff {
            return c.to_owned();
        }
    }

    DIFF_COLOUR_INSANE
}

pub struct QuizState {
    pub answers: HashSet<UserId>,
    pub finished: bool,
    pub msg: Message,
}

impl QuizState {
    pub fn new(msg: Message) -> Self {
        Self {
            answers: HashSet::new(),
            finished: false,
            msg,
        }
    }
}
