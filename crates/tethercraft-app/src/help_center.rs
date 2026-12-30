//! Help Center and Help menu, per CRAFT_MENU_BAR_STANDARD section 2.3 B.
//!
//! `HELP.md` at the repo root is compiled in and split on its `## ` headings;
//! the seven standard sections become tabs, plus Bundled Skills and Project
//! Files & Docs. The parts that are data (sections, tab list, sizes, the menu
//! order, the shortcut list) live here as plain functions so tests check them
//! without a window.

use eframe::egui;

/// `HELP.md` as compiled into this build.
pub const HELP_MD: &str = include_str!("../../../HELP.md");
/// The agent skill this app ships.
pub const SKILL_MD: &str = include_str!("../../../skills/tethercraft-remote/SKILL.md");

/// The seven `HELP.md` headings the standard requires, spelled exactly.
pub const REQUIRED_HEADINGS: [&str; 7] = [
    "Get Started",
    "Functions",
    "Usage (GUI, CLI & MCP)",
    "Tips & Tricks",
    "Common Pitfalls & Safety",
    "Planned Extensions",
    "Other Crafts",
];

/// Help Center tabs, in the order of the left tab list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HelpTab {
    #[default]
    GetStarted,
    Functions,
    Usage,
    Tips,
    Pitfalls,
    Planned,
    OtherCrafts,
    Skills,
    Docs,
}

impl HelpTab {
    pub const ALL: [HelpTab; 9] = [
        HelpTab::GetStarted,
        HelpTab::Functions,
        HelpTab::Usage,
        HelpTab::Tips,
        HelpTab::Pitfalls,
        HelpTab::Planned,
        HelpTab::OtherCrafts,
        HelpTab::Skills,
        HelpTab::Docs,
    ];

    /// Label in the tab list and heading of the pane.
    pub fn title(self) -> &'static str {
        match self {
            HelpTab::GetStarted => "Get Started",
            HelpTab::Functions => "Functions",
            HelpTab::Usage => "Usage",
            HelpTab::Tips => "Tips & Tricks",
            HelpTab::Pitfalls => "Pitfalls & Safety",
            HelpTab::Planned => "Planned Extensions",
            HelpTab::OtherCrafts => "Other Crafts",
            HelpTab::Skills => "Bundled Skills",
            HelpTab::Docs => "Project Files & Docs",
        }
    }

    /// The `HELP.md` heading this tab shows, for the seven standard tabs.
    pub fn heading(self) -> Option<&'static str> {
        match self {
            HelpTab::GetStarted => Some(REQUIRED_HEADINGS[0]),
            HelpTab::Functions => Some(REQUIRED_HEADINGS[1]),
            HelpTab::Usage => Some(REQUIRED_HEADINGS[2]),
            HelpTab::Tips => Some(REQUIRED_HEADINGS[3]),
            HelpTab::Pitfalls => Some(REQUIRED_HEADINGS[4]),
            HelpTab::Planned => Some(REQUIRED_HEADINGS[5]),
            HelpTab::OtherCrafts => Some(REQUIRED_HEADINGS[6]),
            HelpTab::Skills | HelpTab::Docs => None,
        }
    }
}

/// Body of the `## <heading>` section of `md`, without the heading line,
/// trimmed. `None` when the heading is not there. A heading matches only when
/// spelled exactly.
pub fn section<'a>(md: &'a str, heading: &str) -> Option<&'a str> {
    let mut start: Option<usize> = None;
    let mut offset = 0usize;
    for line in md.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        if let Some(title) = bare.strip_prefix("## ") {
            if let Some(s) = start {
                return md.get(s..offset).map(str::trim);
            }
            if title.trim() == heading {
                start = Some(offset + line.len());
            }
        }
        offset += line.len();
    }
    start.and_then(|s| md.get(s..)).map(str::trim)
}

/// The required headings `md` lacks.
#[cfg(test)]
fn missing_sections(md: &str) -> Vec<&'static str> {
    REQUIRED_HEADINGS
        .iter()
        .copied()
        .filter(|h| section(md, h).is_none())
        .collect()
}

/// What a Help Center tab shows, as markdown.
pub fn tab_markdown(tab: HelpTab) -> String {
    match tab {
        HelpTab::Skills => SKILL_MD.to_string(),
        HelpTab::Docs => HELP_MD.to_string(),
        _ => {
            let heading = tab.heading().unwrap_or_default();
            match section(HELP_MD, heading) {
                Some(body) => body.to_string(),
                None => format!(
                    "**This build's HELP.md has no `## {heading}` section yet.** That is a gap in the help, not something you did wrong."
                ),
            }
        }
    }
}

/// Documents embedded for the Project Files & Docs tab: name and text.
pub const DOCS: &[(&str, &str)] = &[
    ("HELP.md", HELP_MD),
    ("README.md", include_str!("../../../README.md")),
    ("docs/TOOLS.md", include_str!("../../../docs/TOOLS.md")),
    (
        "docs/FEATURES.md",
        include_str!("../../../docs/FEATURES.md"),
    ),
    (
        "docs/THREAT_MODEL.md",
        include_str!("../../../docs/THREAT_MODEL.md"),
    ),
    ("SECURITY.md", include_str!("../../../SECURITY.md")),
    ("CHANGELOG.md", include_str!("../../../CHANGELOG.md")),
];

/// One Help menu entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpItem {
    CommandPalette,
    KeyboardShortcuts,
    Separator,
    Tab(HelpTab),
    Licenses,
    About,
    /// Reopen the welcome screen.
    Welcome,
}

/// The Help menu, top to bottom.
pub fn help_menu() -> Vec<HelpItem> {
    vec![
        HelpItem::CommandPalette,
        HelpItem::KeyboardShortcuts,
        HelpItem::Welcome,
        HelpItem::Separator,
        HelpItem::Tab(HelpTab::GetStarted),
        HelpItem::Tab(HelpTab::Usage),
        HelpItem::Tab(HelpTab::Tips),
        HelpItem::Tab(HelpTab::Pitfalls),
        HelpItem::Tab(HelpTab::Planned),
        HelpItem::Tab(HelpTab::Skills),
        HelpItem::Tab(HelpTab::Docs),
        HelpItem::Separator,
        HelpItem::Licenses,
        HelpItem::About,
    ]
}

/// Label of one Help menu entry.
pub fn help_item_label(item: HelpItem) -> &'static str {
    match item {
        HelpItem::CommandPalette => "Command Palette...",
        HelpItem::KeyboardShortcuts => "Keyboard Shortcuts...",
        HelpItem::Separator => "",
        HelpItem::Tab(HelpTab::GetStarted) => "Getting Started...",
        HelpItem::Tab(HelpTab::Usage) => "Usage (GUI, CLI & MCP)...",
        HelpItem::Tab(HelpTab::Tips) => "Tips & Tricks...",
        HelpItem::Tab(HelpTab::Pitfalls) => "Common Pitfalls & Safety...",
        HelpItem::Tab(HelpTab::Planned) => "Planned Extensions...",
        HelpItem::Tab(HelpTab::Skills) => "Bundled Skills...",
        HelpItem::Tab(HelpTab::Docs) => "Project Files & Docs...",
        HelpItem::Tab(HelpTab::Functions) => "Functions...",
        HelpItem::Tab(HelpTab::OtherCrafts) => "Other Crafts...",
        HelpItem::Licenses => "Licenses & Notices...",
        HelpItem::About => "About TetherCraft",
        HelpItem::Welcome => "Welcome Screen...",
    }
}

/// Hotkey shown next to a Help menu entry, if any.
pub fn help_item_hotkey(item: HelpItem) -> Option<&'static str> {
    match item {
        HelpItem::CommandPalette => Some("Ctrl+Shift+P"),
        HelpItem::KeyboardShortcuts => Some("F1"),
        _ => None,
    }
}

/// Size the Help Center opens at in a window of `avail` points: about 75% by
/// 80%, at least 760 by 520, never larger than the window.
pub fn help_center_size(avail: [f32; 2]) -> [f32; 2] {
    let fit = |share: f32, min: f32, max: f32| (max * share).max(min).min(max);
    [fit(0.75, 760.0, avail[0]), fit(0.80, 520.0, avail[1])]
}

/// One row of the Keyboard Shortcuts dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub group: &'static str,
    pub keys: &'static str,
    pub action: &'static str,
}

/// Every shortcut the window answers to, by group.
pub const SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        group: "Help",
        keys: "F1",
        action: "Keyboard Shortcuts (this list)",
    },
    Shortcut {
        group: "Help",
        keys: "Ctrl+/",
        action: "Keyboard Shortcuts (this list)",
    },
    Shortcut {
        group: "Help",
        keys: "Ctrl+Shift+P",
        action: "Command Palette",
    },
    Shortcut {
        group: "Help",
        keys: "Ctrl+K",
        action: "Command Palette",
    },
    Shortcut {
        group: "Help",
        keys: "Esc",
        action: "Close the open dialog",
    },
    Shortcut {
        group: "Window",
        keys: "Ctrl+,",
        action: "Open Settings (skins, backdrops, LLM)",
    },
    Shortcut {
        group: "Window",
        keys: "Ctrl+B",
        action: "Switch the section navigation between the top button bar and the sidebar",
    },
    Shortcut {
        group: "Window",
        keys: "Ctrl+wheel",
        action: "Zoom the session image",
    },
    Shortcut {
        group: "Window",
        keys: "Ctrl+0",
        action: "Reset the session zoom",
    },
    Shortcut {
        group: "Board",
        keys: "Double-click a card",
        action: "Open the Connect dialog for that PC",
    },
    Shortcut {
        group: "Session",
        keys: "F11",
        action: "Fullscreen on or off (hides the window chrome)",
    },
    Shortcut {
        group: "Session",
        keys: "Esc (in fullscreen)",
        action: "Leave fullscreen",
    },
    Shortcut {
        group: "Session",
        keys: "Any other key",
        action: "Goes to the remote PC. The Help keys above work outside the Session tab only, so the remote PC still gets F1 and Ctrl+K.",
    },
    Shortcut {
        group: "Chat",
        keys: "Enter",
        action: "Send the chat line",
    },
];

/// Shortcuts whose keys, action or group contain every word of `query`.
pub fn filter_shortcuts(query: &str) -> Vec<&'static Shortcut> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    SHORTCUTS
        .iter()
        .filter(|s| {
            let hay = format!("{} {} {}", s.group, s.keys, s.action).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

/// The Help Center window: open flag, current tab, the document picked on
/// the Project Files & Docs tab, and the markdown renderer's cache.
#[derive(Default)]
pub struct HelpCenter {
    pub open: bool,
    pub tab: HelpTab,
    pub doc: usize,
    cache: egui_commonmark::CommonMarkCache,
}

impl HelpCenter {
    /// Open on `tab`.
    pub fn open_tab(&mut self, tab: HelpTab) {
        self.open = true;
        self.tab = tab;
    }

    /// The markdown the current tab shows.
    fn current_text(&self) -> String {
        match self.tab {
            HelpTab::Docs => DOCS
                .get(self.doc)
                .map(|(_, text)| (*text).to_string())
                .unwrap_or_else(|| HELP_MD.to_string()),
            tab => tab_markdown(tab),
        }
    }

    /// Draw the Help Center (B.2): side tab list, a reading column of
    /// rendered markdown, a Copy button, resizable and movable, Esc closes.
    pub fn show(&mut self, ctx: &egui::Context, skin: &crate::skin::Skin, loc: crate::i18n::Lang) {
        if !self.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
            return;
        }
        let avail = ctx.screen_rect().size();
        let [w, h] = help_center_size([avail.x, avail.y]);
        let mut open = true;
        let mut copy: Option<String> = None;
        egui::Window::new(tl!(loc, "TetherCraft Help"))
            .id(egui::Id::new("help_center"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([w, h])
            .min_size([760.0_f32.min(avail.x), 520.0_f32.min(avail.y)])
            .frame(egui::Frame::window(&ctx.style()).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                // Plain columns, not SidePanel/CentralPanel: panels inside a
                // Window size the frame to the side panel only and the text
                // spills out of it (seen in the first golden).
                let full = ui.available_size();
                ui.set_min_size(full);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(200.0);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for tab in HelpTab::ALL {
                            let label = egui::RichText::new(crate::i18n::t(loc, tab.title()))
                                .size(16.0)
                                .color(skin.text);
                            if ui
                                .add_sized(
                                    [188.0, 30.0],
                                    egui::Button::selectable(self.tab == tab, label),
                                )
                                .clicked()
                            {
                                self.tab = tab;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        let text = self.current_text();
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(crate::i18n::t(loc, self.tab.title()))
                                    .size(22.0)
                                    .strong()
                                    .color(skin.accent),
                            );
                            if self.tab == HelpTab::Docs {
                                let current =
                                    DOCS.get(self.doc).map(|(n, _)| *n).unwrap_or("HELP.md");
                                egui::ComboBox::from_id_salt("help_center_doc")
                                    .selected_text(current)
                                    .show_ui(ui, |ui| {
                                        for (i, (name, _)) in DOCS.iter().enumerate() {
                                            ui.selectable_value(&mut self.doc, i, *name);
                                        }
                                    });
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .button(tl!(loc, "Copy"))
                                        .on_hover_text(tl!(loc, "Copy this page as markdown"))
                                        .clicked()
                                    {
                                        copy = Some(text.clone());
                                    }
                                },
                            );
                        });
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .id_salt(("help_center_scroll", self.tab.title(), self.doc))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let style = ui.style_mut();
                                style.text_styles.insert(
                                    egui::TextStyle::Body,
                                    egui::FontId::proportional(16.0),
                                );
                                style.text_styles.insert(
                                    egui::TextStyle::Monospace,
                                    egui::FontId::monospace(14.0),
                                );
                                style.text_styles.insert(
                                    egui::TextStyle::Heading,
                                    egui::FontId::proportional(22.0),
                                );
                                style.spacing.item_spacing.y = 8.0;
                                style.visuals.override_text_color = Some(skin.text);
                                ui.set_max_width(680.0_f32.min(ui.available_width()));
                                egui_commonmark::CommonMarkViewer::new().show(
                                    ui,
                                    &mut self.cache,
                                    &text,
                                );
                            });
                    });
                });
            });
        if !open {
            self.open = false;
        }
        if let Some(text) = copy {
            ctx.copy_text(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression: on Sandra's screen the debug build panicked with
    /// "Negative width makes no sense" when the Help Center opened. Drive
    /// the window headless through several frames at window sizes from
    /// tiny to large; debug asserts are live in tests.
    #[test]
    fn help_center_survives_any_window_size() {
        let skin = &crate::skin::SKINS[0];
        for (w, h) in [
            (200.0, 150.0),
            (480.0, 320.0),
            (800.0, 600.0),
            (1280.0, 800.0),
            (2560.0, 1440.0),
        ] {
            for tab in HelpTab::ALL {
                let ctx = egui::Context::default();
                let mut hc = HelpCenter::default();
                hc.open_tab(tab);
                for _ in 0..4 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(w, h),
                        )),
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| hc.show(ctx, skin, crate::i18n::Lang::En));
                }
                assert!(hc.open, "{w}x{h} {tab:?}: window closed itself");
            }
        }
    }

    #[test]
    fn section_parser_matches_exact_headings_only() {
        let md = "# Title\n\nintro\n\n## Get Started\n\n1. one\n2. two\n\n## Get Started Later\n\nother\n\n## Functions\nfunc body\n";
        assert!(section(md, "Get Started") == Some("1. one\n2. two"));
        assert!(section(md, "Functions") == Some("func body"));
        assert!(section(md, "Get Started Later") == Some("other"));
        assert!(section(md, "Tips & Tricks").is_none());
        // A ### heading with the same words is not a section.
        assert!(section("### Functions\nx\n", "Functions").is_none());
    }

    #[test]
    fn help_md_has_the_seven_sections() {
        assert!(
            missing_sections(HELP_MD).is_empty(),
            "HELP.md lacks: {:?}",
            missing_sections(HELP_MD)
        );
    }

    fn words(text: &str) -> usize {
        text.split_whitespace().count()
    }

    #[test]
    fn help_md_sections_meet_their_minimums() {
        let get = |h: &str| section(HELP_MD, h).unwrap_or_default();
        let started = get("Get Started");
        for n in 1..=5 {
            assert!(
                started.lines().any(|l| l.starts_with(&format!("{n}. "))),
                "Get Started lacks step {n}"
            );
        }
        let usage = get("Usage (GUI, CLI & MCP)");
        for sub in [
            "### In the window",
            "### On the command line",
            "### For agents (MCP)",
        ] {
            assert!(usage.contains(sub), "Usage lacks {sub}");
        }
        let bullets = |t: &str| t.lines().filter(|l| l.starts_with("- ")).count();
        assert!(bullets(get("Tips & Tricks")) >= 5, "fewer than 5 tips");
        assert!(
            bullets(get("Common Pitfalls & Safety")) >= 3,
            "fewer than 3 pitfalls"
        );
        assert!(
            get("Other Crafts").contains('|'),
            "Other Crafts has no table"
        );
        for h in REQUIRED_HEADINGS {
            let n = words(get(h));
            assert!(n >= 60, "{h} has only {n} words");
        }
    }

    /// The ten topics of the retired Help page live on in HELP.md.
    #[test]
    fn help_md_keeps_the_old_help_page_topics() {
        let depth = section(HELP_MD, "In Depth").unwrap_or_default();
        for title in [
            "Quick Start",
            "Peer Board",
            "QUIC, GPU & Audio",
            "Trust & Safety",
            "Use Cases",
            "Why not RustDesk?",
            "Relay (NAT)",
            "Service & CLI",
            "Skins & Chat",
            "Troubleshooting",
        ] {
            assert!(
                depth.contains(&format!("### {title}")),
                "missing topic {title}"
            );
        }
        assert!(
            depth.contains("--password-file"),
            "the password rule is still there"
        );
        assert!(
            !depth.contains("left sidebar includes"),
            "old sidebar wording"
        );
    }

    #[test]
    fn help_md_has_no_em_dash() {
        assert!(!HELP_MD.contains('\u{2014}'));
    }

    #[test]
    fn every_tab_has_real_content() {
        for tab in HelpTab::ALL {
            let md = tab_markdown(tab);
            assert!(words(&md) >= 40, "{} tab is nearly empty", tab.title());
        }
        // The docs tab carries the whole HELP.md, not only the seven sections.
        assert!(tab_markdown(HelpTab::Docs).contains("Scam Resistance"));
        assert!(tab_markdown(HelpTab::Skills).contains("tethercraft"));
    }

    #[test]
    fn help_menu_follows_the_standard_order() {
        let labels: Vec<&str> = help_menu().into_iter().map(help_item_label).collect();
        assert!(
            labels
                == vec![
                    "Command Palette...",
                    "Keyboard Shortcuts...",
                    "Welcome Screen...",
                    "",
                    "Getting Started...",
                    "Usage (GUI, CLI & MCP)...",
                    "Tips & Tricks...",
                    "Common Pitfalls & Safety...",
                    "Planned Extensions...",
                    "Bundled Skills...",
                    "Project Files & Docs...",
                    "",
                    "Licenses & Notices...",
                    "About TetherCraft",
                ],
            "got {labels:?}"
        );
    }

    #[test]
    fn help_center_opens_large_but_inside_the_window() {
        assert!(help_center_size([1280.0, 800.0]) == [960.0, 640.0]);
        assert!(help_center_size([900.0, 600.0]) == [760.0, 520.0]);
        assert!(help_center_size([700.0, 480.0]) == [700.0, 480.0]);
        assert!(help_center_size([2560.0, 1440.0]) == [1920.0, 1152.0]);
    }

    #[test]
    fn shortcuts_cover_the_help_keys_and_filter() {
        let keys: Vec<&str> = SHORTCUTS.iter().map(|s| s.keys).collect();
        for k in ["F1", "Ctrl+Shift+P", "Ctrl+K", "Ctrl+B", "Ctrl+,", "Esc"] {
            assert!(keys.contains(&k), "no shortcut row for {k}");
        }
        assert!(filter_shortcuts("").len() == SHORTCUTS.len());
        let zoom = filter_shortcuts("ZOOM");
        assert!(!zoom.is_empty());
        assert!(zoom.iter().all(|s| {
            format!("{} {} {}", s.group, s.keys, s.action)
                .to_lowercase()
                .contains("zoom")
        }));
        assert!(filter_shortcuts("no-such-thing").is_empty());
    }
}
