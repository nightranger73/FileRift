use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use egui::{Color32, Context, Stroke, ThemePreference, Visuals};

#[derive(Debug, Clone)]
pub struct SystemPalette {
    pub source_name: String,
    pub window_bg: Color32,
    pub base_bg: Color32,
    pub alt_base_bg: Color32,
    pub button_bg: Color32,
    pub text: Color32,
    pub muted_text: Color32,
    pub border: Color32,
    pub highlight_bg: Color32,
    pub highlight_text: Color32,
}

impl SystemPalette {
    pub fn is_dark(&self) -> bool {
        luminance(self.window_bg) < 128.0
    }

    pub fn to_visuals(&self) -> Visuals {
        let dark = self.is_dark();
        let mut visuals = if dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };

        let hover_bg = blend(self.button_bg, self.highlight_bg, 0.22);
        let active_bg = blend(self.button_bg, self.highlight_bg, 0.36);

        visuals.dark_mode = dark;
        visuals.override_text_color = Some(self.text);
        visuals.panel_fill = self.window_bg;
        visuals.window_fill = self.window_bg;
        visuals.extreme_bg_color = self.base_bg;
        visuals.faint_bg_color = self.alt_base_bg;
        visuals.code_bg_color = self.alt_base_bg;
        visuals.window_stroke = Stroke::new(1.0_f32, self.border);

        visuals.selection.bg_fill = self.highlight_bg;
        visuals.selection.stroke = Stroke::new(1.0_f32, self.highlight_text);

        visuals.widgets.noninteractive.bg_fill = self.window_bg;
        visuals.widgets.noninteractive.weak_bg_fill = self.window_bg;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.muted_text);

        visuals.widgets.inactive.bg_fill = self.button_bg;
        visuals.widgets.inactive.weak_bg_fill = self.button_bg;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, self.text);

        visuals.widgets.hovered.bg_fill = hover_bg;
        visuals.widgets.hovered.weak_bg_fill = hover_bg;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, self.highlight_bg);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, self.text);

        visuals.widgets.active.bg_fill = active_bg;
        visuals.widgets.active.weak_bg_fill = active_bg;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, self.highlight_bg);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, self.highlight_text);

        visuals.widgets.open.bg_fill = active_bg;
        visuals.widgets.open.weak_bg_fill = active_bg;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, self.highlight_bg);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, self.text);

        visuals
    }
}

pub fn apply_theme_preference(ctx: &Context, pref: ThemePreference) -> Option<String> {
    match pref {
        ThemePreference::System => {
            if let Some(palette) = detect_qt6_system_palette() {
                let name = palette.source_name.clone();
                ctx.set_visuals(palette.to_visuals());
                Some(name)
            } else {
                ctx.set_theme(ThemePreference::System);
                None
            }
        }
        ThemePreference::Light => {
            ctx.set_theme(ThemePreference::Light);
            ctx.set_visuals(Visuals::light());
            None
        }
        ThemePreference::Dark => {
            ctx.set_theme(ThemePreference::Dark);
            ctx.set_visuals(Visuals::dark());
            None
        }
    }
}

/// Detect the active Qt6 color scheme on Linux:
/// 1. qt6ct (`~/.config/qt6ct/qt6ct.conf` -> color_scheme_path)
/// 2. KDE / Plasma (`~/.config/kdeglobals`)
/// 3. Kvantum (`~/.config/Kvantum/kvantum.kvconfig`)
pub fn detect_qt6_system_palette() -> Option<SystemPalette> {
    let config_dir = xdg_config_dir()?;

    if let Some(p) = load_from_qt6ct(&config_dir) {
        return Some(p);
    }
    if let Some(p) = load_from_kdeglobals(&config_dir.join("kdeglobals")) {
        return Some(p);
    }
    if let Some(p) = load_from_kvantum(&config_dir) {
        return Some(p);
    }
    None
}

fn xdg_config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))
}

fn load_from_qt6ct(config_dir: &Path) -> Option<SystemPalette> {
    let conf_path = config_dir.join("qt6ct/qt6ct.conf");
    let text = fs::read_to_string(&conf_path).ok()?;
    let sections = parse_ini(&text);
    let appearance = sections.get("Appearance")?;

    let custom_palette = appearance
        .get("custom_palette")
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    if custom_palette
        && let Some(scheme_path_str) = appearance.get("color_scheme_path")
        && !scheme_path_str.is_empty()
    {
        let scheme_path = PathBuf::from(scheme_path_str);
        if let Ok(scheme_text) = fs::read_to_string(&scheme_path)
            && let Some(palette) = parse_qt6ct_color_scheme(&scheme_text)
        {
            return Some(palette);
        }
    }

    // If qt6ct delegates style to Kvantum, check Kvantum directly
    if let Some(style) = appearance.get("style")
        && style.to_ascii_lowercase().contains("kvantum")
        && let Some(palette) = load_from_kvantum(config_dir)
    {
        return Some(palette);
    }

    None
}

fn parse_qt6ct_color_scheme(text: &str) -> Option<SystemPalette> {
    let sections = parse_ini(text);
    let scheme = sections.get("ColorScheme")?;
    let active_raw = scheme.get("active_colors")?;
    let active: Vec<Color32> = active_raw
        .split(',')
        .filter_map(|s| parse_hex_color(s.trim()))
        .collect();

    if active.len() < 17 {
        return None;
    }

    let disabled_text = scheme
        .get("disabled_colors")
        .and_then(|raw| raw.split(',').nth(6))
        .and_then(|s| parse_hex_color(s.trim()));

    let window_bg = active[10];
    let base_bg = active[9];
    let alt_base_bg = active[16];
    let button_bg = active[1];
    let text = active[6];
    let muted_text = disabled_text.unwrap_or_else(|| blend(text, window_bg, 0.35));
    let border = active[5]; // Mid
    let highlight_bg = active[12];
    let highlight_text = active[13];

    Some(SystemPalette {
        source_name: "Qt6 (qt6ct)".to_string(),
        window_bg,
        base_bg,
        alt_base_bg,
        button_bg,
        text,
        muted_text,
        border,
        highlight_bg,
        highlight_text,
    })
}

fn load_from_kdeglobals(path: &Path) -> Option<SystemPalette> {
    let text = fs::read_to_string(path).ok()?;
    parse_kdeglobals(&text)
}

fn parse_kdeglobals(text: &str) -> Option<SystemPalette> {
    let sections = parse_ini(text);
    let win = sections.get("Colors:Window")?;
    let view = sections.get("Colors:View").unwrap_or(win);
    let btn = sections.get("Colors:Button").unwrap_or(win);
    let sel = sections.get("Colors:Selection");

    let window_bg = parse_rgb_triplet(win.get("BackgroundNormal")?)?;
    let base_bg = view
        .get("BackgroundNormal")
        .and_then(|s| parse_rgb_triplet(s))
        .unwrap_or(window_bg);
    let alt_base_bg = view
        .get("BackgroundAlternate")
        .and_then(|s| parse_rgb_triplet(s))
        .unwrap_or_else(|| shift_contrast(base_bg, 8));
    let button_bg = btn
        .get("BackgroundNormal")
        .and_then(|s| parse_rgb_triplet(s))
        .unwrap_or(window_bg);
    let text = view
        .get("ForegroundNormal")
        .or_else(|| win.get("ForegroundNormal"))
        .and_then(|s| parse_rgb_triplet(s))?;
    let muted_text = view
        .get("ForegroundInactive")
        .or_else(|| win.get("ForegroundInactive"))
        .and_then(|s| parse_rgb_triplet(s))
        .unwrap_or_else(|| blend(text, window_bg, 0.35));
    let highlight_bg = sel
        .and_then(|s| s.get("BackgroundNormal"))
        .or_else(|| view.get("DecorationFocus"))
        .or_else(|| win.get("DecorationFocus"))
        .and_then(|s| parse_rgb_triplet(s))
        .unwrap_or(Color32::from_rgb(56, 189, 248));
    let highlight_text = sel
        .and_then(|s| s.get("ForegroundNormal"))
        .and_then(|s| parse_rgb_triplet(s))
        .unwrap_or_else(|| {
            if luminance(highlight_bg) < 140.0 {
                Color32::WHITE
            } else {
                Color32::BLACK
            }
        });
    let border = blend(window_bg, text, 0.22);

    Some(SystemPalette {
        source_name: "Qt6 (kdeglobals)".to_string(),
        window_bg,
        base_bg,
        alt_base_bg,
        button_bg,
        text,
        muted_text,
        border,
        highlight_bg,
        highlight_text,
    })
}

fn load_from_kvantum(config_dir: &Path) -> Option<SystemPalette> {
    let kv_conf = config_dir.join("Kvantum/kvantum.kvconfig");
    let text = fs::read_to_string(&kv_conf).ok()?;
    let sections = parse_ini(&text);
    let theme_name = sections.get("General")?.get("theme")?.trim();
    if theme_name.is_empty() {
        return None;
    }

    let candidates = [
        config_dir.join(format!("Kvantum/{theme_name}/{theme_name}.kvconfig")),
        PathBuf::from(format!(
            "/usr/share/Kvantum/{theme_name}/{theme_name}.kvconfig"
        )),
    ];

    for candidate in candidates {
        if let Ok(theme_text) = fs::read_to_string(&candidate)
            && let Some(palette) = parse_kvantum_theme(&theme_text, theme_name)
        {
            return Some(palette);
        }
    }
    None
}

fn parse_kvantum_theme(text: &str, theme_name: &str) -> Option<SystemPalette> {
    let sections = parse_ini(text);
    let colors = sections.get("GeneralColors")?;

    let window_bg = parse_hex_color(colors.get("window.color")?)?;
    let base_bg = colors
        .get("base.color")
        .and_then(|s| parse_hex_color(s))
        .unwrap_or(window_bg);
    let alt_base_bg = colors
        .get("alt.base.color")
        .and_then(|s| parse_hex_color(s))
        .unwrap_or_else(|| shift_contrast(base_bg, 8));
    let button_bg = colors
        .get("button.color")
        .and_then(|s| parse_hex_color(s))
        .unwrap_or(window_bg);
    let text = colors
        .get("text.color")
        .or_else(|| colors.get("window.text.color"))
        .and_then(|s| parse_hex_color(s))?;
    let muted_text = colors
        .get("disabled.text.color")
        .and_then(|s| parse_hex_color(s))
        .unwrap_or_else(|| blend(text, window_bg, 0.35));
    let highlight_bg = colors
        .get("highlight.color")
        .and_then(|s| parse_hex_color(s))
        .unwrap_or(Color32::from_rgb(56, 189, 248));
    let highlight_text = colors
        .get("highlight.text.color")
        .and_then(|s| parse_hex_color(s))
        .unwrap_or(Color32::WHITE);
    let border = colors
        .get("mid.color")
        .and_then(|s| parse_hex_color(s))
        .unwrap_or_else(|| blend(window_bg, text, 0.22));

    Some(SystemPalette {
        source_name: format!("Qt6 (Kvantum: {theme_name})"),
        window_bg,
        base_bg,
        alt_base_bg,
        button_bg,
        text,
        muted_text,
        border,
        highlight_bg,
        highlight_text,
    })
}

fn parse_ini(text: &str) -> HashMap<String, HashMap<String, String>> {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current = String::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            current = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            sections
                .entry(current.clone())
                .or_default()
                .insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    sections
}

fn parse_hex_color(raw: &str) -> Option<Color32> {
    let s = raw.trim().strip_prefix('#')?;
    match s.len() {
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            Some(Color32::from_rgb(r, g, b))
        }
        8 => {
            // Qt6 uses #AARRGGBB
            let r = u8::from_str_radix(&s[2..4], 16).ok()?;
            let g = u8::from_str_radix(&s[4..6], 16).ok()?;
            let b = u8::from_str_radix(&s[6..8], 16).ok()?;
            Some(Color32::from_rgb(r, g, b))
        }
        _ => None,
    }
}

fn parse_rgb_triplet(raw: &str) -> Option<Color32> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() < 3 {
        return None;
    }
    let r: u8 = parts[0].parse().ok()?;
    let g: u8 = parts[1].parse().ok()?;
    let b: u8 = parts[2].parse().ok()?;
    Some(Color32::from_rgb(r, g, b))
}

fn luminance(c: Color32) -> f32 {
    0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())
}

fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let inv = 1.0 - t;
    let r = (f32::from(a.r()) * inv + f32::from(b.r()) * t).round() as u8;
    let g = (f32::from(a.g()) * inv + f32::from(b.g()) * t).round() as u8;
    let b_ch = (f32::from(a.b()) * inv + f32::from(b.b()) * t).round() as u8;
    Color32::from_rgb(r, g, b_ch)
}

fn shift_contrast(c: Color32, delta: i16) -> Color32 {
    let d = if luminance(c) < 128.0 { delta } else { -delta };
    let clamp = |v: u8| (i16::from(v) + d).clamp(0, 255) as u8;
    Color32::from_rgb(clamp(c.r()), clamp(c.g()), clamp(c.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_qt6ct_color_scheme() {
        let sample = r#"
[ColorScheme]
active_colors=#ffd8dee9, #ff3b4252, #ff4c566a, #ff434c5e, #ff2e3440, #ff4c566a, #ffeceff4, #ffffffff, #ffd8dee9, #ff2e3440, #ff242933, #ff1b1f26, #ff88c0d0, #ff2e3440, #ff81a1c1, #ffb48ead, #ff3b4252, #ff000000, #ff3b4252, #ffeceff4
disabled_colors=#ff6c7689, #ff3b4252, #ff4c566a, #ff434c5e, #ff2e3440, #ff4c566a, #ff6c7689
"#;
        let pal = parse_qt6ct_color_scheme(sample).expect("qt6ct palette");
        assert!(pal.is_dark());
        assert_eq!(pal.window_bg, Color32::from_rgb(0x24, 0x29, 0x33));
        assert_eq!(pal.base_bg, Color32::from_rgb(0x2e, 0x34, 0x40));
        assert_eq!(pal.highlight_bg, Color32::from_rgb(0x88, 0xc0, 0xd0));
        assert_eq!(pal.muted_text, Color32::from_rgb(0x6c, 0x76, 0x89));
    }

    #[test]
    fn parses_kdeglobals_palette() {
        let sample = r#"
[Colors:Window]
BackgroundNormal=239,240,241
ForegroundNormal=35,38,41
ForegroundInactive=127,140,141

[Colors:View]
BackgroundNormal=252,252,252
BackgroundAlternate=239,240,241
ForegroundNormal=35,38,41

[Colors:Selection]
BackgroundNormal=61,174,233
ForegroundNormal=252,252,252
"#;
        let pal = parse_kdeglobals(sample).expect("kdeglobals palette");
        assert!(!pal.is_dark());
        assert_eq!(pal.window_bg, Color32::from_rgb(239, 240, 241));
        assert_eq!(pal.base_bg, Color32::from_rgb(252, 252, 252));
        assert_eq!(pal.highlight_bg, Color32::from_rgb(61, 174, 233));
    }

    #[test]
    fn parses_kvantum_theme_colors() {
        let sample = r#"
[GeneralColors]
window.color=#1e1e2e
base.color=#181825
alt.base.color=#1e1e2e
button.color=#313244
text.color=#cdd6f4
disabled.text.color=#6c7086
highlight.color=#89b4fa
highlight.text.color=#11111b
"#;
        let pal = parse_kvantum_theme(sample, "Catppuccin").expect("kvantum palette");
        assert!(pal.is_dark());
        assert_eq!(pal.window_bg, Color32::from_rgb(0x1e, 0x1e, 0x2e));
        assert_eq!(pal.highlight_bg, Color32::from_rgb(0x89, 0xb4, 0xfa));
    }
}
