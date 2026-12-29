use super::Options;
use lastwar::targeting::{Policy, Priority};
use nsh_core::element::Appearance;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}
impl Mode {
    pub fn appearance(self) -> Appearance {
        match self {
            Self::System => Appearance::System,
            Self::Light => Appearance::Light,
            Self::Dark => Appearance::Dark,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
enum Bounce {
    #[default]
    Fewer,
    More,
    Full,
}

/// Only the template for new sessions is persisted. PIDs, titles and input paths stay in memory.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub mode: Mode,
    limit: usize,
    bounce: Bounce,
    nearest: bool,
    lines: bool,
    shots: bool,
    hide_when_firing: bool,
    advice: bool,
    positions: bool,
    targets: bool,
    walls: bool,
    preview: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self::new(Mode::System, Options::default())
    }
}
impl Preferences {
    pub fn new(mode: Mode, o: Options) -> Self {
        Self {
            mode,
            limit: o.policy.limit.min(24),
            nearest: o.policy.nearest,
            bounce: match o.policy.priority {
                Priority::Fewer => Bounce::Fewer,
                Priority::More => Bounce::More,
                Priority::Full => Bounce::Full,
            },
            lines: o.lines,
            shots: o.shots,
            hide_when_firing: o.hide_when_firing,
            advice: o.advice,
            positions: o.positions,
            targets: o.targets,
            walls: o.walls,
            preview: o.preview,
        }
    }
    pub fn options(self) -> Options {
        Options {
            policy: Policy {
                limit: self.limit.min(24),
                nearest: self.nearest,
                priority: match self.bounce {
                    Bounce::Fewer => Priority::Fewer,
                    Bounce::More => Priority::More,
                    Bounce::Full => Priority::Full,
                },
            },
            lines: self.lines,
            shots: self.shots,
            hide_when_firing: self.hide_when_firing,
            advice: self.advice,
            positions: self.positions,
            targets: self.targets,
            walls: self.walls,
            preview: self.preview,
        }
    }
    fn path() -> io::Result<PathBuf> {
        nsh_core::element::data_dir()
            .map(|dir| dir.join("preferences.json"))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "无法定位应用数据目录"))
    }
    pub fn read() -> io::Result<Self> {
        match fs::read(Self::path()?) {
            Ok(bytes) => Self::decode(&bytes),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err),
        }
    }
    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let p: Self = serde_json::from_slice(bytes)?;
        Ok(Self::new(p.mode, p.options()))
    }
    pub fn save(&self) -> io::Result<()> {
        let path = Self::path()?;
        self.write_to(&path)
    }
    fn write_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?
        }
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temp, path)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reload_preferences_and_normalize_invalid_limits() {
        let input = br#"{"limit":123,"nearest":true,"bounce":"Full","mode":"Dark","walls":true}"#;
        let before = Preferences::decode(input).unwrap();
        let loaded = Preferences::decode(&serde_json::to_vec(&before).unwrap()).unwrap();
        let o = loaded.options();
        assert_eq!(o.policy.limit, 24);
        assert!(o.policy.nearest && o.walls && o.policy.priority == Priority::Full);
        assert_eq!(loaded.mode.appearance(), Appearance::Dark);
        assert!(Preferences::decode(b"{").is_err());
    }
    #[test]
    fn theme_has_complete_contrasting_roles() {
        let (t, errors) = nsh_base::Theme::from_json_lenient(include_str!("theme.json")).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        for (surface, ink) in [
            (t.background, t.foreground),
            (t.primary, t.primary_foreground),
            (t.card, t.primary),
            (t.background, t.muted_foreground),
            (t.card, t.muted_foreground),
            (t.accent, t.accent_foreground),
            (t.sidebar, t.sidebar_foreground),
            (t.sidebar_accent, t.sidebar_accent_foreground),
            (t.chart_5, t.chart_1),
            (t.chart_5, t.chart_2),
            (t.chart_5, t.chart_3),
            (t.chart_5, t.chart_4),
        ] {
            for (s, i) in [(surface.light, ink.light), (surface.dark, ink.dark)] {
                assert!(s.contrast_ratio(i) >= 4.5, "{s:?} / {i:?}");
            }
        }
    }
}
