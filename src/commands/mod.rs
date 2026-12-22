use poise::Command;

mod archive;
mod danger;
mod dice;
mod holidays;
pub mod quiz;

pub fn commands() -> Vec<Command<seren_ex::Data, anyhow::Error>> {
    vec![
        danger::delete_msg(),
        archive::archive(),
        archive::cleanup(),
        dice::ndm(),
        quiz::quiz_easy(),
        quiz::quiz_normal(),
        quiz::quiz_stat(),
        quiz::quiz_leaderboard(),
        holidays::remain_holidays(),
    ]
}
