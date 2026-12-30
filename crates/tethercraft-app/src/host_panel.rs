//! Visible host panel (PRD section 5, R2, R7).
//!
//! `tethercraft host` runs this always-on-top window on the main thread for
//! as long as it hosts. Idle it says the PC is waiting for a connection; during
//! a session it shows a red banner with the peer, its tier and fingerprint
//! words, and an End session button. Every new connection is put to the local
//! user as an Allow/Deny prompt; no answer within `ACCEPT_TIMEOUT_SECS` is a
//! Deny. Closing the window stops hosting, so the host can never keep running
//! with its indicator hidden.
//!
//! The window is excluded from screen capture, so the remote side never sees
//! the prompt or banner, and a global emergency hotkey ends the session from any
//! window (see host_win). Not yet here: the Windows service variant, which
//! needs the user-session helper (Phase A3).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use eframe::egui;
use tethercraft_core::TetherError;
use tethercraft_host::serve::{AcceptDecision, AcceptFn, AcceptRequest, HostEvent, SessionControl};

/// Below the controller's 30 s handshake read timeout, so a late answer can
/// never arrive after the controller already gave up.
pub const ACCEPT_TIMEOUT_SECS: u64 = 25;

/// One pending admission question and the channel the answer goes back on.
pub struct PromptMsg {
    pub req: AcceptRequest,
    pub reply: mpsc::SyncSender<AcceptDecision>,
}

/// Accept callback for `ServeConfig`: hands the request to the panel and waits
/// for the user. A closed panel or no answer in time is a Deny.
pub fn prompt_via_panel(tx: mpsc::Sender<PromptMsg>) -> AcceptFn {
    Arc::new(move |req: &AcceptRequest| {
        let (reply, answer) = mpsc::sync_channel(1);
        if tx
            .send(PromptMsg {
                req: req.clone(),
                reply,
            })
            .is_err()
        {
            return AcceptDecision::Deny;
        }
        answer
            .recv_timeout(Duration::from_secs(ACCEPT_TIMEOUT_SECS))
            .unwrap_or(AcceptDecision::Deny)
    })
}

struct LiveSession {
    peer_id: String,
    tier: String,
    words: String,
    control: Arc<SessionControl>,
    since: Instant,
    recording: Option<String>,
    /// R4: title of the window currently hidden from the caller.
    shield: Option<String>,
    /// R5: open risk warning (score, signal names).
    risk: Option<(u8, Vec<String>)>,
    chat_log: Vec<String>,
    chat_reply: String,
}

pub struct HostPanel {
    summary: String,
    stop: Arc<AtomicBool>,
    prompts: mpsc::Receiver<PromptMsg>,
    events: mpsc::Receiver<HostEvent>,
    pending: Option<(PromptMsg, Instant)>,
    live: Option<LiveSession>,
    last_ended: Option<String>,
    zoom: f32,
    /// R6: where the last evidence bundle went.
    last_blocked: Option<String>,
    /// Bring the window to the front on the next frame (risk warning).
    raise: bool,
    /// Set by the global hotkey thread.
    hotkey_hit: Arc<AtomicBool>,
    hotkey_global: bool,
    capture_hidden: bool,
    /// Interface language, from the saved setting.
    lang: crate::i18n::Lang,
}

impl HostPanel {
    pub fn new(
        summary: String,
        stop: Arc<AtomicBool>,
        prompts: mpsc::Receiver<PromptMsg>,
        events: mpsc::Receiver<HostEvent>,
    ) -> Self {
        Self {
            summary,
            stop,
            prompts,
            events,
            pending: None,
            live: None,
            last_ended: None,
            zoom: 1.0,
            last_blocked: None,
            raise: false,
            hotkey_hit: Arc::new(AtomicBool::new(false)),
            hotkey_global: false,
            capture_hidden: false,
            lang: crate::i18n::saved_lang(),
        }
    }

    /// Pull session events and, when no question is open, the next prompt.
    fn pump(&mut self, now: Instant) {
        while let Ok(ev) = self.events.try_recv() {
            self.apply_event(ev, now);
        }
        if self.pending.is_none() {
            if let Ok(msg) = self.prompts.try_recv() {
                self.pending = Some((msg, now));
            }
        }
        self.expire_prompt(now);
    }

    fn apply_event(&mut self, ev: HostEvent, now: Instant) {
        match ev {
            HostEvent::SessionStarted {
                peer_id,
                tier,
                words,
                control,
                recording,
            } => {
                self.live = Some(LiveSession {
                    peer_id,
                    tier,
                    words,
                    control,
                    since: now,
                    recording,
                    shield: None,
                    risk: None,
                    chat_log: Vec::new(),
                    chat_reply: String::new(),
                });
            }
            HostEvent::Shield { on, window } => {
                if let Some(live) = self.live.as_mut() {
                    live.shield = on.then_some(window);
                }
            }
            HostEvent::RiskAlert { score, reasons } => {
                if let Some(live) = self.live.as_mut() {
                    live.risk = Some((score, reasons));
                    self.raise = true;
                    if !cfg!(test) {
                        crate::siren::sound();
                    }
                }
            }
            HostEvent::Blocked { evidence } => {
                self.last_blocked = Some(match evidence {
                    Some(p) => format!("caller blocked; evidence saved to {p}"),
                    None => "caller blocked (no evidence file could be written)".to_string(),
                });
            }
            HostEvent::SessionEnded { peer_id, ended } => {
                self.live = None;
                self.last_ended = Some(format!("last session: {peer_id} ({ended})"));
            }
            HostEvent::ChatMsg { from, text } => {
                if let Some(live) = self.live.as_mut() {
                    live.chat_log.push(format!("{from}: {text}"));
                    if live.chat_log.len() > 50 {
                        live.chat_log.remove(0);
                    }
                }
            }
        }
    }

    fn answer(&mut self, decision: AcceptDecision) {
        if let Some((msg, _)) = self.pending.take() {
            let _ = msg.reply.send(decision);
        }
    }

    fn expire_prompt(&mut self, now: Instant) {
        let expired = self.pending.as_ref().is_some_and(|(_, at)| {
            now.duration_since(*at) >= Duration::from_secs(ACCEPT_TIMEOUT_SECS)
        });
        if expired {
            self.answer(AcceptDecision::Deny);
        }
    }

    fn end_live(&mut self) {
        if let Some(live) = &self.live {
            live.control.end.store(true, Ordering::Relaxed);
        }
    }

    /// R6: end the session, block the caller's device key, save evidence.
    fn block_live(&mut self) {
        if let Some(live) = &self.live {
            live.control.block.store(true, Ordering::Relaxed);
        }
    }

    /// R5: the local user read the warning and continues on purpose.
    fn continue_after_risk(&mut self) {
        if let Some(live) = self.live.as_mut() {
            live.control.risk_continue.store(true, Ordering::Relaxed);
            live.risk = None;
        }
    }

    fn prompt_ui(&mut self, ui: &mut egui::Ui, now: Instant) {
        let Some((msg, at)) = &self.pending else {
            return;
        };
        let left = ACCEPT_TIMEOUT_SECS.saturating_sub(now.duration_since(*at).as_secs());
        let req = &msg.req;
        let mut choice = None;
        egui::Frame::new()
            .fill(egui::Color32::from_rgb(40, 40, 0))
            .stroke(egui::Stroke::new(3.0_f32, egui::Color32::YELLOW))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.heading(tl!(self.lang, "Someone wants to connect to this PC"));
                ui.label(format!("device: {}", req.peer_id));
                ui.label(format!("trust: {}", req.tier));
                ui.label(format!("their words: {}", req.words));
                if req.first_contact {
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        "This device has never connected before.",
                    );
                }
                if req.tier == "stranger" {
                    ui.colored_label(
                        egui::Color32::from_rgb(255, 140, 140),
                        "If a caller, email or pop-up told you to accept this, click Deny and hang up. \
                         Banks, Microsoft and the police never ask for remote access.",
                    );
                }
                ui.label(format!("would get: {:?}", req.grants));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let deny = egui::Button::new(egui::RichText::new("Deny").size(20.0))
                        .fill(egui::Color32::from_rgb(120, 0, 0));
                    if ui.add(deny).clicked() {
                        choice = Some(AcceptDecision::Deny);
                    }
                    ui.add_space(24.0);
                    if ui
                        .add(egui::Button::new(egui::RichText::new("Allow").size(16.0)))
                        .clicked()
                    {
                        choice = Some(AcceptDecision::Accept);
                    }
                });
                ui.label(format!("denied automatically in {left} s"));
            });
        if let Some(c) = choice {
            self.answer(c);
        }
    }

    fn live_ui(&mut self, ui: &mut egui::Ui, now: Instant) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let mins = now.duration_since(live.since).as_secs() / 60;
        let mut action = None;
        if let Some((score, reasons)) = &live.risk {
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(90, 60, 0))
                .stroke(egui::Stroke::new(4.0_f32, egui::Color32::YELLOW))
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.heading("STOP. This looks like a scam.");
                    ui.label(format!(
                        "The caller can no longer see your screen or use your mouse and keyboard. \
                         They cannot see this message. (risk {score})"
                    ));
                    for r in reasons {
                        ui.label(format!("- {}", reason_text(r)));
                    }
                    ui.label(
                        "Banks, Microsoft and the police never ask you to let them into your computer. \
                         If someone is on the phone with you now, hang up.",
                    );
                    ui.add_space(8.0);
                    let block = egui::Button::new(
                        egui::RichText::new("End session and block this caller").size(20.0),
                    )
                    .fill(egui::Color32::from_rgb(120, 0, 0));
                    if ui.add(block).clicked() {
                        action = Some("block");
                    }
                    ui.add_space(6.0);
                    if ui.button(tl!(self.lang, "I know this person, continue")).clicked() {
                        action = Some("continue");
                    }
                });
        } else {
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(110, 0, 0))
                .stroke(egui::Stroke::new(3.0_f32, egui::Color32::WHITE))
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.heading(tl!(self.lang, "SOMEONE IS CONNECTED TO THIS PC"));
                    ui.label(format!("device: {}", live.peer_id));
                    ui.label(format!("trust: {}   connected {mins} min", live.tier));
                    ui.label(format!("their words: {}", live.words));
                    match &live.recording {
                        Some(path) => ui.label(format!("Recorded on this PC: {path}")),
                        None => ui.label(tl!(self.lang, "Not recorded (trusted peer)")),
                    };
                    if let Some(w) = &live.shield {
                        ui.colored_label(
                            egui::Color32::YELLOW,
                            format!("Hidden from the caller: {w}"),
                        );
                    }
                    ui.add_space(6.0);
                    if !live.chat_log.is_empty() {
                        ui.separator();
                        ui.label("Chat:");
                        for line in live.chat_log.iter().rev().take(4).rev() {
                            ui.small(line);
                        }
                    }
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut live.chat_reply)
                                .hint_text("Reply to controller..."),
                        );
                        let send_clicked = ui.small_button("Send").clicked();
                        if (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                            || send_clicked
                        {
                            let msg = std::mem::take(&mut live.chat_reply).trim().to_string();
                            if !msg.is_empty() {
                                live.chat_log.push(format!("you: {msg}"));
                                if let Ok(mut q) = live.control.chat_out.lock() {
                                    q.push(msg);
                                }
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let b = egui::Button::new(egui::RichText::new("End session").size(22.0))
                            .fill(egui::Color32::BLACK);
                        if ui.add(b).clicked() {
                            action = Some("end");
                        }
                        ui.add_space(16.0);
                        if ui.button(tl!(self.lang, "End and block caller")).clicked() {
                            action = Some("block");
                        }
                    });
                    ui.small(if self.hotkey_global {
                        format!(
                            "Emergency key from any window: {}",
                            crate::host_win::HOTKEY_LABEL
                        )
                    } else {
                        format!(
                            "Emergency key (another program holds the global one, so click here first): {}",
                            crate::host_win::HOTKEY_LABEL
                        )
                    });
                });
        }
        match action {
            Some("end") => self.end_live(),
            Some("block") => self.block_live(),
            Some("continue") => self.continue_after_risk(),
            _ => {}
        }
    }
}

impl eframe::App for HostPanel {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.lang.is_cjk() {
            crate::i18n::ensure_cjk_fonts(ctx);
        }
        let now = Instant::now();
        self.pump(now);

        let (dz, end_key, close) = ctx.input(|i| {
            (
                i.zoom_delta(),
                i.modifiers.ctrl
                    && i.modifiers.alt
                    && i.modifiers.shift
                    && i.key_pressed(egui::Key::E),
                i.viewport().close_requested(),
            )
        });
        self.zoom = crate::ui::clamp_zoom(self.zoom * dz);
        ctx.set_zoom_factor(self.zoom.clamp(0.75, 2.5));
        if end_key || self.hotkey_hit.swap(false, Ordering::Relaxed) {
            self.end_live();
        }
        if close {
            // No hidden host: closing the indicator ends the session and hosting.
            self.end_live();
            self.answer(AcceptDecision::Deny);
            self.stop.store(true, Ordering::Relaxed);
        }

        // High contrast in both themes: white on dark, never grey on white.
        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(egui::Color32::WHITE);
        ctx.set_visuals(visuals);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(tl!(self.lang, "TetherCraft host"));
            ui.monospace(&self.summary);
            ui.separator();
            if self.pending.is_some() {
                self.prompt_ui(ui, now);
            } else if self.live.is_some() {
                self.live_ui(ui, now);
            } else {
                ui.label("Waiting for a connection. Nobody is connected.");
                if let Some(last) = &self.last_ended {
                    ui.small(last);
                }
                if let Some(b) = &self.last_blocked {
                    ui.colored_label(egui::Color32::YELLOW, b);
                }
            }
            ui.separator();
            if !self.capture_hidden {
                ui.colored_label(
                    egui::Color32::YELLOW,
                    "Note: this window could not be hidden from screen capture.",
                );
            }
            ui.small("Close this window to stop hosting.");
        });
        if self.raise {
            self.raise = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

/// Plain words for an R5 signal name.
fn reason_text(signal: &str) -> &str {
    match signal {
        "BankUrlOpened" => "a bank, payment or password window was opened",
        "ShellOpened" => "a command window was opened",
        "SecuritySettings" => "security settings were opened",
        "OwnSettingsOpened" => "TetherCraft's own settings were opened",
        "YoungInstall" => "TetherCraft was installed very recently",
        "StrangerTier" => "the caller is a stranger to this PC",
        "ExecutableDownload" => "a program was downloaded",
        "BlankingRequested" => "the caller asked to blank your screen",
        other => other,
    }
}

/// Run the panel until the window closes, then stop hosting.
pub fn run(
    summary: String,
    stop: Arc<AtomicBool>,
    prompts: mpsc::Receiver<PromptMsg>,
    events: mpsc::Receiver<HostEvent>,
) -> Result<(), TetherError> {
    let panel = HostPanel::new(summary, stop.clone(), prompts, events);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("TetherCraft host")
            .with_icon(crate::app_icon())
            .with_inner_size([460.0, 380.0])
            .with_always_on_top(),
        ..Default::default()
    };
    let out = eframe::run_native(
        "TetherCraft host",
        options,
        Box::new(move |cc| {
            let mut panel = panel;
            use raw_window_handle::HasWindowHandle;
            panel.capture_hidden = cc
                .window_handle()
                .map(|h| crate::host_win::exclude_from_capture(h.as_raw()))
                .unwrap_or(false);
            let ctx = cc.egui_ctx.clone();
            panel.hotkey_global = crate::host_win::spawn_hotkey(
                panel.hotkey_hit.clone(),
                Box::new(move || ctx.request_repaint()),
            );
            Ok(Box::new(panel) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| TetherError::Invalid(format!("host panel failed: {e}")));
    stop.store(true, Ordering::Relaxed);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tethercraft_core::Permission;

    fn req() -> AcceptRequest {
        AcceptRequest {
            peer_id: "p".to_string(),
            peer_key_hex: "00".to_string(),
            words: "a b c d e f g h".to_string(),
            tier: "stranger".to_string(),
            first_contact: true,
            grants: vec![Permission::Keyboard],
        }
    }

    fn panel() -> (HostPanel, mpsc::Sender<PromptMsg>, mpsc::Sender<HostEvent>) {
        let (ptx, prx) = mpsc::channel();
        let (etx, erx) = mpsc::channel();
        (
            HostPanel::new(String::new(), Arc::new(AtomicBool::new(false)), prx, erx),
            ptx,
            etx,
        )
    }

    #[test]
    fn unanswered_prompt_is_denied_after_the_timeout() {
        let (mut p, ptx, _etx) = panel();
        let (reply, answer) = mpsc::sync_channel(1);
        let _ = ptx.send(PromptMsg { req: req(), reply });
        let t0 = Instant::now();
        p.pump(t0);
        assert!(p.pending.is_some());
        p.pump(t0 + Duration::from_secs(ACCEPT_TIMEOUT_SECS - 1));
        assert!(answer.try_recv().is_err(), "must still be waiting");
        p.pump(t0 + Duration::from_secs(ACCEPT_TIMEOUT_SECS));
        assert_eq!(answer.try_recv().ok(), Some(AcceptDecision::Deny));
        assert!(p.pending.is_none());
    }

    #[test]
    fn allow_is_sent_back_and_session_shows_until_it_ends() {
        let (mut p, ptx, etx) = panel();
        let (reply, answer) = mpsc::sync_channel(1);
        let _ = ptx.send(PromptMsg { req: req(), reply });
        let t0 = Instant::now();
        p.pump(t0);
        p.answer(AcceptDecision::Accept);
        assert_eq!(answer.try_recv().ok(), Some(AcceptDecision::Accept));

        let control = Arc::new(SessionControl::default());
        let _ = etx.send(HostEvent::SessionStarted {
            peer_id: "p".to_string(),
            tier: "stranger".to_string(),
            words: "a b c d e f g h".to_string(),
            control: control.clone(),
            recording: None,
        });
        p.pump(t0);
        assert!(p.live.is_some());
        let _ = etx.send(HostEvent::RiskAlert {
            score: 60,
            reasons: vec!["BankUrlOpened".to_string()],
        });
        p.pump(t0);
        assert!(p.live.as_ref().is_some_and(|l| l.risk.is_some()));
        assert!(p.raise, "a risk warning must bring the panel to the front");
        p.continue_after_risk();
        assert!(control.risk_continue.load(Ordering::Relaxed));
        assert!(p.live.as_ref().is_some_and(|l| l.risk.is_none()));
        p.block_live();
        assert!(control.block.load(Ordering::Relaxed));
        p.end_live();
        assert!(control.end.load(Ordering::Relaxed));
        let _ = etx.send(HostEvent::SessionEnded {
            peer_id: "p".to_string(),
            ended: "ended-by-host-user".to_string(),
        });
        p.pump(t0);
        assert!(p.live.is_none());
        assert!(p.last_ended.is_some());
    }

    #[test]
    fn closed_panel_means_deny() {
        let (ptx, prx) = mpsc::channel::<PromptMsg>();
        drop(prx);
        let ask = prompt_via_panel(ptx);
        assert_eq!(ask(&req()), AcceptDecision::Deny);
    }
}
