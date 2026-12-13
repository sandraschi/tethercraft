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
