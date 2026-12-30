//! Golden screenshots: the window rendered headless through egui_kittest,
//! committed under `tests/snapshots/`. A failing golden means the look
//! changed: inspect the `.new.png` next to it, then fix the code or bless
//! the new gold with `UPDATE_SNAPSHOTS=1` (kittest convention).
//!
//! Note: kittest uses egui's bundled fonts (ASCII + Latin-1), so the status
//! dot renders as a tofu box here. On a real Windows desktop the system font
//! fallback draws the intended glyph. Layout, skins, and backdrops are what
//! these goldens guard.

use crate::board::PeerCard;
use crate::ui::ControllerUi;

/// Goldens need a real GPU (wgpu renderer), so they stay ignored in normal
/// runs including GPU-less CI. Run explicitly on a GPU machine; bless new
/// looks with UPDATE_SNAPSHOTS=1 (writes tests/snapshots/{name}.png).
#[allow(dead_code)]
fn demo_peers() -> Vec<PeerCard> {
    vec![
        PeerCard {
            id: "goliath".to_string(),
            alias: "Goliath Desk".to_string(),
            addr: Some("192.168.178.10:21120".to_string()),
            has_key: true,
            tier: "trusted_helper".to_string(),
            tags: "homelab, gpu".to_string(),
            favorite: true,
        },
        PeerCard {
            id: "kaffeehaus".to_string(),
            alias: String::new(),
            addr: Some("192.168.178.20:21120".to_string()),
            has_key: false,
            tier: "stranger".to_string(),
            tags: String::new(),
            favorite: false,
        },
        PeerCard {
            id: "archive-box".to_string(),
            alias: "Archive".to_string(),
            addr: None,
            has_key: false,
            tier: "stranger".to_string(),
            tags: String::new(),
            favorite: false,
        },
    ]
}

fn board_shot(name: &str, skin: &str, backdrop: &str, card_style: &str) {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1280.0, 800.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        let app = harness.state_mut();
        app.settings.skin = skin.to_string();
        app.settings.backdrop = backdrop.to_string();
        app.settings.card_style = card_style.to_string();
    }
    harness.run_steps(8);
    harness.snapshot(name);
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_default_skin() {
    board_shot("board_default", "Tether Dark", "Solid", "Clean Flat");
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_baroque_damask() {
    board_shot(
        "board_baroque",
        "Baroque Velvet & Gold",
        "Gold Damask",
        "Baroque Double Frame",
    );
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn dial_modal_password_prompt() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1280.0, 800.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        // Pinned explicitly: goldens must not depend on the machine's ui.json.
        let app = harness.state_mut();
        app.settings.skin = "Tether Dark".to_string();
        app.settings.backdrop = "Solid".to_string();
        app.settings.card_style = "Clean Flat".to_string();
        app.request_connect("goliath");
    }
    harness.run_steps(8);
    harness.snapshot("dial_modal");
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn tofu_banner_first_contact() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1280.0, 800.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        let app = harness.state_mut();
        // Pinned explicitly: goldens must not depend on the machine's ui.json.
        app.settings.skin = "Baroque Velvet & Gold".to_string();
        app.settings.backdrop = "Gold Damask".to_string();
        app.settings.card_style = "Baroque Double Frame".to_string();
        app.tofu_notice = Some(crate::ui::TofuNotice {
            peer_id: "kaffeehaus".to_string(),
            words: "echidna kestrel lumen trail zephyr eagle wolf garnet".to_string(),
            key_hex: "e4db6c2f9a6f78a75a1d542dc14acf8e04db9ea4055bff3f16510e860d455d67".to_string(),
        });
    }
    harness.run_steps(8);
    harness.snapshot("tofu_banner");
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn settings_appearance() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1280.0, 800.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        let app = harness.state_mut();
        // Pinned explicitly: goldens must not depend on the machine's ui.json.
        app.settings.skin = "Baroque Velvet & Gold".to_string();
        app.settings.backdrop = "Gold Damask".to_string();
        app.settings.card_style = "Baroque Double Frame".to_string();
        app.show_section(crate::ui::AppSection::Settings);
    }
    harness.run_steps(8);
    harness.snapshot("settings");
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn dashboard_idle_hero() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1280.0, 800.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        // Pinned explicitly: goldens must not depend on the machine's ui.json.
        let app = harness.state_mut();
        app.settings.skin = "Tether Dark".to_string();
        app.settings.backdrop = "Solid".to_string();
        app.settings.card_style = "Clean Flat".to_string();
        app.show_section(crate::ui::AppSection::Dashboard);
    }
    harness.run_steps(8);
    harness.snapshot("dashboard_idle");
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn logs_page_with_filter() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1280.0, 800.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        // Pinned explicitly: goldens must not depend on the machine's ui.json.
        let app = harness.state_mut();
        app.settings.skin = "Tether Dark".to_string();
        app.settings.backdrop = "Solid".to_string();
        app.settings.card_style = "Clean Flat".to_string();
        // Fixed lines: push_audit stamps the wall clock, which a golden cannot hold.
        app.audit = vec![
            "21:14:02 dial goliath over quic".to_string(),
            "21:14:03 session started with goliath".to_string(),
            "21:15:40 chat sent".to_string(),
            "21:15:41 chat received from host".to_string(),
            "21:17:09 file download started: notes.txt".to_string(),
        ];
        app.logs_filter = "chat".to_string();
        app.show_section(crate::ui::AppSection::Logs);
    }
    harness.run_steps(8);
    harness.snapshot("logs_page");
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn tools_page_lists_verbs() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1280.0, 800.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        // Pinned explicitly: goldens must not depend on the machine's ui.json.
        let app = harness.state_mut();
        app.settings.skin = "Tether Dark".to_string();
        app.settings.backdrop = "Solid".to_string();
        app.settings.card_style = "Clean Flat".to_string();
        // Pinned so the golden does not depend on an MCP binary next to the
        // test program.
        app.tools_mcp = Some(Ok(vec![
            crate::pages::ToolRow {
                name: "sessions".to_string(),
                about: "open live sessions (read-only)".to_string(),
            },
            crate::pages::ToolRow {
                name: "connect".to_string(),
                about: "dial a peer and hold the session (needs confirm)".to_string(),
            },
        ]));
        app.show_section(crate::ui::AppSection::Tools);
    }
    harness.run_steps(8);
    harness.snapshot("tools_page");
}

/// One golden of a dialog over the Board, with the skin pinned.
#[allow(dead_code)]
fn dialog_shot(name: &str, skin: &str, open: impl FnOnce(&mut ControllerUi)) {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1280.0, 800.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        // Pinned explicitly: goldens must not depend on the machine's ui.json.
        let app = harness.state_mut();
        app.settings.skin = skin.to_string();
        app.settings.backdrop = "Solid".to_string();
        app.settings.card_style = "Clean Flat".to_string();
        open(app);
    }
    harness.run_steps(8);
    harness.snapshot(name);
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn help_center_get_started() {
    dialog_shot("help_center", "Tether Dark", |app| {
        app.run_help_item(crate::help_center::HelpItem::Tab(
            crate::help_center::HelpTab::GetStarted,
        ));
    });
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn help_center_light_skin_usage() {
    dialog_shot("help_center_light", "Daylight Booth", |app| {
        app.run_help_item(crate::help_center::HelpItem::Tab(
            crate::help_center::HelpTab::Usage,
        ));
    });
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn keyboard_shortcuts_dialog() {
    dialog_shot("shortcuts", "Tether Dark", |app| {
        app.run_help_item(crate::help_center::HelpItem::KeyboardShortcuts);
    });
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn about_dialog() {
    dialog_shot("about", "Tether Dark", |app| {
        app.run_help_item(crate::help_center::HelpItem::About);
    });
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_light_skin() {
    dialog_shot("board_light", "Daylight Booth", |_| {});
}

/// Regression sweep, no GPU needed: every page and every Help dialog at
/// window sizes from cramped to large, a few frames each, with debug
/// asserts live. Sandra's debug build died on "Negative width makes no
/// sense" at startup on her screen; the fixed 1280x800 goldens never hit it.
#[test]
fn every_page_and_dialog_survives_any_window_size() {
    use crate::help_center::{HelpItem, HelpTab};
    // Sandra hit it by dragging the window edge, which passes through
    // slivers; the panic fires on any single frame at a bad size.
    let sizes = [
        (40.0, 40.0),
        (120.0, 700.0),
        (220.0, 700.0),
        (1280.0, 60.0),
        (320.0, 240.0),
        (640.0, 480.0),
        (900.0, 600.0),
        (1280.0, 800.0),
        (1920.0, 1080.0),
        (3440.0, 1440.0),
    ];
    let dialogs: [Option<HelpItem>; 5] = [
        None,
        Some(HelpItem::CommandPalette),
        Some(HelpItem::KeyboardShortcuts),
        Some(HelpItem::Tab(HelpTab::Usage)),
        Some(HelpItem::About),
    ];
    let looks = [
        ("Tether Dark", "Solid", "Clean Flat"),
        // Sandra's own ui.json when the panic hit.
        (
            "Baroque Velvet & Gold",
            "Gold Damask",
            "Baroque Double Frame",
        ),
        ("Daylight Booth", "Solid", "Clean Flat"),
    ];
    for (w, h) in sizes {
        for (skin, backdrop, card) in looks {
            for section in crate::ui::AppSection::ALL {
                for dialog in dialogs {
                    let mut harness = egui_kittest::Harness::builder()
                        .with_size(eframe::egui::vec2(w, h))
                        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
                    {
                        let app = harness.state_mut();
                        app.settings.skin = skin.to_string();
                        app.settings.backdrop = backdrop.to_string();
                        app.settings.card_style = card.to_string();
                        app.show_section(section);
                        if let Some(item) = dialog {
                            app.run_help_item(item);
                        }
                    }
                    harness.run_steps(4);
                }
            }
        }
    }
}

/// Narrow-window goldens: Sandra saw cards drawn over each other after
/// making the window narrower. Board and Dashboard at two widths each.
fn narrow_shot(name: &str, width: f32, section: crate::ui::AppSection) {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(width, 700.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        let app = harness.state_mut();
        app.settings.skin = "Tether Dark".to_string();
        app.settings.backdrop = "Solid".to_string();
        app.settings.card_style = "Clean Flat".to_string();
        app.show_section(section);
    }
    harness.run_steps(8);
    harness.snapshot(name);
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_narrow_900() {
    narrow_shot("board_narrow_900", 900.0, crate::ui::AppSection::Board);
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_narrow_640() {
    narrow_shot("board_narrow_640", 640.0, crate::ui::AppSection::Board);
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn dashboard_narrow_900() {
    narrow_shot(
        "dashboard_narrow_900",
        900.0,
        crate::ui::AppSection::Dashboard,
    );
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn dashboard_narrow_640() {
    narrow_shot(
        "dashboard_narrow_640",
        640.0,
        crate::ui::AppSection::Dashboard,
    );
}

/// The widest card style at the narrowest width that still gets three
/// columns: the Baroque double frame must not spill into the next column.
#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_baroque_narrow_900() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(900.0, 700.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        let app = harness.state_mut();
        app.settings.skin = "Baroque Velvet & Gold".to_string();
        app.settings.backdrop = "Gold Damask".to_string();
        app.settings.card_style = "Baroque Double Frame".to_string();
        app.show_section(crate::ui::AppSection::Board);
    }
    harness.run_steps(8);
    harness.snapshot("board_baroque_narrow_900");
}

/// Navigation as a left sidebar (Ctrl+B), Board with its peer toolbar.
#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_nav_sidebar() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1280.0, 800.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        let app = harness.state_mut();
        app.settings.skin = "Tether Dark".to_string();
        app.settings.backdrop = "Solid".to_string();
        app.settings.card_style = "Clean Flat".to_string();
        app.settings.nav_sidebar = true;
        app.show_section(crate::ui::AppSection::Board);
    }
    harness.run_steps(8);
    harness.snapshot("board_nav_sidebar");
}

/// Navigation as a left sidebar on a narrow window.
#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_nav_sidebar_narrow_640() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(640.0, 700.0))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        let app = harness.state_mut();
        app.settings.skin = "Tether Dark".to_string();
        app.settings.backdrop = "Solid".to_string();
        app.settings.card_style = "Clean Flat".to_string();
        app.settings.nav_sidebar = true;
        app.show_section(crate::ui::AppSection::Board);
    }
    harness.run_steps(8);
    harness.snapshot("board_nav_sidebar_narrow_640");
}

/// i18n screenshots (CRAFT_I18N_STANDARD section 4, item 8): the window in
/// German and in Japanese, beside the English goldens.
fn locale_shot(name: &str, locale: &str, section: crate::ui::AppSection) {
    locale_shot_at(name, locale, section, 1280.0, 800.0);
}

fn locale_shot_at(name: &str, locale: &str, section: crate::ui::AppSection, w: f32, h: f32) {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(w, h))
        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
    {
        let app = harness.state_mut();
        app.settings.skin = "Tether Dark".to_string();
        app.settings.backdrop = "Solid".to_string();
        app.settings.card_style = "Clean Flat".to_string();
        app.settings.locale = locale.to_string();
        app.show_section(section);
    }
    harness.run_steps(8);
    harness.snapshot(name);
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_german() {
    locale_shot("board_de", "de", crate::ui::AppSection::Board);
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn dashboard_german() {
    locale_shot("dashboard_de", "de", crate::ui::AppSection::Dashboard);
}

/// German labels are the longest: the narrow window must still wrap the
/// toolbar and stack the columns without anything drawn over anything.
#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_german_narrow_640() {
    locale_shot_at(
        "board_de_narrow_640",
        "de",
        crate::ui::AppSection::Board,
        640.0,
        700.0,
    );
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn dashboard_german_narrow_640() {
    locale_shot_at(
        "dashboard_de_narrow_640",
        "de",
        crate::ui::AppSection::Dashboard,
        640.0,
        700.0,
    );
}

#[test]
#[ignore = "needs GPU and a CJK system font: wgpu renderer for golden screenshots"]
fn board_japanese() {
    locale_shot("board_ja", "ja", crate::ui::AppSection::Board);
}

/// Every page and Help dialog in every language, at a narrow and a wide
/// size, without a GPU: longer German words and CJK text must not break
/// the layout asserts either.
#[test]
fn every_page_survives_every_language() {
    use crate::help_center::{HelpItem, HelpTab};
    for lang in crate::i18n::Lang::ALL {
        for (w, h) in [(640.0, 480.0), (1280.0, 800.0)] {
            for section in crate::ui::AppSection::ALL {
                for dialog in [
                    None,
                    Some(HelpItem::Tab(HelpTab::GetStarted)),
                    Some(HelpItem::About),
                ] {
                    let mut harness = egui_kittest::Harness::builder()
                        .with_size(eframe::egui::vec2(w, h))
                        .build_eframe(|_cc| ControllerUi::new(demo_peers(), false, false, None));
                    {
                        let app = harness.state_mut();
                        app.settings.locale = lang.code().to_string();
                        app.show_section(section);
                        if let Some(item) = dialog {
                            app.run_help_item(item);
                        }
                    }
                    harness.run_steps(3);
                }
            }
        }
    }
}

fn welcome_shot(name: &str, skin: &str, locale: &str, w: f32, h: f32) {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(w, h))
        .build_eframe(|_cc| ControllerUi::new(Vec::new(), false, false, None));
    {
        let app = harness.state_mut();
        app.settings.skin = skin.to_string();
        app.settings.locale = locale.to_string();
        app.welcome_open = true;
    }
    harness.run_steps(8);
    harness.snapshot(name);
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn welcome_dark_light_german_narrow() {
    welcome_shot("welcome", "Tether Dark", "en", 1100.0, 720.0);
    welcome_shot("welcome_light", "Daylight Booth", "en", 1100.0, 720.0);
    welcome_shot("welcome_de", "Tether Dark", "de", 1100.0, 720.0);
    welcome_shot("welcome_narrow_640", "Tether Dark", "en", 640.0, 480.0);
}

#[test]
#[ignore = "needs GPU: wgpu renderer for golden screenshots"]
fn board_empty() {
    let mut harness = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1100.0, 720.0))
        .build_eframe(|_cc| ControllerUi::new(Vec::new(), false, false, None));
    harness.run_steps(8);
    harness.snapshot("board_empty");
}
