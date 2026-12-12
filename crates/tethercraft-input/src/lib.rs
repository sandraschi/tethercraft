//! Input events. Validation only; the host enforces permission per message.

use serde::{Deserialize, Serialize};
use tethercraft_core::TetherError;

/// Standard XInput-compatible gamepad snapshot (16-bit button bitmask + 2 triggers + 4 stick axes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GamepadState {
    /// Controller slot index (`0..=3`).
    pub index: u8,
    /// XInput `wButtons` bitmask (DPAD, Start/Back, L/R thumb, L/R shoulder, A/B/X/Y).
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InputEvent {
    MouseMove {
        x: i32,
        y: i32,
    },
    MouseDelta {
        dx: i32,
        dy: i32,
    },
    MouseClick {
        button: u8,
    },
    MouseScroll {
        dx: i32,
        dy: i32,
    },
    Key {
        code: u32,
        down: bool,
    },
    /// Literal text for characters a VK cannot express (accents, IME-free
    /// unicode). Host injects it as text, not as a key chord.
    Text(String),
    TouchTap {
        x: i32,
        y: i32,
    },
    TouchHold {
        x: i32,
        y: i32,
    },
    TouchSwipe {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
    },
    Gamepad(GamepadState),
}

pub fn validate(ev: &InputEvent) -> Result<(), TetherError> {
    match ev {
        InputEvent::MouseMove { x, y } => {
            if *x < -100_000 || *x > 100_000 || *y < -100_000 || *y > 100_000 {
                return Err(TetherError::Invalid("cursor out of range".to_string()));
            }
            Ok(())
        }
        InputEvent::MouseDelta { dx, dy } => {
            if dx.abs() > 10_000 || dy.abs() > 10_000 {
                return Err(TetherError::Invalid("mouse delta out of range".to_string()));
            }
            Ok(())
        }
        InputEvent::MouseClick { button } => {
            if *button > 5 {
                return Err(TetherError::Invalid("bad mouse button".to_string()));
            }
            Ok(())
        }
        InputEvent::MouseScroll { dx, dy } => {
            if dx.abs() > 10_000 || dy.abs() > 10_000 {
                return Err(TetherError::Invalid("scroll out of range".to_string()));
            }
            Ok(())
        }
        InputEvent::Key { code, .. } => {
            if *code > 0x2FF {
                return Err(TetherError::Invalid("bad key code".to_string()));
            }
            Ok(())
        }
        InputEvent::Text(s) => {
            if s.is_empty() || s.len() > 256 {
                return Err(TetherError::Invalid(
                    "text must be 1..=256 bytes".to_string(),
                ));
            }
            if s.chars().any(|c| c.is_control()) {
                return Err(TetherError::Invalid(
                    "text must not contain control characters".to_string(),
                ));
            }
            Ok(())
        }
        InputEvent::TouchTap { x, y } | InputEvent::TouchHold { x, y } => {
            if *x < -100_000 || *x > 100_000 || *y < -100_000 || *y > 100_000 {
                return Err(TetherError::Invalid("touch out of range".to_string()));
            }
            Ok(())
        }
        InputEvent::TouchSwipe { x0, y0, x1, y1 } => {
            for v in [x0, y0, x1, y1] {
                if *v < -100_000 || *v > 100_000 {
                    return Err(TetherError::Invalid("swipe out of range".to_string()));
                }
            }
            Ok(())
        }
        InputEvent::Gamepad(g) => {
            if g.index > 3 {
                return Err(TetherError::Invalid(
                    "gamepad index out of range (0..=3)".to_string(),
                ));
            }
            Ok(())
        }
    }
}

/// Injection is OS work; Tier 1 models the gate, real injection is verified live.
pub fn inject(_ev: &InputEvent) -> Result<(), TetherError> {
    Err(TetherError::NotImplemented(
        "input injection needs live host run".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_ranges() {
        assert!(validate(&InputEvent::MouseMove { x: 10, y: 20 }).is_ok());
        assert!(validate(&InputEvent::MouseMove { x: 999_999, y: 0 }).is_err());
        assert!(validate(&InputEvent::MouseClick { button: 6 }).is_err());
        assert!(validate(&InputEvent::Key {
            code: 30,
            down: true
        })
        .is_ok());
        assert!(validate(&InputEvent::TouchTap { x: 100, y: 200 }).is_ok());
        assert!(validate(&InputEvent::TouchHold { x: 999_999, y: 0 }).is_err());
        assert!(validate(&InputEvent::TouchSwipe {
            x0: 0,
            y0: 0,
            x1: 50,
            y1: 500
        })
        .is_ok());
        assert!(validate(&InputEvent::TouchSwipe {
            x0: 0,
            y0: 0,
            x1: 999_999,
            y1: 0
        })
        .is_err());
        assert!(validate(&InputEvent::Gamepad(GamepadState {
            index: 0,
            buttons: 0x1000,
            left_trigger: 128,
            right_trigger: 255,
            thumb_lx: -12000,
            thumb_ly: 12000,
            thumb_rx: 0,
            thumb_ry: 0,
        }))
        .is_ok());
        assert!(validate(&InputEvent::Gamepad(GamepadState {
            index: 4,
            ..GamepadState::default()
        }))
        .is_err());
        assert!(inject(&InputEvent::Key {
            code: 30,
            down: true
        })
        .is_err());
    }
}
