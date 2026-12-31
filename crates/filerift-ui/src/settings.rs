use std::fs;
use std::path::PathBuf;

use egui::{Color32, Context, FontFamily, FontId, Stroke, TextStyle, ThemePreference};
use serde::{Deserialize, Serialize};

use crate::theme::apply_theme_preference;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    pub fn to_pref(self) -> ThemePreference {
        match self {
            Self::System => ThemePreference::System,
            Self::Light => ThemePreference::Light,
            Self::Dark => ThemePreference::Dark,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FontFamilyChoice {
    #[default]
    Proportional,
    Monospace,
}

impl FontFamilyChoice {
    pub fn to_egui(self) -> FontFamily {
        match self {
            Self::Proportional => FontFamily::Proportional,
            Self::Monospace => FontFamily::Monospace,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneColors {
    pub pane_bg: [u8; 3],
    pub alt_row_bg: [u8; 3],
    pub pane_text: [u8; 3],
    pub cursor_bg: [u8; 3],
    pub cursor_text: [u8; 3],
}

impl Default for PaneColors {
    fn default() -> Self {
        Self {
            pane_bg: [22, 32, 51],
            alt_row_bg: [28, 40, 62],
            pane_text: [226, 232, 240],
            cursor_bg: [56, 189, 248],
            cursor_text: [15, 23, 42],
        }
    }
}

impl PaneColors {
    pub fn from_visuals(v: &egui::Visuals) -> Self {
        let to_arr = |c: Color32| [c.r(), c.g(), c.b()];
        Self {
            pane_bg: to_arr(v.extreme_bg_color),
            alt_row_bg: to_arr(v.faint_bg_color),
            pane_text: to_arr(v.text_color()),
            cursor_bg: to_arr(v.selection.bg_fill),
            cursor_text: to_arr(v.selection.stroke.color),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub label: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SessionState {
    pub left_tabs: Vec<String>,
    pub left_active: usize,
    pub right_tabs: Vec<String>,
    pub right_active: usize,
}

impl SessionState {
    pub fn session_path() -> Option<PathBuf> {
        AppSettings::config_dir().map(|d| d.join("session.json"))
    }

    pub fn load() -> Option<Self> {
        let path = Self::session_path()?;
        let raw = fs::read_to_string(path).ok()?;
        let session: Self = serde_json::from_str(&raw).ok()?;
        if session.left_tabs.is_empty() && session.right_tabs.is_empty() {
            None
        } else {
            Some(session)
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Self::session_path() else {
            return Err("Could not determine config directory.".to_string());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: ThemeChoice,
    pub use_custom_colors: bool,
    pub colors: PaneColors,
    pub font_size: f32,
    pub mono_font_size: f32,
    pub list_font: FontFamilyChoice,
    pub icon_size: f32,
    pub show_hidden: bool,
    pub single_instance: bool,
    pub bookmarks: Vec<Bookmark>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            use_custom_colors: false,
            colors: PaneColors::default(),
            font_size: 13.5,
            mono_font_size: 13.0,
            list_font: FontFamilyChoice::Proportional,
            icon_size: 14.0,
            show_hidden: false,
            single_instance: false,
            bookmarks: Vec::new(),
        }
    }
}

impl AppSettings {
    pub fn config_dir() -> Option<PathBuf> {
        #[cfg(windows)]
        {
            std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("filerift"))
        }
        #[cfg(not(windows))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
                && !xdg.is_empty()
            {
                return Some(PathBuf::from(xdg).join("filerift"));
            }
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/filerift"))
        }
    }

    pub fn config_path() -> Option<PathBuf> {
        Self::config_dir().map(|d| d.join("settings.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Self::config_path() else {
            return Err("Could not determine config directory.".to_string());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())?;
        Ok(())
    }
}

pub fn apply_settings(ctx: &Context, settings: &AppSettings) -> Option<String> {
    let source = apply_theme_preference(ctx, settings.theme.to_pref());

    if settings.use_custom_colors {
        let mut visuals = ctx.style().visuals.clone();
        let c = settings.colors;
        visuals.extreme_bg_color = Color32::from_rgb(c.pane_bg[0], c.pane_bg[1], c.pane_bg[2]);
        visuals.faint_bg_color =
            Color32::from_rgb(c.alt_row_bg[0], c.alt_row_bg[1], c.alt_row_bg[2]);
        visuals.override_text_color = Some(Color32::from_rgb(
            c.pane_text[0],
            c.pane_text[1],
            c.pane_text[2],
        ));
        visuals.selection.bg_fill =
            Color32::from_rgb(c.cursor_bg[0], c.cursor_bg[1], c.cursor_bg[2]);
        visuals.selection.stroke = Stroke::new(
            1.0_f32,
            Color32::from_rgb(c.cursor_text[0], c.cursor_text[1], c.cursor_text[2]),
        );
        ctx.set_visuals(visuals);
    }

    ctx.style_mut(|style| {
        let body = settings.font_size.clamp(10.0, 22.0);
        let mono = settings.mono_font_size.clamp(10.0, 22.0);
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(body, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(body, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new((body - 1.5).max(9.0), FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(body + 4.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(mono, FontFamily::Monospace),
        );
    });

    source
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_json_roundtrip() {
        let s = AppSettings {
            use_custom_colors: true,
            font_size: 15.0,
            icon_size: 18.0,
            list_font: FontFamilyChoice::Monospace,
            ..Default::default()
        };
        let json = serde_json::to_string(&s).expect("serialize");
        let parsed: AppSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(s, parsed);
    }
}
