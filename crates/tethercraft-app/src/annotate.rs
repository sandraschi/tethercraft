//! Session whiteboard and laser-pointer annotation overlay.
//!
//! Designed for safe view-only family tech support: lets a helper circle a
//! button or point with a fading laser ring directly over the remote screen
//! without taking over mouse or keyboard control.

use std::time::{Duration, Instant};

use eframe::egui;

/// Active annotation tool in the Session toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnnotateMode {
    #[default]
    Off,
    Laser,
    Pen,
}

impl AnnotateMode {
    pub const ALL: [AnnotateMode; 3] = [AnnotateMode::Off, AnnotateMode::Laser, AnnotateMode::Pen];

    pub fn label(self) -> &'static str {
        match self {
            AnnotateMode::Off => "Off",
            AnnotateMode::Laser => "Laser",
            AnnotateMode::Pen => "Pen",
        }
    }
}

/// One freehand whiteboard stroke in normalized canvas coordinates `(0..=1, 0..=1)`.
#[derive(Debug, Clone)]
pub struct Stroke {
    pub color: egui::Color32,
    pub points: Vec<(f32, f32)>,
}

/// One fading laser-pointer trail point in normalized canvas coordinates.
#[derive(Debug, Clone)]
pub struct LaserDot {
    pub pos: (f32, f32),
    pub at: Instant,
}

/// Lifetime of laser-pointer trail dots before fading out completely.
const LASER_TTL: Duration = Duration::from_millis(1800);

/// Per-session annotation overlay state.
#[derive(Debug)]
pub struct AnnotateState {
    pub mode: AnnotateMode,
    pub color: egui::Color32,
    pub strokes: Vec<Stroke>,
    pub laser: Vec<LaserDot>,
    drawing: bool,
}

impl Default for AnnotateState {
    fn default() -> Self {
        Self {
            mode: AnnotateMode::Off,
            color: egui::Color32::from_rgb(255, 64, 64),
            strokes: Vec::new(),
            laser: Vec::new(),
            drawing: false,
        }
    }
}

impl AnnotateState {
    pub fn is_active(&self) -> bool {
        self.mode != AnnotateMode::Off
    }

    pub fn clear(&mut self) {
        self.strokes.clear();
        self.laser.clear();
        self.drawing = false;
    }

    /// Prune expired laser trail points. Returns `true` if any live laser dots remain.
    pub fn prune_laser(&mut self, now: Instant) -> bool {
        self.laser
            .retain(|d| now.saturating_duration_since(d.at) < LASER_TTL);
        !self.laser.is_empty()
    }

    /// Capture pointer drags over the remote video `rect` when Laser or Pen is active.
    pub fn poll_canvas(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        if self.mode == AnnotateMode::Off || rect.width() <= 0.0 || rect.height() <= 0.0 {
            self.drawing = false;
            return;
        }
        let now = Instant::now();
        self.prune_laser(now);

        let (down, pos) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));
        if down {
            if let Some(p) = pos {
                if rect.contains(p) {
                    let nx = ((p.x - rect.min.x) / rect.width()).clamp(0.0, 1.0);
                    let ny = ((p.y - rect.min.y) / rect.height()).clamp(0.0, 1.0);
                    match self.mode {
                        AnnotateMode::Laser => {
                            self.laser.push(LaserDot {
                                pos: (nx, ny),
                                at: now,
                            });
                            if self.laser.len() > 256 {
                                self.laser.remove(0);
                            }
                        }
                        AnnotateMode::Pen => {
                            if !self.drawing {
                                self.strokes.push(Stroke {
                                    color: self.color,
                                    points: vec![(nx, ny)],
                                });
                                self.drawing = true;
                            } else if let Some(last) = self.strokes.last_mut() {
                                if last
                                    .points
                                    .last()
                                    .map(|(lx, ly)| (lx - nx).hypot(ly - ny) > 0.002)
                                    .unwrap_or(true)
                                {
                                    last.points.push((nx, ny));
                                }
                            }
                        }
                        AnnotateMode::Off => {}
                    }
                }
            }
        } else {
            self.drawing = false;
        }
    }

    /// Paint persistent whiteboard strokes and fading laser rings over `rect`.
    pub fn paint(&mut self, painter: &egui::Painter, rect: egui::Rect) {
        let now = Instant::now();
        self.prune_laser(now);
        let to_screen = |nx: f32, ny: f32| {
            egui::pos2(
                rect.min.x + nx * rect.width(),
                rect.min.y + ny * rect.height(),
            )
        };

        for s in &self.strokes {
            if s.points.len() == 1 {
                let p = to_screen(s.points[0].0, s.points[0].1);
                painter.circle_filled(p, 3.0, s.color);
            } else if s.points.len() >= 2 {
                let pts: Vec<egui::Pos2> =
                    s.points.iter().map(|(x, y)| to_screen(*x, *y)).collect();
                painter.add(egui::Shape::line(pts, egui::Stroke::new(3.0_f32, s.color)));
            }
        }

        for (i, d) in self.laser.iter().enumerate() {
            let age = now.saturating_duration_since(d.at).as_secs_f32() / LASER_TTL.as_secs_f32();
            let alpha = ((1.0 - age).clamp(0.0, 1.0) * 220.0) as u8;
            let p = to_screen(d.pos.0, d.pos.1);
            let col = egui::Color32::from_rgba_unmultiplied(255, 50, 50, alpha);
            painter.circle_filled(p, 4.0, col);
            if i + 1 == self.laser.len() {
                // Bright pulsing outer ring on the leading laser tip.
                painter.circle_stroke(
                    p,
                    11.0,
                    egui::Stroke::new(
                        2.0_f32,
                        egui::Color32::from_rgba_unmultiplied(255, 90, 90, alpha),
                    ),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laser_dots_expire_after_ttl() {
        let mut st = AnnotateState {
            mode: AnnotateMode::Laser,
            ..AnnotateState::default()
        };
        let now = Instant::now();
        st.laser.push(LaserDot {
            pos: (0.5, 0.5),
            at: now - Duration::from_secs(3),
        });
        st.laser.push(LaserDot {
            pos: (0.6, 0.6),
            at: now,
        });
        assert!(st.prune_laser(now));
        assert_eq!(st.laser.len(), 1);
        st.clear();
        assert!(st.laser.is_empty());
        assert!(st.strokes.is_empty());
    }
}
