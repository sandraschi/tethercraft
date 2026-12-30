//! TetherCraft interface translations, on `craft-i18n` (storytold/craft-libs).
//!
//! Same shape as StudioCraft's `i18n` module: English text is the key
//! (CRAFT_I18N_STANDARD section 4, `key_model = "english"`), the engine,
//! row format, CLDR plurals and locale matching all live in `craft-i18n`, and
//! this module only supplies TetherCraft's catalogs plus a thin `Lang` the UI
//! code is written against. Catalogs are compiled in; nothing is read at
//! runtime. Machine text (errors, log lines, CLI and MCP output) stays English.

use std::sync::LazyLock;

/// A locale the window can be shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    En,
    De,
    Fr,
    Es,
    Ja,
    Ko,
    Zh,
}

impl Lang {
    pub const ALL: [Self; 7] = [
        Self::En,
        Self::De,
        Self::Fr,
        Self::Es,
        Self::Ja,
        Self::Ko,
        Self::Zh,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
            Self::Fr => "fr",
            Self::Es => "es",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::Zh => "zh",
        }
    }

    /// The language's name in that language. Japanese, Korean and Chinese
    /// names are offered only when a CJK face is installed (see
    /// `cjk_available`), so they never render as boxes.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::De => "Deutsch",
            Self::Fr => "Français",
            Self::Es => "Español",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::Zh => "中文",
        }
    }

    /// Needs a CJK face to draw.
    pub fn is_cjk(self) -> bool {
        matches!(self, Self::Ja | Self::Ko | Self::Zh)
    }

    /// Parse a saved code or a system tag: any case, `-` or `_`, region and
    /// script ignored. Unknown tags are English.
    pub fn from_code(code: &str) -> Self {
        let base = code
            .trim()
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match base.as_str() {
            "de" => Self::De,
            "fr" => Self::Fr,
            "es" => Self::Es,
            "ja" => Self::Ja,
            "ko" => Self::Ko,
            "zh" => Self::Zh,
            _ => Self::En,
        }
    }

    fn to_craft(self) -> craft_i18n::Lang {
        ENGINE
            .from_code(self.code())
            .unwrap_or(craft_i18n::Lang::EN)
    }
}

/// The catalogs, one per locale (locale, shared catalog, this app's catalog).
static EMBEDDED: &craft_i18n::Embedded = &[
    ("en", "", include_str!("../i18n/en.tsv")),
    ("de", "", include_str!("../i18n/de.tsv")),
    ("fr", "", include_str!("../i18n/fr.tsv")),
    ("es", "", include_str!("../i18n/es.tsv")),
    ("ja", "", include_str!("../i18n/ja.tsv")),
    ("ko", "", include_str!("../i18n/ko.tsv")),
    ("zh", "", include_str!("../i18n/zh.tsv")),
    // Pseudo-locales (CRAFT_I18N_STANDARD 2.4): embedded so the catalog
    // tests check them, never offered in the Language menu.
    ("en-XA", "", include_str!("../i18n/en-XA.tsv")),
    ("ar-XB", "", include_str!("../i18n/ar-XB.tsv")),
];

/// Locales with complete catalogs. Whether the picker shows ja, ko and zh
/// also depends on the machine's fonts: `offered_here`.
pub static OFFERED: &[Lang] = &Lang::ALL;

static ENGINE: LazyLock<craft_i18n::I18n> = LazyLock::new(|| {
    let offered: Vec<&str> = OFFERED.iter().map(|l| l.code()).collect();
    // English is the key itself; the engine reports a catalog for it as a problem.
    let (i18n, problems) = craft_i18n::I18n::new(&EMBEDDED[1..], &offered);
    for p in &problems {
        eprintln!("translation catalog: {p}");
    }
    i18n
});

/// Parse the catalogs now, so the first frame does not pay for it.
pub fn init() {
    LazyLock::force(&ENGINE);
}

/// English-as-key lookup. Never fails: a missing row is the English itself.
pub fn t(lang: Lang, key: &str) -> String {
    ENGINE.t(lang.to_craft(), key).to_string()
}

/// Plural lookup: `one` and `other` are the English forms with `{n}`; the
/// locale's CLDR rules pick the form.
pub fn trn(lang: Lang, one: &str, other: &str, n: u64) -> String {
    ENGINE.trn(lang.to_craft(), n, one, other)
}

/// Fill `{name}` placeholders; values are bidi-isolated by the engine.
pub fn fmt(template: &str, args: &[(&str, &str)]) -> String {
    craft_i18n::fmt(template, args)
}

/// The machine's interface language, English when nothing matches.
pub fn system_lang() -> Lang {
    Lang::from_code(ENGINE.code(ENGINE.system_lang()))
}

/// The language for a saved setting: "auto" (or empty) follows the system;
/// a CJK choice on a machine without a CJK face shows English, not boxes.
pub fn resolve(setting: &str) -> Lang {
    let setting = setting.trim().to_ascii_lowercase();
    let lang = if setting.is_empty() || setting == "auto" {
        system_lang()
    } else {
        Lang::from_code(&setting)
    };
    if lang.is_cjk() && !cjk_available() {
        Lang::En
    } else {
        lang
    }
}

/// The language saved in ui.json, for windows that do not own the
/// settings (the host panel). Tests never read the machine's file.
pub fn saved_lang() -> Lang {
    #[cfg(test)]
    {
        Lang::En
    }
    #[cfg(not(test))]
    {
        resolve(&crate::skin::UiSettings::load().locale)
    }
}

/// Locales this machine can show: complete catalogs, and a CJK face for
/// ja, ko and zh ("offered locales are a font statement").
pub fn offered_here() -> Vec<Lang> {
    let cjk = cjk_available();
    OFFERED
        .iter()
        .copied()
        .filter(|l| !l.is_cjk() || cjk)
        .collect()
}

/// Every problem found while parsing the catalogs (tests; at runtime
/// `init` prints them to stderr).
#[cfg(test)]
pub fn check_all() -> Vec<String> {
    ENGINE.check_all()
}

// ---- CJK fonts ---------------------------------------------------------
//
// The same faces and order as craft-fonts (craft-biz), which needs egui
// 0.37; TetherCraft is on 0.32, so this is the small part it needs. Replace
// with craft-fonts when TetherCraft moves to egui 0.37.

/// Japanese first: Han characters shared by ja, zh and ko then take the
/// Japanese form.
const CJK: [(&str, &[&str]); 3] = [
    (
        "font-cjk-ja",
        &[
            "YuGothR.ttc",
            "YuGothM.ttc",
            "meiryo.ttc",
            "msgothic.ttc",
            "NotoSansCJK-Regular.ttc",
        ],
    ),
    (
        "font-cjk-zh",
        &[
            "msyh.ttc",
            "simsun.ttc",
            "PingFang.ttc",
            "Hiragino Sans GB.ttc",
            "STHeiti Light.ttc",
        ],
    ),
    ("font-cjk-ko", &["malgun.ttf", "AppleSDGothicNeo.ttc"]),
];

/// Downward shift of CJK glyphs, as a fraction of the font size, so they
/// share the Latin baseline (checked in the board_ja golden).
const CJK_Y_OFFSET: f32 = 0.18;

fn font_dirs() -> Vec<std::path::PathBuf> {
    [
        std::env::var("WINDIR")
            .ok()
            .map(|w| std::path::Path::new(&w).join("Fonts")),
        Some(std::path::PathBuf::from("/usr/share/fonts/opentype/noto")),
        Some(std::path::PathBuf::from("/System/Library/Fonts")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn font_path(names: &[&str]) -> Option<std::path::PathBuf> {
    let dirs = font_dirs();
    names
        .iter()
        .find_map(|name| dirs.iter().map(|d| d.join(name)).find(|p| p.is_file()))
}

/// True when the machine has a face for at least one CJK script. Looked up
/// once per run; the UI asks every frame.
pub fn cjk_available() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| CJK.iter().any(|(_, files)| font_path(files).is_some()))
}

/// Install the CJK faces on this context once, when a CJK locale is shown.
pub fn ensure_cjk_fonts(ctx: &eframe::egui::Context) {
    let id = eframe::egui::Id::new("tethercraft_cjk_fonts");
    if ctx.data(|d| d.get_temp::<bool>(id)).is_some() {
        return;
    }
    let ok = install_cjk_fonts(ctx);
    ctx.data_mut(|d| d.insert_temp(id, ok));
}

/// Append the system CJK faces to the end of egui's default fallback
/// chains, so Latin text keeps its look and CJK only fills gaps. Returns
/// false when no CJK face was found. Called only when a CJK locale is
/// chosen: the files are 15 to 30 MB.
pub fn install_cjk_fonts(ctx: &eframe::egui::Context) -> bool {
    use eframe::egui::{FontData, FontDefinitions, FontFamily, FontTweak};
    let mut defs = FontDefinitions::default();
    let mut added: Vec<String> = Vec::new();
    for (key, files) in CJK {
        if let Some(bytes) = font_path(files).and_then(|p| std::fs::read(p).ok()) {
            // The CJK faces carry taller ascent metrics than egui's Latin
            // face, so their glyphs sat above the Latin baseline (seen in
            // the board_ja golden). Shift them down to line up.
            let tweak = FontTweak {
                y_offset_factor: CJK_Y_OFFSET,
                ..FontTweak::default()
            };
            defs.font_data.insert(
                key.to_string(),
                std::sync::Arc::new(FontData::from_owned(bytes).tweak(tweak)),
            );
            added.push(key.to_string());
        }
    }
    if added.is_empty() {
        return false;
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        defs.families
            .entry(family)
            .or_default()
            .extend(added.iter().cloned());
    }
    ctx.set_fonts(defs);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_parse_clean() {
        let problems = check_all();
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn missing_text_stays_english_and_german_is_german() {
        for lang in Lang::ALL {
            assert_eq!(t(lang, "No such text anywhere"), "No such text anywhere");
        }
        assert_eq!(t(Lang::De, "Settings"), "Einstellungen");
        assert_eq!(t(Lang::En, "Settings"), "Settings");
    }

    #[test]
    fn plurals_come_from_cldr() {
        assert_eq!(trn(Lang::En, "{n} peer", "{n} peers", 1), "1 peer");
        assert_eq!(trn(Lang::En, "{n} peer", "{n} peers", 3), "3 peers");
        assert_eq!(trn(Lang::De, "{n} peer", "{n} peers", 3), "3 Gegenstellen");
    }

    #[test]
    fn codes_round_trip_and_unknown_is_english() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), lang);
        }
        assert_eq!(Lang::from_code("de-AT"), Lang::De);
        assert_eq!(Lang::from_code("zh_Hant_TW"), Lang::Zh);
        assert_eq!(Lang::from_code("tlh"), Lang::En);
    }

    /// The Latin locales are offered everywhere, so egui's bundled faces
    /// must draw their letters: real umlauts, no transliteration.
    #[test]
    fn bundled_fonts_draw_the_latin_locales() {
        let ctx = eframe::egui::Context::default();
        let _ = ctx.run(eframe::egui::RawInput::default(), |_| {});
        let font = eframe::egui::FontId::proportional(14.0);
        for c in "ÄÖÜäöüß€ÉÈÀÇéèàçêëîïôûùÑñáíóú¿¡«»".chars() {
            assert!(
                ctx.fonts(|f| f.has_glyph(&font, c)),
                "bundled font cannot draw {c:?}"
            );
        }
    }

    /// Every catalog has the same set of source rows as en.tsv, and each
    /// row keeps the source's `{placeholders}`.
    #[test]
    fn every_catalog_has_every_row_with_its_placeholders() {
        let rows = |tsv: &'static str| -> Vec<(String, String)> {
            tsv.lines()
                .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
                .filter_map(|l| {
                    let mut parts = l.split('\t');
                    let _context = parts.next()?;
                    Some((parts.next()?.to_string(), parts.next()?.to_string()))
                })
                .collect()
        };
        let holes = |s: &str| -> Vec<String> {
            let mut out: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(name, _)| name.to_string()))
                .collect();
            out.sort();
            // Plural rows repeat {n} once per form, and the number of forms
            // differs by language: compare which placeholders, not how often.
            out.dedup();
            out
        };
        let en: Vec<String> = rows(EMBEDDED[0].2).into_iter().map(|(s, _)| s).collect();
        for (code, _, tsv) in EMBEDDED.iter().skip(1) {
            let theirs = rows(tsv);
            let sources: Vec<&String> = theirs.iter().map(|(s, _)| s).collect();
            for s in &en {
                assert!(sources.contains(&s), "{code}.tsv has no row for {s:?}");
            }
            for (source, translation) in &theirs {
                assert!(
                    en.contains(source),
                    "{code}.tsv has an extra row {source:?}"
                );
                assert!(
                    !translation.trim().is_empty(),
                    "{code}: empty for {source:?}"
                );
                assert_eq!(holes(source), holes(translation), "{code}: {source:?}");
                assert!(
                    !translation.contains('\u{2014}'),
                    "{code}: em dash in {source:?}"
                );
            }
        }
    }

    /// Keys the code passes from a variable, which the literal scan below
    /// cannot see: section titles, board columns, the Help menu and tabs.
    #[test]
    fn every_dynamic_key_has_a_row() {
        use crate::help_center::{help_item_label, help_menu, HelpItem, HelpTab};
        let en = EMBEDDED[0].2;
        let mut keys: Vec<&str> = Vec::new();
        keys.extend(crate::ui::AppSection::ALL.iter().map(|s| s.title()));
        for col in crate::board::BoardCol::ALL {
            keys.push(col.title());
            keys.push(col.hint());
        }
        keys.extend(
            help_menu()
                .into_iter()
                .filter(|i| *i != HelpItem::Separator)
                .map(help_item_label),
        );
        keys.extend(HelpTab::ALL.iter().map(|t| t.title()));
        keys.push(crate::ui::NAV_TOGGLE_LABEL);
        let mut missing: Vec<&str> = keys
            .into_iter()
            .filter(|k| !en.lines().any(|l| l.split('\t').nth(1) == Some(*k)))
            .collect();
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "no en.tsv row for: {missing:?}");
    }

    /// The extraction check of `craft-gates i18n` for the english key
    /// model: every literal handed to tl!, tlf! or tln! has a row.
    #[test]
    fn every_looked_up_literal_has_a_row() {
        let sources = [
            include_str!("ui.rs"),
            include_str!("welcome.rs"),
            include_str!("help_center.rs"),
            include_str!("board.rs"),
            include_str!("host_panel.rs"),
            include_str!("files_ui.rs"),
            include_str!("osk.rs"),
        ];
        let en = EMBEDDED[0].2;
        let mut missing: Vec<String> = Vec::new();
        for src in sources {
            for macro_name in ["tl!(", "tlf!(", "tln!("] {
                for chunk in src.split(macro_name).skip(1) {
                    // The literals inside the call, up to its closing paren.
                    let call = chunk.split(");").next().unwrap_or("");
                    let mut lits = call.split('"').skip(1).step_by(2);
                    // A plural row's key is "one|other".
                    let key = if macro_name == "tln!(" {
                        match (lits.next(), lits.next()) {
                            (Some(one), Some(other)) => Some(format!("{one}|{other}")),
                            _ => None,
                        }
                    } else {
                        lits.next().map(str::to_string)
                    };
                    if let Some(key) = key {
                        if !en
                            .lines()
                            .any(|l| l.split('\t').nth(1) == Some(key.as_str()))
                        {
                            missing.push(key);
                        }
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "no en.tsv row for: {missing:?}");
    }
}
