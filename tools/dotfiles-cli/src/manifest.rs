use crate::{Result, Setup};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub system: System,
    pub minimal: System,
    #[serde(default)]
    pub optional: std::collections::BTreeMap<String, System>,
    pub tools: Tools,
    pub stow: Stow,
    pub doctor: Doctor,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct System {
    pub apt: Vec<String>,
    pub optional_apt: Vec<String>,
    pub dnf: Vec<String>,
    pub brew: Vec<String>,
    pub cask: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tools {
    pub cargo: Vec<String>,
    pub uv: Vec<String>,
    pub go: Vec<String>,
    pub cargo_local: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stow {
    pub full: Vec<String>,
    pub minimal: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Doctor {
    pub common: Vec<String>,
    pub full: Vec<String>,
}

impl Manifest {
    pub fn load() -> Result<Self> {
        let manifest: Self = toml::from_str(&std::fs::read_to_string("setup.toml")?)?;
        for name in manifest.stow.full.iter().chain(&manifest.stow.minimal) {
            if !name.starts_with(char::is_alphanumeric)
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
            {
                return Err(format!("invalid Stow package: {name}").into());
            }
        }
        Ok(manifest)
    }

    pub fn system(&self, setup: Setup) -> &System {
        match setup {
            Setup::Full => &self.system,
            Setup::Minimal => &self.minimal,
        }
    }
}
