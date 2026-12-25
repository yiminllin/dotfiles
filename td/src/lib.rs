pub mod agent;
pub mod cli;
pub mod data;
#[path = "../../paper/icons.rs"]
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
