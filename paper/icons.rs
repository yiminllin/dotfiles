use std::{collections::HashMap, env, fs, path::PathBuf, sync::LazyLock};

type Catalog = HashMap<String, HashMap<String, String>>;

static DEFAULT: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!(".config/paper/icons.json"))
        .expect("valid Paper icon catalog")
});

static INSTALLED: LazyLock<Catalog> = LazyLock::new(|| {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .and_then(|config| fs::read(config.join("paper/icons.json")).ok())
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
});

pub fn icon(category: &str, name: &str) -> &'static str {
    INSTALLED
        .get(category)
        .and_then(|group| group.get(name))
        .filter(|glyph| glyph.chars().count() == 1 && !glyph.chars().any(char::is_whitespace))
        .map(String::as_str)
        .unwrap_or_else(|| DEFAULT[category][name].as_str())
}
