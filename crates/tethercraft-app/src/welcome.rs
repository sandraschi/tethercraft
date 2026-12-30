//! The welcome screen: one line that says what the app is, three starter
//! cards that each do one thing with one click, and three readiness pills
//! that report state checked now (fleet standard CRAFT_WELCOME_SCREEN).
//!
//! It never opens before the R1 safety question is answered, and it says
//! nothing about this PC that was not looked up.

use crate::i18n::Lang;
use crate::skin::Skin;
use crate::ui::HostingKpi;
use eframe::egui;

/// What the user picked on the welcome screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WelcomeAction {
    /// Search the local network for hosts.
    FindPcs,
    /// Open the form that adds a PC by address.
    AddPc,
    /// Open the guide to hosting; hosting itself starts from a terminal.
    ShareGuide,
    Help,
    Close,
}

/// What the three pills report, looked up by the app on every frame.
pub struct Readiness {
    pub hosting: HostingKpi,
    pub peers: usize,
    pub tailscale: bool,
}

/// Is the Tailscale program installed: at `TAILSCALE_BIN`, in its usual
/// folder, or on PATH?
pub fn tailscale_installed() -> bool {
    let bin = crate::tailscale_bin();
    if std::path::Path::new(&bin).is_file() {
        return true;
    }
    let names = [bin.clone(), format!("{bin}.exe")];
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| names.iter().any(|n| dir.join(n).is_file()))
    })
}

/// Draw the screen. `show_on_startup` follows the checkbox.
pub fn draw(
    ctx: &egui::Context,
    skin: &Skin,
    loc: Lang,
    ready: &Readiness,
    show_on_startup: &mut bool,
) -> Option<WelcomeAction> {
    let mut action = None;
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        action = Some(WelcomeAction::Close);
    }
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("welcome_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0_f32, egui::Color32::from_black_alpha(150));
            if resp.clicked() {
                action = Some(WelcomeAction::Close);
            }
        });

    let width = (screen.width() - 72.0).clamp(240.0, 800.0);
    let height = (screen.height() - 72.0).max(200.0);
    egui::Window::new("welcome")
        .id(egui::Id::new("welcome_window"))
        .title_bar(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .frame(
            egui::Frame::new()
                .corner_radius(10.0_f32)
                .fill(skin.bg)
                .stroke(egui::Stroke::new(1.2_f32, skin.muted))
                .inner_margin(egui::Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            egui::ScrollArea::vertical()
                .max_height(height)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        emblem(ui, skin);
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(concat!(
                                    "TetherCraft ",
                                    env!("CARGO_PKG_VERSION")
                                ))
                                .size(24.0)
                                .strong()
                                .color(skin.text),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(tl!(
                                        loc,
                                        "See and help your own PCs and those of people you trust, directly and encrypted."
                                    ))
                                    .size(14.5)
                                    .color(skin.text),
                                )
                                .wrap(),
                            );
                        });
                    });
                    ui.add_space(14.0);

                    let cards = [
                        (
                            tl!(loc, "Find PCs on this network"),
                            tl!(
                                loc,
                                "Looks for PCs that are sharing with TetherCraft right now and lets you add them."
                            ),
                            tl!(loc, "Search the network"),
                            WelcomeAction::FindPcs,
                        ),
                        (
                            tl!(loc, "Add a PC by address"),
                            tl!(
                                loc,
                                "For a PC that is not on this network, for example over Tailscale. You need its address and the password chosen there."
                            ),
                            tl!(loc, "Add a PC"),
                            WelcomeAction::AddPc,
                        ),
                        (
                            tl!(loc, "Share this PC"),
                            tl!(
                                loc,
                                "Sharing starts with one command in a terminal, and you accept every visitor by a click. The guide shows how."
                            ),
                            tl!(loc, "Open the guide"),
                            WelcomeAction::ShareGuide,
                        ),
                    ];
                    if width >= 620.0 {
                        ui.columns(3, |cols| {
                            for (col, (title, text, button, on_click)) in cols.iter_mut().zip(&cards)
                            {
                                if card(col, skin, title, text, button, 140.0) {
                                    action = Some(*on_click);
                                }
                            }
                        });
                    } else {
                        for (title, text, button, on_click) in &cards {
                            if card(ui, skin, title, text, button, 0.0) {
                                action = Some(*on_click);
                            }
                            ui.add_space(6.0);
                        }
                    }
                    ui.add_space(14.0);

                    ui.horizontal_wrapped(|ui| {
                        let (text, ok) = match ready.hosting {
                            HostingKpi::Allowed => (tl!(loc, "Sharing this PC: allowed"), true),
                            HostingKpi::QuestionOpen => {
                                (tl!(loc, "Sharing this PC: answer the safety question"), false)
                            }
                            HostingKpi::OutgoingOnly => {
                                (tl!(loc, "Sharing this PC: closed for 24 hours"), false)
                            }
                        };
                        pill(ui, skin, &text, ok);
                        if ready.peers == 0 {
                            pill(ui, skin, &tl!(loc, "Address book: empty"), false);
                        } else {
                            pill(
                                ui,
                                skin,
                                &tln!(
                                    loc,
                                    "Address book: {n} PC",
                                    "Address book: {n} PCs",
                                    ready.peers
                                ),
                                true,
                            );
                        }
                        if ready.tailscale {
                            pill(ui, skin, &tl!(loc, "Tailscale: installed"), true);
                        } else {
                            pill(ui, skin, &tl!(loc, "Tailscale: not found (optional)"), false);
                        }
                    });
                    ui.add_space(10.0);
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(
                            show_on_startup,
                            tl!(loc, "Show this welcome screen on startup"),
                        );
                        if ui.button(tl!(loc, "Help")).clicked() {
                            action = Some(WelcomeAction::Help);
                        }
                        if ui
                            .button(egui::RichText::new(tl!(loc, "Go to the Board")).strong())
                            .clicked()
                        {
                            action = Some(WelcomeAction::Close);
                        }
                    });
                });
        });
    action
}

fn card(
    ui: &mut egui::Ui,
    skin: &Skin,
    title: &str,
    text: &str,
    button: &str,
    min_height: f32,
) -> bool {
    let mut clicked = false;
    egui::Frame::group(ui.style())
        .fill(skin.panel)
        .stroke(egui::Stroke::new(1.0_f32, skin.muted))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_min_height(min_height);
                ui.label(
                    egui::RichText::new(title)
                        .size(15.5)
                        .strong()
                        .color(skin.accent),
                );
                ui.add_space(4.0);
                ui.label(egui::RichText::new(text).size(13.5).color(skin.text));
                ui.add_space(10.0);
                clicked = ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(button)
                                .size(14.0)
                                .strong()
                                .color(skin.bg),
                        )
                        .fill(skin.accent),
                    )
                    .clicked();
            });
        });
    clicked
}

/// One checked fact: the ok colour when it is there, else the warning colour.
fn pill(ui: &mut egui::Ui, skin: &Skin, text: &str, ok: bool) {
    let color = if ok { skin.ok } else { skin.warn };
    egui::Frame::new()
        .fill(skin.panel)
        .stroke(egui::Stroke::new(1.0_f32, color))
        .corner_radius(10.0_f32)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(13.0).color(color));
        });
}

/// The program icon as vectors: two screens joined by one cable.
fn emblem(ui: &mut egui::Ui, skin: &Skin) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let at = |x: f32, y: f32| rect.min + egui::vec2(x, y) * (56.0 / 256.0);
    p.rect_filled(rect, 12.0_f32, skin.panel);
    p.rect_stroke(
        egui::Rect::from_min_max(at(38.0, 44.0), at(142.0, 118.0)),
        3.0_f32,
        egui::Stroke::new(3.0_f32, skin.text),
        egui::StrokeKind::Middle,
    );
    p.line(
        vec![
            at(90.0, 122.0),
            at(90.0, 154.0),
            at(98.0, 172.0),
            at(116.0, 178.0),
        ],
        egui::Stroke::new(3.5_f32, skin.warn),
    );
    p.rect_filled(
        egui::Rect::from_min_max(at(112.0, 136.0), at(218.0, 214.0)),
        3.0_f32,
        skin.accent,
    );
}

#[cfg(test)]
mod tests {
    use crate::help_center::HelpItem;
    use crate::ui::{AppSection, ControllerUi};
    use eframe::egui;
    use egui_kittest::kittest::Queryable;

    /// One PC in the book: an empty Board has an "Add a PC" button of its own.
    fn peer() -> crate::board::PeerCard {
        crate::board::PeerCard {
            id: "desk".to_string(),
            alias: String::new(),
            addr: None,
            has_key: false,
            tier: "stranger".to_string(),
            tags: String::new(),
            favorite: false,
        }
    }

    fn window<'a>(w: f32, h: f32) -> egui_kittest::Harness<'a, ControllerUi> {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(w, h))
            .build_eframe(|_cc| ControllerUi::new(vec![peer()], false, false, None));
        harness.state_mut().welcome_open = true;
        harness.run_steps(3);
        harness
    }

    #[test]
    fn the_cards_do_what_they_say() {
        let mut h = window(1000.0, 700.0);
        h.get_by_label("Add a PC").click();
        h.run_steps(3);
        assert!(!h.state().welcome_open);
        assert!(h.state().peer_modal.is_some());

        let mut h = window(1000.0, 700.0);
        h.get_by_label("Open the guide").click();
        h.run_steps(3);
        assert!(!h.state().welcome_open && h.state().help_center.open);
    }

    #[test]
    fn escape_closes_it_and_the_help_menu_brings_it_back() {
        let mut h = window(1000.0, 700.0);
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(!h.state().welcome_open);
        h.state_mut().run_help_item(HelpItem::Welcome);
        assert!(h.state().welcome_open);
    }

    #[test]
    fn the_safety_question_comes_first() {
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .build_eframe(|_cc| ControllerUi::new(Vec::new(), false, true, None));
        h.state_mut().welcome_open = true;
        h.run_steps(3);
        assert!(h.query_by_label("Open the guide").is_none());
        assert!(h.query_by_label("Yes / not sure").is_some());
    }

    #[test]
    fn every_language_fits_a_small_window() {
        for lang in crate::i18n::Lang::ALL {
            let mut h = window(640.0, 480.0);
            h.state_mut().settings.locale = lang.code().to_string();
            h.run_steps(3);
            assert!(h.state().welcome_open);
        }
    }

    #[test]
    fn an_empty_board_offers_buttons_not_a_command() {
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .build_eframe(|_cc| ControllerUi::new(Vec::new(), false, false, None));
        h.run_steps(3);
        assert_eq!(h.state().section, AppSection::Board);
        h.get_by_label("Add a PC").click();
        h.run_steps(3);
        assert!(h.state().peer_modal.is_some());
    }
}
