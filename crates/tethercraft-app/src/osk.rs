//! Switchable pointer modes (Mouse / Touch / Trackpad) and a touch-friendly
//! On-Screen Keyboard (OSK) for keyboardless tablets and future iPad use.

use std::time::{Duration, Instant};

use eframe::egui;
use tethercraft_input::InputEvent;

/// Windows Virtual-Key constants used by the On-Screen Keyboard.
pub const VK_BACK: u16 = 0x08;
pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12; // Alt
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_SPACE: u16 = 0x20;
pub const VK_PRIOR: u16 = 0x21; // Page Up
pub const VK_NEXT: u16 = 0x22; // Page Down
pub const VK_END: u16 = 0x23;
pub const VK_HOME: u16 = 0x24;
pub const VK_LEFT: u16 = 0x25;
pub const VK_UP: u16 = 0x26;
pub const VK_RIGHT: u16 = 0x27;
pub const VK_DOWN: u16 = 0x28;
pub const VK_DELETE: u16 = 0x2E;
pub const VK_LWIN: u16 = 0x5B;

const LONG_PRESS_DURATION: Duration = Duration::from_millis(450);
const DRAG_THRESHOLD_PX: f32 = 12.0;
const TRACKPAD_SENSITIVITY: f32 = 1.6;

/// How pointer/finger gestures on the remote Session canvas are translated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointerMode {
    /// Direct absolute mouse cursor (desktop default).
    #[default]
    Mouse,
    /// Direct touch-screen gestures: tap = TouchTap, long press = TouchHold (right-click),
    /// drag = TouchSwipe.
    Touch,
    /// Relative virtual trackpad for tablets/iPad: drag anywhere moves a visible
    /// remote cursor without covering the target; tap = left click; hold = right click.
    Trackpad,
    /// Relative mouse delta mode for 3D / FPS gaming: pointer motion emits raw
    /// `InputEvent::MouseDelta { dx, dy }` instead of absolute screen coordinates.
    RelMouse,
}

impl PointerMode {
    pub const ALL: [PointerMode; 4] = [
        PointerMode::Mouse,
        PointerMode::Touch,
        PointerMode::Trackpad,
        PointerMode::RelMouse,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PointerMode::Mouse => "Mouse",
            PointerMode::Touch => "Touch",
            PointerMode::Trackpad => "Trackpad",
            PointerMode::RelMouse => "Gaming",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            PointerMode::Mouse => "Direct absolute mouse pointer",
            PointerMode::Touch => "Direct touch: tap=click, hold=right-click, drag=swipe",
            PointerMode::Trackpad => {
                "Relative trackpad: drag moves cursor, tap=click, hold=right-click"
            }
            PointerMode::RelMouse => "Relative mouse deltas (3D/FPS gaming mode)",
        }
    }
}

/// Stateful gesture recognizer for Touch and Trackpad pointer modes.
#[derive(Debug, Default)]
pub struct PointerState {
    press_pos: Option<egui::Pos2>,
    press_remote: Option<(i32, i32)>,
    press_time: Option<Instant>,
    hold_fired: bool,
    dragged: bool,
    last_trackpad_pos: Option<egui::Pos2>,
    /// Virtual cursor position in remote framebuffer coordinates (Trackpad mode).
    pub cursor_x: f32,
    pub cursor_y: f32,
    cursor_inited: bool,
}

impl PointerState {
    /// Ensure virtual cursor starts centered on the remote desktop.
    pub fn ensure_cursor(&mut self, remote: (u32, u32)) {
        if !self.cursor_inited && remote.0 > 0 && remote.1 > 0 {
            self.cursor_x = (remote.0 as f32) * 0.5;
            self.cursor_y = (remote.1 as f32) * 0.5;
            self.cursor_inited = true;
        }
    }

    /// Apply a relative trackpad drag delta and return the clamped `MouseMove`.
    pub fn apply_trackpad_delta(&mut self, dx: f32, dy: f32, remote: (u32, u32)) -> InputEvent {
        self.ensure_cursor(remote);
        let max_x = remote.0.saturating_sub(1) as f32;
        let max_y = remote.1.saturating_sub(1) as f32;
        self.cursor_x = (self.cursor_x + dx * TRACKPAD_SENSITIVITY).clamp(0.0, max_x);
        self.cursor_y = (self.cursor_y + dy * TRACKPAD_SENSITIVITY).clamp(0.0, max_y);
        InputEvent::MouseMove {
            x: self.cursor_x.round() as i32,
            y: self.cursor_y.round() as i32,
        }
    }

    /// Classify a completed Touch gesture given start/end screen & remote coordinates.
    pub fn classify_touch_release(
        start_screen: egui::Pos2,
        end_screen: egui::Pos2,
        start_remote: (i32, i32),
        end_remote: (i32, i32),
        elapsed: Duration,
        hold_already_fired: bool,
    ) -> Option<InputEvent> {
        if hold_already_fired {
            return None;
        }
        let dist = start_screen.distance(end_screen);
        if dist >= DRAG_THRESHOLD_PX {
            Some(InputEvent::TouchSwipe {
                x0: start_remote.0,
                y0: start_remote.1,
                x1: end_remote.0,
                y1: end_remote.1,
            })
        } else if elapsed >= LONG_PRESS_DURATION {
            Some(InputEvent::TouchHold {
                x: start_remote.0,
                y: start_remote.1,
            })
        } else {
            Some(InputEvent::TouchTap {
                x: end_remote.0,
                y: end_remote.1,
            })
        }
    }

    /// Process egui pointer state for `Touch` or `Trackpad` mode and return any
    /// resulting `InputEvent`s to send to the host.
    pub fn poll_canvas(
        &mut self,
        ctx: &egui::Context,
        mode: PointerMode,
        rect: egui::Rect,
        remote: (u32, u32),
    ) -> Vec<InputEvent> {
        let mut out = Vec::new();
        if rect.size().x <= 0.0 || rect.size().y <= 0.0 || remote.0 == 0 || remote.1 == 0 {
            return out;
        }
        self.ensure_cursor(remote);

        let to_remote = |p: egui::Pos2| -> (i32, i32) {
            let fx = ((p.x - rect.min.x) / rect.size().x).clamp(0.0, 1.0);
            let fy = ((p.y - rect.min.y) / rect.size().y).clamp(0.0, 1.0);
            (
                (fx * remote.0 as f32).round() as i32,
                (fy * remote.1 as f32).round() as i32,
            )
        };

        let (pressed, down, released, pos_opt, scroll) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.raw_scroll_delta,
            )
        });

        if scroll.length() > 0.5 && pos_opt.is_some_and(|p| rect.contains(p)) {
            out.push(InputEvent::MouseScroll {
                dx: scroll.x.round() as i32,
                dy: scroll.y.round() as i32,
            });
        }

        if pressed {
            if let Some(p) = pos_opt {
                if rect.contains(p) {
                    self.press_pos = Some(p);
                    self.press_remote = Some(to_remote(p));
                    self.press_time = Some(Instant::now());
                    self.hold_fired = false;
                    self.dragged = false;
                    self.last_trackpad_pos = Some(p);
                }
            }
        }

        if down {
            if let (Some(start), Some(cur), Some(started)) =
                (self.press_pos, pos_opt, self.press_time)
            {
                let dist = start.distance(cur);
                if dist >= DRAG_THRESHOLD_PX {
                    self.dragged = true;
                }
                match mode {
                    PointerMode::Touch => {
                        if !self.dragged
                            && !self.hold_fired
                            && started.elapsed() >= LONG_PRESS_DURATION
                        {
                            if let Some((rx, ry)) = self.press_remote {
                                out.push(InputEvent::TouchHold { x: rx, y: ry });
                                self.hold_fired = true;
                            }
                        }
                    }
                    PointerMode::Trackpad => {
                        if let Some(prev) = self.last_trackpad_pos {
                            let d = cur - prev;
                            if d.length() > 0.25 {
                                out.push(self.apply_trackpad_delta(d.x, d.y, remote));
                            }
                        }
                        self.last_trackpad_pos = Some(cur);
                        if !self.dragged
                            && !self.hold_fired
                            && started.elapsed() >= LONG_PRESS_DURATION
                        {
                            out.push(InputEvent::MouseClick { button: 1 });
                            self.hold_fired = true;
                        }
                    }
                    PointerMode::RelMouse => {
                        if let Some(prev) = self.last_trackpad_pos {
                            let d = cur - prev;
                            let dx = (d.x * TRACKPAD_SENSITIVITY).round() as i32;
                            let dy = (d.y * TRACKPAD_SENSITIVITY).round() as i32;
                            if dx != 0 || dy != 0 {
                                out.push(InputEvent::MouseDelta { dx, dy });
                            }
                        }
                        self.last_trackpad_pos = Some(cur);
                    }
                    PointerMode::Mouse => {}
                }
            }
        }

        if released {
            if let (Some(start), Some(start_r), Some(started)) = (
                self.press_pos.take(),
                self.press_remote.take(),
                self.press_time.take(),
            ) {
                let end = pos_opt.unwrap_or(start);
                let end_r = to_remote(end);
                match mode {
                    PointerMode::Touch => {
                        if let Some(ev) = Self::classify_touch_release(
                            start,
                            end,
                            start_r,
                            end_r,
                            started.elapsed(),
                            self.hold_fired,
                        ) {
                            out.push(ev);
                        }
                    }
                    PointerMode::Trackpad | PointerMode::RelMouse => {
                        if !self.dragged && !self.hold_fired {
                            out.push(InputEvent::MouseClick { button: 0 });
                        }
                    }
                    PointerMode::Mouse => {}
                }
            }
            self.last_trackpad_pos = None;
            self.hold_fired = false;
            self.dragged = false;
        }

        out
    }

    /// Paint a crisp virtual cursor overlay on the remote canvas in Trackpad mode.
    pub fn paint_virtual_cursor(&self, ui: &egui::Ui, rect: egui::Rect, remote: (u32, u32)) {
        if !self.cursor_inited || remote.0 == 0 || remote.1 == 0 {
            return;
        }
        let fx = (self.cursor_x / remote.0 as f32).clamp(0.0, 1.0);
        let fy = (self.cursor_y / remote.1 as f32).clamp(0.0, 1.0);
        let pos = egui::pos2(
            rect.min.x + fx * rect.size().x,
            rect.min.y + fy * rect.size().y,
        );
        let painter = ui.painter();
        painter.circle_stroke(pos, 8.0, egui::Stroke::new(2.0_f32, egui::Color32::BLACK));
        painter.circle_stroke(
            pos,
            6.5,
            egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(0, 230, 180)),
        );
        painter.circle_filled(pos, 2.0, egui::Color32::WHITE);
    }
}

/// Touch-friendly On-Screen Keyboard (OSK) with sticky modifiers and tablet macros.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OskLayout {
    #[default]
    Us,
    /// German QWERTZ: y/z swapped, umlauts on the punctuation keys.
    De,
}

impl OskLayout {
    pub const ALL: [OskLayout; 2] = [OskLayout::Us, OskLayout::De];

    pub fn label(self) -> &'static str {
        match self {
            OskLayout::Us => "US",
            OskLayout::De => "DE",
        }
    }
}

#[derive(Debug, Default)]
pub struct OnScreenKeyboard {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub win: bool,
    pub show_fn: bool,
    pub layout: OskLayout,
    /// Current unfinished word, and words this session already used.
    typed: String,
    words: Vec<String>,
    /// Long-press accent popup: (base letter, where to draw it).
    accent: Option<(char, egui::Pos2)>,
    press_at: Option<Instant>,
    /// Set when a long press fired, so the release does not also type the base key.
    suppress_click: bool,
}

impl OnScreenKeyboard {
    /// Record a typed character; space, enter and punctuation commit the word.
    fn note_char(&mut self, s: &str) {
        for ch in s.chars() {
            if ch.is_alphabetic() || ch == '\'' || ch == '-' {
                self.typed.push(ch);
            } else {
                self.commit_word();
            }
        }
        if self.typed.chars().count() > 32 {
            self.typed.clear();
        }
    }

    fn commit_word(&mut self) {
        let w = self.typed.trim().to_string();
        self.typed.clear();
        if w.chars().count() < 2 {
            return;
        }
        if self.words.iter().any(|x| x == &w) {
            return;
        }
        self.words.push(w);
        if self.words.len() > 200 {
            self.words.remove(0);
        }
    }

    #[cfg(test)]
    pub fn typed_is_empty(&self) -> bool {
        self.typed.is_empty()
    }

    /// Prefix completions from words seen in this session only. No model, no
    /// dictionary, no data leaving the machine.
    pub fn suggestions(&self) -> Vec<String> {
        let p = self.typed.as_str();
        if p.chars().count() < 2 {
            return Vec::new();
        }
        let mut out: Vec<String> = self
            .words
            .iter()
            .filter(|w| w.len() > p.len() && w.starts_with(p) && w != &p)
            .cloned()
            .collect();
        out.sort_by_key(|w| w.len());
        out.dedup();
        out.truncate(3);
        out
    }
}

/// Accent variants offered on long press for a base letter.
pub fn accent_variants(c: char) -> &'static [&'static str] {
    match c.to_ascii_lowercase() {
        'a' => &["\u{e1}", "\u{e0}", "\u{e4}", "\u{e2}", "\u{e3}", "\u{e5}"],
        'e' => &["\u{e9}", "\u{e8}", "\u{eb}", "\u{ea}"],
        'i' => &["\u{ed}", "\u{ec}", "\u{ef}", "\u{ee}"],
        'o' => &["\u{f3}", "\u{f2}", "\u{f6}", "\u{f4}", "\u{f5}"],
        'u' => &["\u{fa}", "\u{f9}", "\u{fc}", "\u{fb}"],
        'n' => &["\u{f1}"],
        'c' => &["\u{e7}"],
        's' => &["\u{df}"],
        _ => &[],
    }
}

#[derive(Clone, Copy)]
struct KeyCap {
    normal: &'static str,
    shifted: &'static str,
    vk: u16,
    width: f32,
}

/// Rows for the selected layout. German relabels the punctuation caps and
/// swaps y/z; the virtual-key codes are the same physical keys Windows uses
/// for a German layout, so the host keyboard layout must match.
fn rows_for(layout: OskLayout) -> [Vec<KeyCap>; 4] {
    let mut nums = ROW_NUMS.to_vec();
    let mut qwerty = ROW_QWERTY.to_vec();
    let mut home = ROW_HOME.to_vec();
    let mut bottom = ROW_BOTTOM.to_vec();
    if layout == OskLayout::De {
        // QWERTZ swaps the physical y and z keys; they sit on different rows,
        // so each cap keeps its position and changes character and VK.
        if let Some(k) = qwerty.iter_mut().find(|k| k.vk == 0x59) {
            k.normal = "z";
            k.shifted = "Z";
            k.vk = 0x5A;
        }
        if let Some(k) = bottom.iter_mut().find(|k| k.vk == 0x5A) {
            k.normal = "y";
            k.shifted = "Y";
            k.vk = 0x59;
        }
        relabel(&mut nums, 0xBD, "\u{df}", "?");
        relabel(&mut nums, 0xBB, "\u{b4}", "`");
        relabel(&mut home, 0xBA, "\u{f6}", "\u{d6}");
        relabel(&mut home, 0xDE, "\u{e4}", "\u{c4}");
        relabel(&mut home, 0xDB, "\u{fc}", "\u{dc}");
        relabel(&mut home, 0xDD, "+", "*");
        relabel(&mut home, 0xDC, "#", "'");
    }
    [nums, qwerty, home, bottom]
}

fn relabel(row: &mut [KeyCap], vk: u16, normal: &'static str, shifted: &'static str) {
    if let Some(k) = row.iter_mut().find(|k| k.vk == vk) {
        k.normal = normal;
        k.shifted = shifted;
    }
}

const ROW_NUMS: &[KeyCap] = &[
    KeyCap {
        normal: "`",
        shifted: "~",
        vk: 0xC0,
        width: 32.0,
    },
    KeyCap {
        normal: "1",
        shifted: "!",
        vk: 0x31,
        width: 32.0,
    },
    KeyCap {
        normal: "2",
        shifted: "@",
        vk: 0x32,
        width: 32.0,
    },
    KeyCap {
        normal: "3",
        shifted: "#",
        vk: 0x33,
        width: 32.0,
    },
    KeyCap {
        normal: "4",
        shifted: "$",
        vk: 0x34,
        width: 32.0,
    },
    KeyCap {
        normal: "5",
        shifted: "%",
        vk: 0x35,
        width: 32.0,
    },
    KeyCap {
        normal: "6",
        shifted: "^",
        vk: 0x36,
        width: 32.0,
    },
    KeyCap {
        normal: "7",
        shifted: "&",
        vk: 0x37,
        width: 32.0,
    },
    KeyCap {
        normal: "8",
        shifted: "*",
        vk: 0x38,
        width: 32.0,
    },
    KeyCap {
        normal: "9",
        shifted: "(",
        vk: 0x39,
        width: 32.0,
    },
    KeyCap {
        normal: "0",
        shifted: ")",
        vk: 0x30,
        width: 32.0,
    },
    KeyCap {
        normal: "-",
        shifted: "_",
        vk: 0xBD,
        width: 32.0,
    },
    KeyCap {
        normal: "=",
        shifted: "+",
        vk: 0xBB,
        width: 32.0,
    },
    KeyCap {
        normal: "Bksp",
        shifted: "Bksp",
        vk: VK_BACK,
        width: 56.0,
    },
];

const ROW_QWERTY: &[KeyCap] = &[
    KeyCap {
        normal: "q",
        shifted: "Q",
        vk: 0x51,
        width: 34.0,
    },
    KeyCap {
        normal: "w",
        shifted: "W",
        vk: 0x57,
        width: 34.0,
    },
    KeyCap {
        normal: "e",
        shifted: "E",
        vk: 0x45,
        width: 34.0,
    },
    KeyCap {
        normal: "r",
        shifted: "R",
        vk: 0x52,
        width: 34.0,
    },
    KeyCap {
        normal: "t",
        shifted: "T",
        vk: 0x54,
        width: 34.0,
    },
    KeyCap {
        normal: "y",
        shifted: "Y",
        vk: 0x59,
        width: 34.0,
    },
    KeyCap {
        normal: "u",
        shifted: "U",
        vk: 0x55,
        width: 34.0,
    },
    KeyCap {
        normal: "i",
        shifted: "I",
        vk: 0x49,
        width: 34.0,
    },
    KeyCap {
        normal: "o",
        shifted: "O",
        vk: 0x4F,
        width: 34.0,
    },
    KeyCap {
        normal: "p",
        shifted: "P",
        vk: 0x50,
        width: 34.0,
    },
    KeyCap {
        normal: "[",
        shifted: "{",
        vk: 0xDB,
        width: 32.0,
    },
    KeyCap {
        normal: "]",
        shifted: "}",
        vk: 0xDD,
        width: 32.0,
    },
    KeyCap {
        normal: "\\",
        shifted: "|",
        vk: 0xDC,
        width: 36.0,
    },
];

const ROW_HOME: &[KeyCap] = &[
    KeyCap {
        normal: "a",
        shifted: "A",
        vk: 0x41,
        width: 34.0,
    },
    KeyCap {
        normal: "s",
        shifted: "S",
        vk: 0x53,
        width: 34.0,
    },
    KeyCap {
        normal: "d",
        shifted: "D",
        vk: 0x44,
        width: 34.0,
    },
    KeyCap {
        normal: "f",
        shifted: "F",
        vk: 0x46,
        width: 34.0,
    },
    KeyCap {
        normal: "g",
        shifted: "G",
        vk: 0x47,
        width: 34.0,
    },
    KeyCap {
        normal: "h",
        shifted: "H",
        vk: 0x48,
        width: 34.0,
    },
    KeyCap {
        normal: "j",
        shifted: "J",
        vk: 0x4A,
        width: 34.0,
    },
    KeyCap {
        normal: "k",
        shifted: "K",
        vk: 0x4B,
        width: 34.0,
    },
    KeyCap {
        normal: "l",
        shifted: "L",
        vk: 0x4C,
        width: 34.0,
    },
    KeyCap {
        normal: ";",
        shifted: ":",
        vk: 0xBA,
        width: 32.0,
    },
    KeyCap {
        normal: "'",
        shifted: "\"",
        vk: 0xDE,
        width: 32.0,
    },
    KeyCap {
        normal: "Enter",
        shifted: "Enter",
        vk: VK_RETURN,
        width: 66.0,
    },
];

const ROW_BOTTOM: &[KeyCap] = &[
    KeyCap {
        normal: "z",
        shifted: "Z",
        vk: 0x5A,
        width: 34.0,
    },
    KeyCap {
        normal: "x",
        shifted: "X",
        vk: 0x58,
        width: 34.0,
    },
    KeyCap {
        normal: "c",
        shifted: "C",
        vk: 0x43,
        width: 34.0,
    },
    KeyCap {
        normal: "v",
        shifted: "V",
        vk: 0x56,
        width: 34.0,
    },
    KeyCap {
        normal: "b",
        shifted: "B",
        vk: 0x42,
        width: 34.0,
    },
    KeyCap {
        normal: "n",
        shifted: "N",
        vk: 0x4E,
        width: 34.0,
    },
    KeyCap {
        normal: "m",
        shifted: "M",
        vk: 0x4D,
        width: 34.0,
    },
    KeyCap {
        normal: ",",
        shifted: "<",
        vk: 0xBC,
        width: 32.0,
    },
    KeyCap {
        normal: ".",
        shifted: ">",
        vk: 0xBE,
        width: 32.0,
    },
    KeyCap {
        normal: "/",
        shifted: "?",
        vk: 0xBF,
        width: 32.0,
    },
];

impl OnScreenKeyboard {
    /// Emit `Key` events for `vk` wrapped with any latched sticky modifiers,
    /// then automatically unlatch the modifiers.
    pub fn press_key(&mut self, vk: u16) -> Vec<InputEvent> {
        if vk == VK_SPACE || vk == VK_RETURN {
            self.commit_word();
        }
        let mut mods = Vec::new();
        if self.ctrl {
            mods.push(VK_CONTROL);
        }
        if self.alt {
            mods.push(VK_MENU);
        }
        if self.win {
            mods.push(VK_LWIN);
        }
        if self.shift {
            mods.push(VK_SHIFT);
        }
        self.shift = false;
        self.ctrl = false;
        self.alt = false;
        self.win = false;
        Self::press_combo(&mods, vk)
    }

    /// Emit `KeyDown` for each modifier, `KeyDown`/`KeyUp` for `vk`, then
    /// `KeyUp` for each modifier in reverse order.
    pub fn press_combo(mods: &[u16], vk: u16) -> Vec<InputEvent> {
        let mut evs = Vec::with_capacity(mods.len() * 2 + 2);
        for &m in mods {
            evs.push(InputEvent::Key {
                code: u32::from(m),
                down: true,
            });
        }
        evs.push(InputEvent::Key {
            code: u32::from(vk),
            down: true,
        });
        evs.push(InputEvent::Key {
            code: u32::from(vk),
            down: false,
        });
        for &m in mods.iter().rev() {
            evs.push(InputEvent::Key {
                code: u32::from(m),
                down: false,
            });
        }
        evs
    }

    /// Render the touch-friendly On-Screen Keyboard dock and return any emitted
    /// `InputEvent`s.
    pub fn render(
        &mut self,
        ui: &mut egui::Ui,
        mode: PointerMode,
        loc: crate::i18n::Lang,
    ) -> Vec<InputEvent> {
        let mut out = Vec::new();
        let key_h = 28.0;

        egui::Frame::group(ui.style()).show(ui, |ui| {
            // Action / shortcut / tablet mouse bar.
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_sized([42.0, key_h], egui::Button::new("Esc"))
                    .clicked()
                {
                    out.extend(self.press_key(VK_ESCAPE));
                }
                if ui
                    .add_sized([42.0, key_h], egui::Button::new("Tab"))
                    .clicked()
                {
                    out.extend(self.press_key(VK_TAB));
                }
                if ui.selectable_label(self.show_fn, "Fn").clicked() {
                    self.show_fn = !self.show_fn;
                }
                ui.separator();
                for layout in OskLayout::ALL {
                    if ui
                        .selectable_label(self.layout == layout, layout.label())
                        .on_hover_text("Match the host's keyboard layout")
                        .clicked()
                    {
                        self.layout = layout;
                    }
                }
                ui.separator();
                if ui.small_button("Ctrl+C").clicked() {
                    out.extend(Self::press_combo(&[VK_CONTROL], 0x43));
                }
                if ui.small_button("Ctrl+V").clicked() {
                    out.extend(Self::press_combo(&[VK_CONTROL], 0x56));
                }
                if ui.small_button("Ctrl+Z").clicked() {
                    out.extend(Self::press_combo(&[VK_CONTROL], 0x5A));
                }
                if ui.small_button("Alt+Tab").clicked() {
                    out.extend(Self::press_combo(&[VK_MENU], VK_TAB));
                }
                if ui.small_button("Win+D").clicked() {
                    out.extend(Self::press_combo(&[VK_LWIN], 0x44));
                }
                ui.separator();
                for (lbl, vk) in [
                    ("Home", VK_HOME),
                    ("End", VK_END),
                    ("PgUp", VK_PRIOR),
                    ("PgDn", VK_NEXT),
                    ("Del", VK_DELETE),
                ] {
                    if ui.small_button(lbl).clicked() {
                        out.extend(self.press_key(vk));
                    }
                }
                if mode == PointerMode::Trackpad {
                    ui.separator();
                    if ui.small_button("L-Click").clicked() {
                        out.push(InputEvent::MouseClick { button: 0 });
                    }
                    if ui.small_button("R-Click").clicked() {
                        out.push(InputEvent::MouseClick { button: 1 });
                    }
                    if ui.small_button(tl!(loc, "Scr Up")).clicked() {
                        out.push(InputEvent::MouseScroll { dx: 0, dy: 120 });
                    }
                    if ui.small_button(tl!(loc, "Scr Dn")).clicked() {
                        out.push(InputEvent::MouseScroll { dx: 0, dy: -120 });
                    }
                }
            });

            if self.show_fn {
                ui.horizontal_wrapped(|ui| {
                    for i in 1u16..=12 {
                        let vk = 0x6F + i; // F1 = 0x70 .. F12 = 0x7B
                        if ui
                            .add_sized([36.0, key_h], egui::Button::new(format!("F{i}")))
                            .clicked()
                        {
                            out.extend(self.press_key(vk));
                        }
                    }
                });
            }

            // Number + QWERTY + Home rows for the selected layout.
            let rows = rows_for(self.layout);
            let mut accent_pick: Option<char> = None;
            for row in rows.iter().take(3) {
                ui.horizontal(|ui| {
                    for k in row {
                        let lbl = if self.shift { k.shifted } else { k.normal };
                        let resp = ui.add_sized([k.width, key_h], egui::Button::new(lbl));
                        if resp.clicked() {
                            if self.suppress_click {
                                self.suppress_click = false;
                            } else {
                                out.extend(self.press_key(k.vk));
                                self.note_char(if self.shift { k.shifted } else { k.normal });
                            }
                        }
                        // Long press on a letter offers accents once.
                        if resp.is_pointer_button_down_on() {
                            let started = *self.press_at.get_or_insert_with(Instant::now);
                            if !self.suppress_click
                                && started.elapsed() >= LONG_PRESS_DURATION
                                && self.accent.is_none()
                            {
                                let base = k.normal.chars().next().unwrap_or('a');
                                if !accent_variants(base).is_empty() {
                                    if let Some(pos) = resp.interact_pointer_pos() {
                                        self.accent = Some((base, pos));
                                        self.suppress_click = true;
                                    }
                                }
                            }
                        }
                    }
                });
            }
            if !ui.input(|i| i.pointer.any_down()) {
                self.press_at = None;
            }
            if let Some((base, pos)) = self.accent {
                egui::Area::new(egui::Id::new("osk_accents"))
                    .fixed_pos(pos)
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for v in accent_variants(base) {
                                    if ui.button(*v).clicked() {
                                        accent_pick = Some(v.chars().next().unwrap_or(base));
                                    }
                                }
                                if ui.small_button("x").clicked() {
                                    accent_pick = None;
                                    self.accent = None;
                                }
                            });
                        });
                    });
            }
            if let Some(ch) = accent_pick {
                let mut s = String::new();
                s.push(ch);
                out.push(InputEvent::Text(s.clone()));
                self.note_char(&s);
                self.accent = None;
                self.suppress_click = false;
            }

            // Session-local prefix completion: words you already typed here.
            let prefix = self.typed.clone();
            let sugg = self.suggestions();
            if !sugg.is_empty() {
                ui.horizontal(|ui| {
                    ui.small("predict:");
                    for s in sugg {
                        if ui.small_button(&s).clicked() {
                            if let Some(suffix) = s.strip_prefix(&prefix) {
                                out.push(InputEvent::Text(suffix.to_string()));
                                self.note_char(suffix);
                                self.commit_word();
                            }
                        }
                    }
                });
            }

            // Bottom letter row + Shift + Up arrow.
            ui.horizontal(|ui| {
                let shift_btn = egui::Button::new("Shift").selected(self.shift);
                if ui.add_sized([54.0, key_h], shift_btn).clicked() {
                    self.shift = !self.shift;
                }
                for k in &rows[3] {
                    let lbl = if self.shift { k.shifted } else { k.normal };
                    if ui
                        .add_sized([k.width, key_h], egui::Button::new(lbl))
                        .clicked()
                    {
                        out.extend(self.press_key(k.vk));
                    }
                }
                if ui
                    .add_sized([34.0, key_h], egui::Button::new("^"))
                    .clicked()
                {
                    out.extend(self.press_key(VK_UP));
                }
            });

            // Modifiers + Spacebar + Left/Down/Right arrows.
            ui.horizontal(|ui| {
                let ctrl_btn = egui::Button::new("Ctrl").selected(self.ctrl);
                if ui.add_sized([48.0, key_h], ctrl_btn).clicked() {
                    self.ctrl = !self.ctrl;
                }
                let win_btn = egui::Button::new("Win").selected(self.win);
                if ui.add_sized([44.0, key_h], win_btn).clicked() {
                    self.win = !self.win;
                }
                let alt_btn = egui::Button::new("Alt").selected(self.alt);
                if ui.add_sized([44.0, key_h], alt_btn).clicked() {
                    self.alt = !self.alt;
                }
                if ui
                    .add_sized([180.0, key_h], egui::Button::new("Space"))
                    .clicked()
                {
                    out.extend(self.press_key(VK_SPACE));
                }
                if ui
                    .add_sized([34.0, key_h], egui::Button::new("<"))
                    .clicked()
                {
                    out.extend(self.press_key(VK_LEFT));
                }
                if ui
                    .add_sized([34.0, key_h], egui::Button::new("v"))
                    .clicked()
                {
                    out.extend(self.press_key(VK_DOWN));
                }
                if ui
                    .add_sized([34.0, key_h], egui::Button::new(">"))
                    .clicked()
                {
                    out.extend(self.press_key(VK_RIGHT));
                }
            });
        });

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de_layout_swaps_y_and_z_and_relabels_umlauts() {
        let us = rows_for(OskLayout::Us);
        let de = rows_for(OskLayout::De);
        // The cap printed "y" on a US board sits where German boards print z.
        let us_y_idx = us[1].iter().position(|k| k.normal == "y").unwrap_or(9);
        assert_eq!(us[1][us_y_idx].vk, 0x59);
        assert_eq!(de[1][us_y_idx].normal, "z");
        assert_eq!(de[1][us_y_idx].vk, 0x5A);
        // And the bottom-row z becomes y.
        let de_z = de[3].iter().find(|k| k.normal == "y").map(|k| k.vk);
        assert_eq!(de_z, Some(0x59));
        let o = de[2].iter().find(|k| k.vk == 0xBA).map(|k| k.normal);
        assert_eq!(o, Some("\u{f6}"));
    }

    #[test]
    fn predictive_uses_only_session_words() {
        let mut osk = OnScreenKeyboard::default();
        for ch in ["r", "e", "m", "o", "t", "e"] {
            osk.note_char(ch);
        }
        osk.commit_word();
        for ch in ["r", "e", "m", "o"] {
            osk.note_char(ch);
        }
        let s = osk.suggestions();
        assert_eq!(s, vec!["remote".to_string()]);
        assert!(osk.suggestions().len() <= 3);
        // Punctuation and space commit the word.
        osk.note_char(" ");
        assert!(osk.suggestions().is_empty() || osk.typed_is_empty());
    }

    #[test]
    fn accents_exist_for_vowels_only() {
        assert!(!accent_variants('a').is_empty());
        assert!(accent_variants('x').is_empty());
        assert_eq!(accent_variants('s'), &["\u{df}"]);
    }

    #[test]
    fn sticky_modifiers_wrap_and_auto_release() {
        let mut osk = OnScreenKeyboard {
            ctrl: true,
            shift: true,
            ..Default::default()
        };
        let evs = osk.press_key(0x43); // 'C'
        assert!(!osk.ctrl && !osk.shift);
        assert_eq!(evs.len(), 6);
        assert!(matches!(
            evs[0],
            InputEvent::Key {
                code: 0x11,
                down: true
            }
        ));
        assert!(matches!(
            evs[1],
            InputEvent::Key {
                code: 0x10,
                down: true
            }
        ));
        assert!(matches!(
            evs[2],
            InputEvent::Key {
                code: 0x43,
                down: true
            }
        ));
        assert!(matches!(
            evs[3],
            InputEvent::Key {
                code: 0x43,
                down: false
            }
        ));
        assert!(matches!(
            evs[4],
            InputEvent::Key {
                code: 0x10,
                down: false
            }
        ));
        assert!(matches!(
            evs[5],
            InputEvent::Key {
                code: 0x11,
                down: false
            }
        ));
    }

    #[test]
    fn trackpad_relative_delta_clamps_to_remote_bounds() {
        let mut ps = PointerState::default();
        let ev1 = ps.apply_trackpad_delta(10_000.0, -10_000.0, (1920, 1080));
        assert!(matches!(ev1, InputEvent::MouseMove { x: 1919, y: 0 }));
        let ev2 = ps.apply_trackpad_delta(-10_000.0, 10_000.0, (1920, 1080));
        assert!(matches!(ev2, InputEvent::MouseMove { x: 0, y: 1079 }));
    }

    #[test]
    fn touch_release_classifies_tap_hold_and_swipe() {
        let p0 = egui::pos2(100.0, 100.0);
        let p_near = egui::pos2(103.0, 102.0);
        let p_far = egui::pos2(100.0, 160.0);

        let tap = PointerState::classify_touch_release(
            p0,
            p_near,
            (500, 500),
            (505, 503),
            Duration::from_millis(80),
            false,
        );
        assert!(matches!(tap, Some(InputEvent::TouchTap { x: 505, y: 503 })));

        let hold = PointerState::classify_touch_release(
            p0,
            p_near,
            (500, 500),
            (505, 503),
            Duration::from_millis(600),
            false,
        );
        assert!(matches!(
            hold,
            Some(InputEvent::TouchHold { x: 500, y: 500 })
        ));

        let swipe = PointerState::classify_touch_release(
            p0,
            p_far,
            (500, 500),
            (500, 620),
            Duration::from_millis(120),
            false,
        );
        assert!(matches!(
            swipe,
            Some(InputEvent::TouchSwipe {
                x0: 500,
                y0: 500,
                x1: 500,
                y1: 620
            })
        ));

        // If long-press already fired while held, release emits nothing.
        assert!(PointerState::classify_touch_release(
            p0,
            p_near,
            (500, 500),
            (500, 500),
            Duration::from_millis(700),
            true,
        )
        .is_none());
    }
}
