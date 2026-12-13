use poise::Command;

mod archive;
mod dice;
mod help;
mod quiz;

pub fn commands() -> Vec<Command<seren_ex::Data, anyhow::Error>> {
    vec![
        dice::ndm(),
        quiz::quiz_normal(),
        quiz::quiz_stat(),
        archive::archive(),
        archive::cleanup(),
    ]
}
