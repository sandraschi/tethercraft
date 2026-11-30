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
        },
        PeerCard {
            id: "kaffeehaus".to_string(),
            alias: String::new(),
            addr: Some("192.168.178.20:21120".to_string()),
            has_key: false,
            tier: "stranger".to_string(),
        },
        PeerCard {
            id: "archive-box".to_string(),
            alias: "Archive".to_string(),
            addr: None,
            has_key: false,
            tier: "stranger".to_string(),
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
