use poise::Command;

mod archive;
mod dice;
mod help;

pub fn commands() -> Vec<Command<seren_ex::Data, anyhow::Error>> {
    vec![
        help::help(),
        dice::ndm(),
        archive::archive(),
        archive::cleanup(),
    ]
}
