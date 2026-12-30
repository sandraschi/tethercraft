//! Console skins and textured backdrops, djcraft-style.
//!
//! Skins recolor the whole window through egui visuals plus a small accent
//! set used by cards, dots, banners and the chat dock. Backdrops are painted
//! procedurally behind panel content (no image files ship in the repo), and
//! everything persists in `%LOCALAPPDATA%\tethercraft\ui.json` next to the
//! store. Keep the count small and every skin high-contrast in light mode.

use eframe::egui;

/// One named console skin: egui panel colors plus the accents the app paints
/// with directly (selection ring, status dots, banner text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Skin {
    pub name: &'static str,
    pub bg: egui::Color32,
    pub panel: egui::Color32,
    pub text: egui::Color32,
    pub muted: egui::Color32,
    pub accent: egui::Color32,
    pub warn: egui::Color32,
    pub danger: egui::Color32,
    pub ok: egui::Color32,
    pub dark_widgets: bool,
}

/// Built-in console skins. Light mode stays high-contrast everywhere.
pub const SKINS: &[Skin] = &[
    Skin {
        name: "Tether Dark",
        bg: egui::Color32::from_rgb(10, 14, 26),
        panel: egui::Color32::from_rgb(18, 24, 42),
        text: egui::Color32::from_rgb(226, 232, 240),
        muted: egui::Color32::from_rgb(148, 163, 184),
        accent: egui::Color32::from_rgb(45, 212, 191),
        warn: egui::Color32::YELLOW,
        danger: egui::Color32::from_rgb(248, 113, 113),
        ok: egui::Color32::from_rgb(52, 211, 153),
        dark_widgets: true,
    },
    Skin {
        name: "Club Dark",
        bg: egui::Color32::from_rgb(12, 12, 30),
        panel: egui::Color32::from_rgb(22, 22, 50),
        text: egui::Color32::from_rgb(255, 244, 224),
        muted: egui::Color32::from_rgb(180, 160, 140),
        accent: egui::Color32::from_rgb(251, 191, 36),
        warn: egui::Color32::YELLOW,
        danger: egui::Color32::from_rgb(248, 113, 113),
        ok: egui::Color32::from_rgb(52, 211, 153),
        dark_widgets: true,
    },
    Skin {
        name: "Midnight Ops",
        bg: egui::Color32::BLACK,
        panel: egui::Color32::from_rgb(8, 10, 18),
        text: egui::Color32::from_rgb(224, 242, 254),
        muted: egui::Color32::from_rgb(125, 211, 252),
        accent: egui::Color32::from_rgb(34, 211, 238),
        warn: egui::Color32::from_rgb(249, 115, 22),
        danger: egui::Color32::from_rgb(244, 63, 94),
        ok: egui::Color32::from_rgb(52, 211, 153),
        dark_widgets: true,
    },
    Skin {
        name: "Daylight Booth",
        bg: egui::Color32::WHITE,
        panel: egui::Color32::from_rgb(226, 232, 240),
        text: egui::Color32::BLACK,
        muted: egui::Color32::from_rgb(71, 85, 105),
        // Darker than the usual sky/orange/green 600 so status text reaches
        // 4.5:1 on the grey panels too (every_skin_status_colour_reads_as_text).
        accent: egui::Color32::from_rgb(3, 105, 161),
        warn: egui::Color32::from_rgb(154, 52, 18),
        danger: egui::Color32::from_rgb(185, 28, 28),
        ok: egui::Color32::from_rgb(22, 101, 52),
        dark_widgets: false,
    },
    Skin {
        name: "Synthwave Outrun",
        bg: egui::Color32::from_rgb(26, 11, 46),
        panel: egui::Color32::from_rgb(45, 27, 78),
        text: egui::Color32::from_rgb(253, 224, 255),
        muted: egui::Color32::from_rgb(192, 132, 252),
        accent: egui::Color32::from_rgb(34, 211, 238),
        warn: egui::Color32::from_rgb(251, 191, 36),
        danger: egui::Color32::from_rgb(244, 114, 182),
        ok: egui::Color32::from_rgb(52, 211, 153),
        dark_widgets: true,
    },
    Skin {
        name: "Baroque Velvet & Gold",
        bg: egui::Color32::from_rgb(24, 10, 16),
        panel: egui::Color32::from_rgb(52, 20, 32),
        text: egui::Color32::from_rgb(255, 243, 224),
        muted: egui::Color32::from_rgb(190, 150, 120),
        accent: egui::Color32::from_rgb(212, 175, 55),
        warn: egui::Color32::from_rgb(251, 191, 36),
        danger: egui::Color32::from_rgb(240, 110, 120),
        ok: egui::Color32::from_rgb(120, 200, 130),
        dark_widgets: true,
    },
];

/// WCAG 2 contrast ratio between two opaque colours, 1.0 to 21.0. Used by
/// the tests that hold every skin to WCAG levels.
#[cfg(test)]
fn contrast_ratio(a: egui::Color32, b: egui::Color32) -> f32 {
    fn channel(c: u8) -> f32 {
        let v = f32::from(c) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    fn luminance(c: egui::Color32) -> f32 {
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Skins for the View > Skin menu: dark ones first, then light ones.
pub fn skins_dark_then_light() -> (Vec<&'static Skin>, Vec<&'static Skin>) {
    SKINS.iter().partition(|s| s.dark_widgets)
}

/// Procedural textured underlays painted behind panel content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    Solid,
    BrushedMetal,
    CarbonWeave,
    Starfield,
    Sparkle,
    Damask,
}

impl Backdrop {
    pub const ALL: [Backdrop; 6] = [
        Backdrop::Solid,
        Backdrop::BrushedMetal,
        Backdrop::CarbonWeave,
        Backdrop::Starfield,
        Backdrop::Sparkle,
        Backdrop::Damask,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Backdrop::Solid => "Solid",
            Backdrop::BrushedMetal => "Brushed Metal",
            Backdrop::CarbonWeave => "Carbon Weave",
            Backdrop::Starfield => "Starfield",
            Backdrop::Sparkle => "Sparkle Club",
            Backdrop::Damask => "Gold Damask",
        }
    }

    pub fn from_title(name: &str) -> Backdrop {
        Backdrop::ALL
            .iter()
            .find(|b| b.title() == name)
            .copied()
            .unwrap_or(Backdrop::Solid)
    }
}

/// Persisted window preferences. Serde would add a dependency for three
/// strings, so the file is a tiny `key=value` text format instead.
/// Card decoration styles, djcraft-style. Flat is the plain group box;
/// the rest add depth or theme chrome around the same content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardStyle {
    Flat,
    Shadow,
    Glow,
    DoubleFrame,
    Bracket,
}

impl CardStyle {
    pub const ALL: [CardStyle; 5] = [
        CardStyle::Flat,
        CardStyle::Shadow,
        CardStyle::Glow,
        CardStyle::DoubleFrame,
        CardStyle::Bracket,
    ];

    pub fn title(self) -> &'static str {
        match self {
            CardStyle::Flat => "Clean Flat",
            CardStyle::Shadow => "Bold Drop Shadow",
            CardStyle::Glow => "Neon Outer Glow",
            CardStyle::DoubleFrame => "Baroque Double Frame",
            CardStyle::Bracket => "LCARS Bracket",
        }
    }

    pub fn from_title(name: &str) -> CardStyle {
        CardStyle::ALL
            .iter()
            .find(|s| s.title() == name)
            .copied()
            .unwrap_or(CardStyle::Flat)
    }
}

#[derive(Debug, Clone)]
pub struct UiSettings {
    pub skin: String,
    pub backdrop: String,
    pub backdrop_intensity: f32,
    pub card_opacity: f32,
    pub card_style: String,
    /// Global UI scale, separate from the session image zoom.
    pub ui_scale: f32,
    /// Collapse the session HUD after a few idle seconds.
    pub hud_auto_hide: bool,
    pub llm_endpoint: String,
    pub llm_model: String,
    pub llm_instructions: String,
    /// Section navigation as a left sidebar instead of the top button bar.
    pub nav_sidebar: bool,
    /// Interface language: "auto" (follow the system) or a code like "de".
    pub locale: String,
    /// Open the welcome screen on start.
    pub show_welcome: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            skin: SKINS[0].name.to_string(),
            backdrop: Backdrop::Solid.title().to_string(),
            backdrop_intensity: 1.0,
            card_opacity: 1.0,
            card_style: CardStyle::Flat.title().to_string(),
            ui_scale: 1.0,
            hud_auto_hide: true,
            llm_endpoint: "http://127.0.0.1:11434".to_string(),
            llm_model: String::new(),
            llm_instructions: "Summarize in 3 short bullets: what the user did, anything denied or failed, anything security-relevant.".to_string(),
            nav_sidebar: false,
            locale: "auto".to_string(),
            show_welcome: true,
        }
    }
}

impl UiSettings {
    pub fn skin(&self) -> Skin {
        SKINS
            .iter()
            .find(|s| s.name == self.skin)
            .copied()
            .unwrap_or(SKINS[0])
    }

    pub fn backdrop(&self) -> Backdrop {
        Backdrop::from_title(&self.backdrop)
    }

    pub fn card_style(&self) -> CardStyle {
        CardStyle::from_title(&self.card_style)
    }

    pub fn path() -> std::path::PathBuf {
        let base = std::env::var("LOCALAPPDATA")
            .or_else(|_| std::env::var("APPDATA"))
            .unwrap_or_else(|_| ".".to_string());
        std::path::PathBuf::from(format!("{base}/tethercraft/ui.json"))
    }

    /// The window's settings from disk. Tests use `Default` instead.
    #[cfg_attr(test, allow(dead_code))]
    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        let mut out = Self::default();
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(_) => return out,
        };
        for line in text.lines() {
            let (k, v) = match line.split_once('=') {
                Some(p) => p,
                None => continue,
            };
            match k.trim() {
                "skin" => out.skin = v.trim().to_string(),
                "backdrop" => out.backdrop = v.trim().to_string(),
                "backdrop_intensity" => {
                    if let Ok(f) = v.trim().parse::<f32>() {
                        out.backdrop_intensity = f.clamp(0.2, 2.0);
                    }
                }
                "card_opacity" => {
                    if let Ok(f) = v.trim().parse::<f32>() {
                        out.card_opacity = f.clamp(0.5, 1.0);
                    }
                }
                "card_style" => out.card_style = v.trim().to_string(),
                "ui_scale" => {
                    if let Ok(f) = v.trim().parse::<f32>() {
                        out.ui_scale = f.clamp(0.75, 1.5);
                    }
                }
                "hud_auto_hide" => out.hud_auto_hide = v.trim() != "0",
                "llm_endpoint" => out.llm_endpoint = v.trim().to_string(),
                "llm_model" => out.llm_model = v.trim().to_string(),
                "llm_instructions" => out.llm_instructions = v.trim().to_string(),
                "nav" => out.nav_sidebar = v.trim() == "sidebar",
                "locale" => out.locale = v.trim().to_string(),
                "welcome" => out.show_welcome = v.trim() != "0",
                _ => {}
            }
        }
        out
    }

    pub fn save(&self) -> bool {
        Self::save_to(&Self::path(), self)
    }

    pub fn save_to(path: &std::path::Path, settings: &UiSettings) -> bool {
        if let Some(parent) = path.parent() {
            if std::fs::create_dir_all(parent).is_err() {
                return false;
            }
        }
        let text = format!(
            "skin={}\nbackdrop={}\nbackdrop_intensity={:.2}\ncard_opacity={:.2}\ncard_style={}\nui_scale={:.2}\nhud_auto_hide={}\nllm_endpoint={}\nllm_model={}\nllm_instructions={}\nnav={}\nlocale={}\nwelcome={}\n",
            settings.skin,
            settings.backdrop,
            settings.backdrop_intensity,
            settings.card_opacity,
            settings.card_style,
            settings.ui_scale,
            if settings.hud_auto_hide { 1 } else { 0 },
            settings.llm_endpoint.trim(),
            settings.llm_model.trim(),
            settings.llm_instructions.trim(),
            if settings.nav_sidebar { "sidebar" } else { "top" },
            settings.locale.trim(),
            u8::from(settings.show_welcome)
        );
        std::fs::write(path, text).is_ok()
    }
}

/// Apply a skin to the egui context. Call once per frame is fine; egui
/// only rebuilds what changed.
pub fn apply_skin(ctx: &egui::Context, skin: Skin) {
    let mut visuals = if skin.dark_widgets {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = skin.panel;
    visuals.window_fill = skin.panel;
    visuals.extreme_bg_color = skin.bg;
    visuals.faint_bg_color = skin.panel;
    visuals.widgets.noninteractive.bg_fill = skin.panel;
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, skin.muted);
    visuals.selection.bg_fill = skin.accent.linear_multiply(0.35);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, skin.accent);
    visuals.hyperlink_color = skin.accent;
    visuals.warn_fg_color = skin.warn;
    visuals.error_fg_color = skin.danger;
    ctx.set_visuals(visuals);
}

/// Paint a procedural backdrop over `rect`. Deterministic per frame (seeded
/// by position), so nothing flickers and nothing allocates per frame beyond
/// the mesh. `intensity` scales the pattern alpha.
pub fn paint_backdrop(
    painter: &egui::Painter,
    rect: egui::Rect,
    skin: Skin,
    kind: Backdrop,
    intensity: f32,
) {
    let a = (140.0 * intensity.clamp(0.2, 2.0).min(1.6)) as u8;
    let faint = egui::Color32::from_rgba_unmultiplied(
        skin.accent.r(),
        skin.accent.g(),
        skin.accent.b(),
        a / 3,
    );
    let mid = egui::Color32::from_rgba_unmultiplied(
        skin.accent.r(),
        skin.accent.g(),
        skin.accent.b(),
        a / 2,
    );
    match kind {
        Backdrop::Solid => {}
        Backdrop::BrushedMetal => {
            let mut y = rect.min.y;
            let mut i = 0u32;
            while y < rect.max.y {
                if i.is_multiple_of(4) {
                    painter.hline(
                        rect.min.x..=rect.max.x,
                        y,
                        egui::Stroke::new(1.0_f32, faint),
                    );
                }
                y += 6.0;
                i = i.wrapping_add(1);
            }
            painter.hline(
                rect.min.x..=rect.max.x,
                rect.min.y + rect.height() * 0.3,
                egui::Stroke::new(2.0_f32, mid),
            );
        }
        Backdrop::CarbonWeave => {
            // One diagonal family (x - y = k), clipped exactly to the panel.
            let step = 14.0;
            let mut k = rect.min.x - rect.max.y;
            while k <= rect.max.x - rect.min.y {
                if let Some([a, b]) = diag_down(rect, k) {
                    painter.line_segment([a, b], egui::Stroke::new(1.0_f32, faint));
                }
                k += step;
            }
        }
        Backdrop::Starfield => {
            let w = rect.width().max(1.0) as u64;
            let h = rect.height().max(1.0) as u64;
            for i in 0..90u64 {
                let x = hash01(i.wrapping_mul(0x9E3779B97F4A7C15).wrapping_add(11));
                let y = hash01(i.wrapping_mul(0xBF58476D1CE4E5B9).wrapping_add(77));
                let p = egui::Pos2::new(rect.min.x + x * w as f32, rect.min.y + y * h as f32);
                let r = if i % 9 == 0 { 2.0 } else { 1.0 };
                painter.circle_filled(p, r, if i % 5 == 0 { mid } else { faint });
            }
        }
        Backdrop::Sparkle => {
            let w = rect.width().max(1.0) as u64;
            let h = rect.height().max(1.0) as u64;
            for i in 0..46u64 {
                let x = hash01(i.wrapping_mul(0x94D049BB133111EB).wrapping_add(3));
                let y = hash01(i.wrapping_mul(0xBF58476D1CE4E5B9).wrapping_add(999));
                let p = egui::Pos2::new(rect.min.x + x * w as f32, rect.min.y + y * h as f32);
                let r = 1.5 + 2.5 * hash01(i.wrapping_add(0x9E3779B9));
                painter.circle_filled(p, r, mid);
                painter.circle_stroke(p, r + 2.0, egui::Stroke::new(1.0_f32, faint));
            }
        }
        Backdrop::Damask => {
            // Gilded diamond lattice: both diagonal families, clipped
            // exactly, with rosette medallions at the grid knots.
            let step = 34.0;
            let mut k = rect.min.x - rect.max.y;
            while k <= rect.max.x - rect.min.y {
                if let Some([a, b]) = diag_down(rect, k) {
                    painter.line_segment([a, b], egui::Stroke::new(1.0_f32, faint));
                }
                k += step;
            }
            let mut j = rect.min.x + rect.min.y;
            while j <= rect.max.x + rect.max.y {
                if let Some([a, b]) = diag_up(rect, j) {
                    painter.line_segment([a, b], egui::Stroke::new(1.0_f32, faint));
                }
                j += step;
            }
            let mut gx = rect.min.x + (step / 2.0);
            while gx < rect.max.x {
                let mut gy = rect.min.y + (step / 2.0);
                while gy < rect.max.y {
                    painter.circle_stroke(
                        egui::Pos2::new(gx, gy),
                        3.0,
                        egui::Stroke::new(1.0_f32, mid),
                    );
                    gy += step;
                }
                gx += step;
            }
        }
    }
}

/// Clip the line x - y = k (down-right diagonal) to the rect. None when the
/// line misses the rect entirely.
fn diag_down(rect: egui::Rect, k: f32) -> Option<[egui::Pos2; 2]> {
    let lo = rect.min.x.max(rect.min.y + k);
    let hi = rect.max.x.min(rect.max.y + k);
    if lo > hi {
        return None;
    }
    Some([egui::Pos2::new(lo, lo - k), egui::Pos2::new(hi, hi - k)])
}

/// Clip the line x + y = k (up-right diagonal) to the rect. None when the
/// line misses the rect entirely.
fn diag_up(rect: egui::Rect, k: f32) -> Option<[egui::Pos2; 2]> {
    let lo = rect.min.x.max(k - rect.max.y);
    let hi = rect.max.x.min(k - rect.min.y);
    if lo > hi {
        return None;
    }
    Some([egui::Pos2::new(lo, k - lo), egui::Pos2::new(hi, k - hi)])
}

/// Deterministic 0..1 from an integer (mulberry-style mix, no tables).
fn hash01(mut x: u64) -> f32 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58476D1CE4E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D049BB133111EB);
    x ^= x >> 31;
    ((x >> 11) & 0x1FFFFF) as f32 / 0x1FFFFF as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The navigation choice (top button bar or sidebar) survives a restart.
    #[test]
    fn ui_settings_keep_the_navigation_choice() {
        let dir = std::env::temp_dir().join(format!("tc-nav-{}", std::process::id()));
        let path = dir.join("ui.json");
        let mut s = UiSettings::default();
        assert!(!s.nav_sidebar, "the top button bar is the default");
        s.nav_sidebar = true;
        assert!(UiSettings::save_to(&path, &s));
        assert!(
            UiSettings::load_from(&path).nav_sidebar,
            "sidebar saved and read back"
        );
        s.nav_sidebar = false;
        assert!(UiSettings::save_to(&path, &s));
        assert!(
            !UiSettings::load_from(&path).nav_sidebar,
            "top bar saved and read back"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skins_unique_and_high_contrast() {
        assert!(!SKINS.is_empty());
        let mut names = std::collections::HashSet::new();
        for s in SKINS {
            assert!(names.insert(s.name), "duplicate skin {}", s.name);
            // Text must differ strongly from its panel (contrast by construction).
            let dr = (s.text.r() as i32 - s.panel.r() as i32).abs();
            let dg = (s.text.g() as i32 - s.panel.g() as i32).abs();
            let db = (s.text.b() as i32 - s.panel.b() as i32).abs();
            assert!(dr + dg + db > 200, "low contrast skin {}", s.name);
        }
    }

    #[test]
    fn contrast_ratio_matches_wcag_reference_values() {
        let black = egui::Color32::BLACK;
        let white = egui::Color32::WHITE;
        assert!((contrast_ratio(black, white) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(white, black) - 21.0).abs() < 0.01);
        assert!((contrast_ratio(white, white) - 1.0).abs() < 0.01);
        // #767676 on white is the classic 4.54:1 grey.
        let grey = egui::Color32::from_rgb(0x76, 0x76, 0x76);
        assert!((contrast_ratio(grey, white) - 4.54).abs() < 0.02);
    }

    /// Body text in the main colour reads at 7:1 on both the window and the
    /// panels; secondary text at 4.5:1 (WCAG AA). This is the "never light
    /// grey on white" rule as a number.
    #[test]
    fn every_skin_reads_at_wcag_levels() {
        for s in SKINS {
            for (bg_name, bg) in [("bg", s.bg), ("panel", s.panel)] {
                let body = contrast_ratio(s.text, bg);
                assert!(
                    body >= 7.0,
                    "{}: text on {bg_name} only {body:.2}:1",
                    s.name
                );
                let muted = contrast_ratio(s.muted, bg);
                assert!(
                    muted >= 4.5,
                    "{}: muted on {bg_name} only {muted:.2}:1",
                    s.name
                );
            }
        }
    }

    /// Status colours are drawn as text too (tailnet state, dial errors,
    /// session tiles), so they need body-text contrast, not just the 3:1 for
    /// icons.
    #[test]
    fn every_skin_status_colour_reads_as_text() {
        for s in SKINS {
            for (bg_name, bg) in [("bg", s.bg), ("panel", s.panel)] {
                for (role, c) in [
                    ("accent", s.accent),
                    ("ok", s.ok),
                    ("warn", s.warn),
                    ("danger", s.danger),
                ] {
                    let r = contrast_ratio(c, bg);
                    assert!(r >= 4.5, "{}: {role} on {bg_name} only {r:.2}:1", s.name);
                }
            }
        }
    }

    #[test]
    fn skin_menu_lists_every_skin_once_dark_first() {
        let (dark, light) = skins_dark_then_light();
        assert!(dark.len() + light.len() == SKINS.len());
        assert!(dark.iter().all(|s| s.dark_widgets));
        assert!(light.iter().all(|s| !s.dark_widgets));
        assert!(!light.is_empty(), "no light skin to offer");
        let mut names: Vec<&str> = dark.iter().chain(light.iter()).map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert!(names.len() == SKINS.len());
    }

    #[test]
    fn card_styles_named() {
        assert!(CardStyle::ALL.len() == 5);
        let mut names = std::collections::HashSet::new();
        for s in CardStyle::ALL {
            assert!(!s.title().is_empty());
            assert!(names.insert(s.title()));
            assert!(CardStyle::from_title(s.title()) == s);
        }
        assert!(CardStyle::from_title("Nope") == CardStyle::Flat);
    }

    #[test]
    fn settings_roundtrip() {
        let dir = std::env::temp_dir().join(format!("tether-ui-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("ui.json");
        let s = UiSettings {
            show_welcome: false,
            skin: "Club Dark".to_string(),
            backdrop: "Starfield".to_string(),
            backdrop_intensity: 1.5,
            ..UiSettings::default()
        };
        assert!(UiSettings::save_to(&path, &s));
        let back = UiSettings::load_from(&path);
        assert!(back.skin == "Club Dark");
        assert!(!back.show_welcome);
        assert!(back.backdrop() == Backdrop::Starfield);
        assert!((back.backdrop_intensity - 1.5).abs() < 0.01);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_names_fall_back() {
        let s = UiSettings {
            skin: "Nope".to_string(),
            backdrop: "Nope".to_string(),
            ..UiSettings::default()
        };
        assert!(s.skin() == SKINS[0]);
        assert!(s.backdrop() == Backdrop::Solid);
    }

    #[test]
    fn hash01_in_range() {
        for i in 0..200u64 {
            let v = hash01(i.wrapping_mul(0x9E3779B97F4A7C15));
            assert!((0.0..=1.0).contains(&v));
        }
    }

    fn on_rect(rect: egui::Rect, p: egui::Pos2) -> bool {
        let e = 0.001;
        p.x >= rect.min.x - e
            && p.x <= rect.max.x + e
            && p.y >= rect.min.y - e
            && p.y <= rect.max.y + e
    }

    #[test]
    fn diag_segments_stay_on_rect() {
        let rect =
            egui::Rect::from_min_max(egui::Pos2::new(10.0, 20.0), egui::Pos2::new(110.0, 70.0));
        // Known case: line x - y = 0 crosses (10,20)-(110,70) through (20,20)-(70,70).
        let seg = diag_down(rect, 0.0).unwrap_or([egui::Pos2::ZERO; 2]);
        assert!((seg[0].x - 20.0).abs() < 0.01 && (seg[0].y - 20.0).abs() < 0.01);
        assert!((seg[1].x - 70.0).abs() < 0.01 && (seg[1].y - 70.0).abs() < 0.01);
        // Sweep both families: every produced endpoint lies on the rect.
        let mut k = -200.0;
        while k <= 300.0 {
            for seg in [diag_down(rect, k), diag_up(rect, k)].into_iter().flatten() {
                for p in seg {
                    assert!(on_rect(rect, p), "off-rect point {p:?} at k={k}");
                }
            }
            k += 7.0;
        }
        // Far away lines miss entirely.
        assert!(diag_down(rect, 10000.0).is_none());
        assert!(diag_up(rect, -10000.0).is_none());
    }
}
