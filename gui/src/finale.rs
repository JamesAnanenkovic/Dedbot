//! Checkmate cinematic, played when DEDBOT checkmates the human in Story mode.
//!
//! Timeline (seconds from the mating move):
//! - `0.0..=1.2`  DEDBOT appears and a sword fades in beside him.
//! - `1.2..=3.0`  DEDBOT advances to the right, onto the king's x coordinate.
//! - `3.0..=3.4`  The whole screen floods white.
//! - `3.4..=4.4`  On white: black silhouettes of DEDBOT (sword raised over the
//!   king) and the human king.
//! - `4.4..=5.0`  The sword is thrown straight up and plunges straight down
//!   (pure Y-axis motion) onto the king's crown.
//! - `5.0..=6.6`  Strike holds, cracks spider over the king, white fades out.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::art;
use crate::character::{paint_hanging_arm, paint_torso, Figure, Pose};

pub const WHITE_AT: f32 = 3.0;
pub const THROW_AT: f32 = 4.4;
pub const STRIKE_AT: f32 = 5.0;
pub const END_AT: f32 = 6.6;

const ROBE_LIGHT: Color32 = Color32::from_rgb(70, 74, 86);
const SILHOUETTE: Color32 = Color32::from_rgb(10, 10, 12);
const BLADE: Color32 = Color32::from_rgb(196, 204, 214);
const BLADE_DARK: Color32 = Color32::from_rgb(120, 130, 144);
const GUARD: Color32 = Color32::from_rgb(150, 150, 156);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinalePhase {
    /// DEDBOT gets his sword.
    Prepare,
    /// DEDBOT moves right, over the king's x.
    Advance,
    /// Screen floods white.
    WhiteOut,
    /// White world: silhouettes, sword raised.
    Hold,
    /// Sword flies up, then plunges down the Y axis.
    Throw,
    /// Sword in the crown; white fades away.
    Strike,
}

pub fn phase_at(elapsed: f32) -> Option<FinalePhase> {
    if elapsed < 0.0 || elapsed >= END_AT {
        return None;
    }
    Some(if elapsed < 1.2 {
        FinalePhase::Prepare
    } else if elapsed < WHITE_AT {
        FinalePhase::Advance
    } else if elapsed < 3.4 {
        FinalePhase::WhiteOut
    } else if elapsed < THROW_AT {
        FinalePhase::Hold
    } else if elapsed < STRIKE_AT {
        FinalePhase::Throw
    } else {
        FinalePhase::Strike
    })
}

/// Y of the thrown sword's tip during the plunge. Pure Y-axis motion: the x
/// never changes, the blade rises briefly to `peak_y`, then accelerates
/// downward into `strike_y` (the king's crown).
pub fn thrown_tip_y(elapsed: f32, hand_y: f32, peak_y: f32, strike_y: f32) -> f32 {
    if elapsed < THROW_AT {
        return hand_y;
    }
    if elapsed < THROW_AT + 0.22 {
        let t = (elapsed - THROW_AT) / 0.22;
        return hand_y + (peak_y - hand_y) * ease_out(t);
    }
    let t = ((elapsed - THROW_AT - 0.22) / (STRIKE_AT - THROW_AT - 0.22)).clamp(0.0, 1.0);
    peak_y + (strike_y - peak_y) * t * t
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
    }
}

#[derive(Clone, Copy, Default)]
pub struct Finale {
    started_at: Option<f32>,
}

impl Finale {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn start(&mut self, now: f32) {
        self.started_at = Some(now);
    }

    pub fn clear(&mut self) {
        self.started_at = None;
    }

    pub fn is_active(&self) -> bool {
        self.started_at.is_some()
    }

    #[allow(dead_code)]
    pub fn phase(&self, now: f32) -> Option<FinalePhase> {
        let started = self.started_at?;
        phase_at(now - started)
    }

    /// Draws over the whole screen. Returns false once the cinematic is over
    /// (caller should clear it).
    pub fn draw(&self, painter: &Painter, screen: Rect, now: f32) -> bool {
        let Some(started) = self.started_at else {
            return false;
        };
        let elapsed = now - started;
        if elapsed < 0.0 {
            return true;
        }
        let Some(phase) = phase_at(elapsed) else {
            return false;
        };

        let width = screen.width();
        let height = screen.height();
        let base_y = screen.top() + height * 0.80;
        // White-phase layout: DEDBOT stands left, the king to his right, and
        // DEDBOT's raised hand (hence the sword's x) is over the king.
        let king_x = screen.left() + width * 0.72;
        let king_h = height * 0.30;
        let dedbot_h = height * 0.52;
        let white_dedbot_x = screen.left() + width * 0.52;
        let dark_dedbot_h = height * 0.42;

        // --- dark phase: DEDBOT gets the sword and advances right ---
        let dark_t = (elapsed / WHITE_AT).clamp(0.0, 1.0);
        let dark_x = screen.left() + width * (0.26 + 0.42 * ease_in_out(dark_t));
        let dark_base = screen.top() + height * 0.88;
        let glint = ease_out(((elapsed - 0.35) / 0.7).clamp(0.0, 1.0));

        if elapsed < WHITE_AT {
            let dim = (elapsed / 0.5).clamp(0.0, 1.0);
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha((dim * 215.0) as u8));
            let hand = Pos2::new(
                dark_x + dark_dedbot_h * 0.34,
                dark_base - dark_dedbot_h * 0.58,
            );
            draw_dedbot(
                painter,
                Pos2::new(dark_x, dark_base),
                dark_dedbot_h,
                false,
                hand,
                1.0,
            );
            if glint > 0.0 {
                // Sword point-down in his hand while he advances.
                draw_sword(painter, hand, dark_dedbot_h * 0.55, true, glint, false);
            }
        }

        // --- white flood ---
        let white_alpha = if elapsed < WHITE_AT {
            0.0
        } else if elapsed < 3.4 {
            ((elapsed - WHITE_AT) / 0.4).clamp(0.0, 1.0)
        } else if elapsed < 5.9 {
            1.0
        } else {
            1.0 - ((elapsed - 5.9) / 0.7).clamp(0.0, 1.0)
        };
        if white_alpha > 0.0 {
            painter.rect_filled(
                screen,
                0.0,
                Color32::from_white_alpha((white_alpha * 255.0) as u8),
            );
        }

        // --- white world: silhouettes only ---
        if elapsed >= WHITE_AT && white_alpha > 0.0 {
            let shake = if phase == FinalePhase::Strike {
                let decay = (1.0 - ((elapsed - STRIKE_AT) / 0.5).clamp(0.0, 1.0)).max(0.0);
                (elapsed * 55.0).sin() * height * 0.006 * decay
            } else {
                0.0
            };
            // DEDBOT's hand hovers exactly over the king's crown: same x.
            let hand = Pos2::new(king_x, base_y - dedbot_h * 0.92 + shake);
            draw_dedbot(
                painter,
                Pos2::new(white_dedbot_x + shake, base_y),
                dedbot_h,
                true,
                hand,
                white_alpha,
            );
            draw_king(
                painter,
                Pos2::new(king_x + shake, base_y),
                king_h,
                white_alpha,
                phase == FinalePhase::Strike,
                elapsed,
            );

            let blade_len = dedbot_h * 0.62;
            let crown_y = base_y - king_h * 0.86;
            match phase {
                FinalePhase::Throw => {
                    let tip_y = thrown_tip_y(elapsed, hand.y, crown_y - king_h * 0.85, crown_y);
                    // Blade points down along the king's x (pure Y motion).
                    draw_sword(
                        painter,
                        Pos2::new(king_x, tip_y),
                        blade_len,
                        true,
                        1.0,
                        true,
                    );
                }
                FinalePhase::Strike => {
                    // Blade buried in the crown, hilt up.
                    draw_sword(
                        painter,
                        Pos2::new(king_x, crown_y),
                        blade_len,
                        true,
                        1.0,
                        true,
                    );
                }
                _ => {
                    // Raised in DEDBOT's hand over the king, blade up.
                    draw_sword(painter, hand, blade_len, false, 1.0, true);
                }
            }
        }

        true
    }
}

fn faded(color: Color32, alpha: f32) -> Color32 {
    color.gamma_multiply(alpha.clamp(0.0, 1.0))
}

fn draw_sword(painter: &Painter, tip: Pos2, length: f32, point_down: bool, alpha: f32, silhouette: bool) {
    let dir = if point_down { 1.0 } else { -1.0 };
    let blade_col = if silhouette { SILHOUETTE } else { BLADE };
    let dark = if silhouette { SILHOUETTE } else { BLADE_DARK };
    let guard = if silhouette { SILHOUETTE } else { GUARD };
    let base = Pos2::new(tip.x, tip.y - dir * length);
    let w = length * 0.07;
    let blade = vec![
        tip,
        Pos2::new(tip.x - w, tip.y - dir * length * 0.22),
        Pos2::new(tip.x - w*0.7, base.y),
        Pos2::new(tip.x + w*0.7, base.y),
        Pos2::new(tip.x + w, tip.y - dir * length * 0.22),
    ];
    painter.add(Shape::convex_polygon(blade, faded(blade_col, alpha), Stroke::new(1.0, faded(dark, alpha))));
    painter.line_segment([tip, Pos2::new(tip.x, base.y)], Stroke::new(1.0, faded(dark, alpha*0.6)));
    let g = Rect::from_center_size(Pos2::new(base.x, base.y), Vec2::new(length*0.28, length*0.05));
    painter.rect_filled(g, 1.0, faded(guard, alpha));
    let hilt_end = Pos2::new(base.x, base.y - dir * length*0.18);
    painter.line_segment([base, hilt_end], Stroke::new(length*0.05, faded(guard, alpha)));
    painter.circle_filled(hilt_end, length*0.035, faded(guard, alpha));
}

/// Death at full height with his arm stretched to `hand`, which holds the
/// sword. `ground` is the centre of his feet.
fn draw_dedbot(painter: &Painter, ground: Pos2, height: f32, silhouette: bool, hand: Pos2, alpha: f32) {
    let mut layer = painter.clone();
    layer.multiply_opacity(alpha.clamp(0.0, 1.0));
    let figure = Figure {
        neck: ground - Vec2::new(0.0, height * 0.70),
        unit: height * 0.30,
        half_shoulders: height * 0.17,
        hem: ground.y,
    };
    let pose = Pose { eyes: 1.0, brow: 0.6, ..Pose::default() };
    if !silhouette {
        // A cold light so the black robe reads against the dark.
        art::glow(&layer, ground - Vec2::new(0.0, height * 0.5), Vec2::new(height * 0.5, height * 0.7), ROBE_LIGHT);
    }
    paint_torso(&layer, figure, &pose);
    let left = figure.shoulder(&pose, false);
    paint_hanging_arm(&layer, figure.unit, left, ground - Vec2::new(height * 0.24, height * 0.34), 0.1, false, height * 0.09);
    paint_hanging_arm(&layer, figure.unit, figure.shoulder(&pose, true), hand, 1.0, true, height * 0.09);
}

fn draw_king(painter: &Painter, ground: Pos2, height: f32, alpha: f32, cracked: bool, elapsed: f32) {
    let h = height;
    let p = |x: f32, y: f32| Pos2::new(ground.x + x * h, ground.y - y * h);
    let poly = |points: &[(f32, f32)]| {
        let pts: Vec<Pos2> = points.iter().map(|&(x, y)| p(x, y)).collect();
        painter.add(Shape::convex_polygon(pts, faded(SILHOUETTE, alpha), Stroke::NONE));
    };
    poly(&[(-0.28,0.0),(0.28,0.0),(0.20,0.18),(-0.20,0.18)]);
    poly(&[(-0.20,0.18),(0.20,0.18),(0.14,0.55),(-0.14,0.55)]);
    poly(&[(-0.18,0.55),(0.18,0.55),(0.10,0.72),(-0.10,0.72)]);
    poly(&[(-0.12,0.72),(0.12,0.72),(0.16,0.86),(0.08,0.80),(0.0,0.92),(-0.08,0.80),(-0.16,0.86)]);
    painter.line_segment([p(0.0,0.92), p(0.0,1.02)], Stroke::new(h*0.03, faded(SILHOUETTE, alpha)));
    painter.line_segment([p(-0.05,0.98), p(0.05,0.98)], Stroke::new(h*0.03, faded(SILHOUETTE, alpha)));
    if cracked {
        let crown = p(0.0, 0.78);
        for i in 0..7 {
            let angle = (i as f32) * 0.9 + 0.4;
            let reach = h * (0.10 + 0.035 * ((i * 37 % 5) as f32));
            let mid = crown + Vec2::new(angle.sin() * reach * 0.5, (0.25 + 0.1 * i as f32) * reach);
            let end = crown + Vec2::new(angle.sin() * reach, (0.1 + 0.16 * i as f32) * reach - reach * 0.3);
            painter.add(Shape::line(vec![crown, mid, end], Stroke::new(h * 0.012, Color32::from_white_alpha(220))));
        }
        let _ = elapsed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_follow_the_timeline() {
        assert_eq!(phase_at(0.0), Some(FinalePhase::Prepare));
        assert_eq!(phase_at(2.9), Some(FinalePhase::Advance));
        assert_eq!(phase_at(3.0), Some(FinalePhase::WhiteOut));
        assert_eq!(phase_at(4.0), Some(FinalePhase::Hold));
        assert_eq!(phase_at(4.6), Some(FinalePhase::Throw));
        assert_eq!(phase_at(5.5), Some(FinalePhase::Strike));
        assert_eq!(phase_at(END_AT), None);
        assert_eq!(phase_at(-1.0), None);
    }
}
