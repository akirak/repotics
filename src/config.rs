//! User settings loaded from the XDG config home.

use std::{
    env,
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};
use serde::Deserialize;

/// The page theme used at startup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    /// Reports whether this theme draws the dark page.
    pub fn is_dark(self) -> bool {
        self == Self::Dark
    }
}

/// The user settings Repotics reads from its TOML file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UserSettings {
    pub theme: Option<ThemeMode>,
    pub editor: Option<String>,
}

impl UserSettings {
    /// Resolves the startup theme from the command line, then the file, then light.
    pub fn effective_theme(&self, command_line: Option<ThemeMode>) -> ThemeMode {
        command_line.or(self.theme).unwrap_or_default()
    }

    /// Resolves the editor command from the file, then the environment, then none.
    pub fn effective_editor(&self, environment: Option<&str>) -> Option<String> {
        nonempty(self.editor.as_deref())
            .or_else(|| nonempty(environment))
            .map(str::to_owned)
    }
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// Loads the user settings from the XDG config home.
pub fn load() -> Result<UserSettings> {
    let Some(path) = config_path() else {
        return Ok(UserSettings::default());
    };
    load_from_path(&path)
}

fn load_from_path(path: &Path) -> Result<UserSettings> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(UserSettings::default()),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("Reading user settings from {}", path.display()));
        }
    };
    parse(&text).with_context(|| format!("Parsing user settings from {}", path.display()))
}

fn parse(text: &str) -> Result<UserSettings> {
    toml::from_str(text).context("Parsing TOML")
}

fn config_path() -> Option<PathBuf> {
    config_path_from(env::var_os("XDG_CONFIG_HOME"), env::var_os("HOME"))
}

fn config_path_from(xdg_config_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    config_dir_from(xdg_config_home, home).map(|dir| dir.join("repotics").join("config.toml"))
}

fn config_dir_from(xdg_config_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    if let Some(dir) = xdg_config_home.filter(|value| !value.is_empty()) {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() {
            return Some(dir);
        }
    }
    home.filter(|value| !value.is_empty())
        .map(|home| PathBuf::from(home).join(".config"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn config_path_uses_xdg_config_home_and_home_fallback() {
        assert_eq!(
            config_path_from(
                Some(OsString::from("/tmp/xdg-config")),
                Some(OsString::from("/home/akira"))
            ),
            Some(PathBuf::from("/tmp/xdg-config/repotics/config.toml"))
        );
        for xdg_config_home in [
            None,
            Some(OsString::new()),
            Some(OsString::from("relative/config")),
        ] {
            assert_eq!(
                config_path_from(xdg_config_home, Some(OsString::from("/home/akira"))),
                Some(PathBuf::from("/home/akira/.config/repotics/config.toml"))
            );
        }
        assert_eq!(config_path_from(None, None), None);
    }

    #[test]
    fn parses_theme_and_rejects_unknown_or_invalid_values() {
        assert_eq!(parse("").unwrap(), UserSettings::default());
        assert_eq!(
            parse("theme = \"light\"\n").unwrap().theme,
            Some(ThemeMode::Light)
        );
        assert_eq!(
            parse("theme = \"dark\"\n").unwrap().theme,
            Some(ThemeMode::Dark)
        );
        assert_eq!(
            parse("editor = \"emacsclient -c\"\n")
                .unwrap()
                .editor
                .as_deref(),
            Some("emacsclient -c")
        );
        assert!(parse("theme = \"blue\"\n").is_err());
        assert!(parse("them = \"dark\"\n").is_err());
    }

    #[test]
    fn effective_theme_prefers_command_line_then_file_then_light() {
        let file = UserSettings {
            theme: Some(ThemeMode::Dark),
            ..Default::default()
        };
        assert_eq!(
            file.effective_theme(Some(ThemeMode::Light)),
            ThemeMode::Light
        );
        assert_eq!(file.effective_theme(None), ThemeMode::Dark);
        assert_eq!(
            UserSettings::default().effective_theme(None),
            ThemeMode::Light
        );
    }

    #[test]
    fn effective_editor_prefers_file_then_environment_then_none() {
        let file = UserSettings {
            editor: Some("code --wait".to_string()),
            ..Default::default()
        };
        assert_eq!(
            file.effective_editor(Some("emacsclient -c")),
            Some("code --wait".to_string())
        );
        assert_eq!(
            UserSettings::default().effective_editor(Some("emacsclient -c")),
            Some("emacsclient -c".to_string())
        );
        assert_eq!(UserSettings::default().effective_editor(None), None);

        let blank = UserSettings {
            editor: Some("  ".to_string()),
            ..Default::default()
        };
        assert_eq!(
            blank.effective_editor(Some("emacsclient")),
            Some("emacsclient".to_string())
        );
    }

    #[test]
    fn load_from_path_reads_a_file_and_ignores_a_missing_one() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("repotics-config-{}-{nanos}", std::process::id()));

        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");

        assert_eq!(load_from_path(&path).unwrap(), UserSettings::default());

        fs::write(&path, "theme = \"dark\"\neditor = \"emacsclient\"\n").unwrap();
        let loaded = load_from_path(&path).unwrap();
        assert_eq!(loaded.theme, Some(ThemeMode::Dark));
        assert_eq!(loaded.editor.as_deref(), Some("emacsclient"));

        fs::write(&path, "theme = \"blue\"\n").unwrap();
        assert!(load_from_path(&path).is_err());

        fs::remove_dir_all(&dir).unwrap();
    }
}
