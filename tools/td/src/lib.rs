pub mod agent;
mod category;
pub mod cli;
pub mod data;
#[path = "../../../stow/shared/paper/icons.rs"]
mod icons;
pub mod import;
pub mod improve;
mod scratch;
pub mod state;
pub mod tui;
pub mod urgency;
pub mod work;

pub fn run() -> anyhow::Result<()> {
    cli::run()
}
