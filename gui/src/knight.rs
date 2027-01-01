//! The knight: long face, pale shoulder-length hair, mail and a white surcoat.

use eframe::egui::{Color32, Painter, Pos2, Shape, Stroke, Vec2};

use crate::art::{self, limb, polygon};

const HAIR: Color32 = Color32::from_rgb(222, 205, 160);
const HAIR_SHADE: Color32 = Color32::from_rgb(168, 148, 108);
const SKIN: Color32 = Color32::from_rgb(208, 180, 156);
const SKIN_SHADE: Color32 = Color32::from_rgb(150, 120, 102);
const COAT: Color32 = Color32::from_rgb(220, 216, 204);
const COAT_SHADE: Color32 = Color32::from_rgb(160, 156, 146);
const MAIL: Color32 = Color32::from_rgb(112, 118, 126);
const MAIL_DARK: Color32 = Color32::from_rgb(62, 66, 74);
const LEATHER: Color32 = Color32::from_rgb(66, 52, 42);
const INK: Color32 = Color32::from_rgb(34, 26, 24);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stance {
    Kneeling,
    /// Walking; the value is the stride phase.
    Walking(f32),
    Seated,
}

#[derive(Clone, Copy, Debug)]
pub struct Knight {
    /// Where he touches the ground (kneeling, walking) or the seat.
    pub base: Pos2,
    /// Standing height.
    pub height: f32,
    pub stance: Stance,
    /// Head turn: -1 left profile, 0 facing us, 1 right profile.
    pub turn: f32,
    /// 0 raised head, 1 bowed.
    pub bow: f32,
    pub speaking: bool,
    pub resolve: f32,
    pub wind: f32,
    /// Where the right hand reaches, overriding the stance.
    pub reach: Option<Pos2>,
    /// Draw the right arm (set false to paint it later, over a table).
    pub right_arm: bool,
}

impl Knight {
    pub fn new(base: Pos2, height: f32, stance: Stance) -> Self {
        Self {
            base,
            height,
            stance,
            turn: 0.0,
            bow: 0.0,
            speaking: false,
            resolve: 0.0,
            wind: 0.0,
            reach: None,
            right_arm: true,
        }
    }

    fn hip(&self) -> Pos2 {
        let lift = match self.stance {
            Stance::Kneeling => 0.24,
            Stance::Walking(_) => 0.46,
            Stance::Seated => 0.02,
        };
        self.base + Vec2::new(0.0, -lift * self.height)
    }

    fn neck(&self) -> Pos2 {
        let lean = if self.stance == Stance::Kneeling { 0.05 } else { 0.0 };
        self.hip() + Vec2::new(lean, -0.33) * self.height
    }

    fn shoulder(&self, side: f32) -> Pos2 {
        self.neck() + Vec2::new(side * 0.13, 0.055) * self.height
    }

    fn paint_arm(&self, painter: &Painter, side: f32, target: Pos2) {
        let h = self.height;
        let shoulder = self.shoulder(side);
        let toward = (shoulder - target).normalized();
        let wrist = target + toward * h * 0.08;
        let elbow = shoulder.lerp(wrist, 0.5) + Vec2::new(side * h * 0.07, h * 0.10);
        let edge = Stroke::new((h * 0.005).max(1.0), MAIL_DARK);
        limb(painter, shoulder, elbow, wrist, h * 0.055, h * 0.03, MAIL, edge);
        for i in 2..9 {
            let t = i as f32 / 10.0;
            let c = shoulder.lerp(elbow, t).lerp(elbow.lerp(wrist, t), t);
            painter.circle_filled(c, h * 0.006, MAIL_DARK);
        }
        let praying = self.stance == Stance::Kneeling;
        art::hand(
            painter,
            wrist,
            if praying { wrist + Vec2::new(-side * 0.01, -0.09) * h } else { target },
            if praying { 0.0 } else { 0.25 },
            h * if praying { 0.09 } else { 0.105 },
            -side,
            SKIN,
            SKIN_SHADE,
        );
    }

    /// The reaching arm on its own, for drawing over the chessboard.
    pub fn paint_right_arm(&self, painter: &Painter) {
        let default = self.base + Vec2::new(0.16, -0.08) * self.height;
        self.paint_arm(painter, 1.0, self.reach.unwrap_or(default));
    }

    pub fn paint(&self, painter: &Painter) {
        let h = self.height;
        let hip = self.hip();
        let neck = self.neck();
        let at = |o: Pos2, x: f32, y: f32| o + Vec2::new(x, y) * h;
        let edge = Stroke::new((h * 0.005).max(1.0), COAT_SHADE);

        // Cloak behind him, stirred by the wind.
        let flap = self.wind * 0.04;
        polygon(
            painter,
            &[
                at(neck, -0.12, 0.03),
                at(neck, 0.10, 0.03),
                at(hip, 0.02, 0.10),
                at(self.base, -0.20 - flap, -0.02),
                at(self.base, -0.33 - flap, -0.05 - flap.abs()),
                at(hip, -0.18, -0.06),
            ],
            Color32::from_rgb(70, 62, 56),
            Stroke::new((h * 0.005).max(1.0), Color32::from_rgb(112, 100, 88)),
        );

        let leg = |a: Pos2, b: Pos2, c: Pos2| {
            let e = Stroke::new((h * 0.005).max(1.0), Color32::from_rgb(30, 22, 18));
            limb(painter, a, b, c, h * 0.055, h * 0.035, LEATHER, e);
            painter.add(Shape::ellipse_filled(c + Vec2::new(0.025, 0.0) * h, Vec2::new(0.055, 0.025) * h, LEATHER));
        };
        match self.stance {
            Stance::Kneeling => {
                let knee_down = at(self.base, 0.02, -0.035);
                leg(at(hip, -0.04, 0.0), knee_down, at(self.base, -0.24, -0.025));
                let knee_up = at(self.base, 0.24, -0.24);
                leg(at(hip, 0.06, 0.0), knee_up, at(self.base, 0.21, -0.025));
            }
            Stance::Walking(phase) => {
                for (side, swing) in [(-1.0f32, phase.sin()), (1.0, -phase.sin())] {
                    let foot = at(self.base, side * 0.06 + swing * 0.12, -0.025 - swing.max(0.0) * 0.03);
                    leg(at(hip, side * 0.05, 0.0), at(hip, side * 0.07 + swing * 0.08, 0.23), foot);
                }
            }
            Stance::Seated => {
                for side in [-1.0f32, 1.0] {
                    leg(at(hip, side * 0.05, 0.0), at(hip, 0.17 + side * 0.05, 0.02), at(hip, 0.15 + side * 0.08, 0.26));
                }
            }
        }

        let praying = self.stance == Stance::Kneeling;
        let far_target = match self.stance {
            Stance::Kneeling => at(neck, 0.055, 0.27),
            Stance::Walking(phase) => at(hip, -0.15 - phase.sin() * 0.05, 0.02),
            Stance::Seated => at(hip, 0.04, -0.01),
        };
        if !praying {
            self.paint_arm(painter, -1.0, far_target);
        }

        // Mail shirt, then the white surcoat over it.
        polygon(
            painter,
            &[at(neck, -0.15, 0.05), at(neck, -0.05, 0.0), at(neck, 0.05, 0.0), at(neck, 0.15, 0.05), at(hip, 0.10, 0.02), at(hip, -0.10, 0.02)],
            MAIL,
            Stroke::new((h * 0.005).max(1.0), MAIL_DARK),
        );
        let (hem_y, hem_w) = match self.stance {
            Stance::Seated => (0.07, 0.15),
            Stance::Kneeling => (0.17, 0.15),
            Stance::Walking(_) => (0.24, 0.14),
        };
        polygon(
            painter,
            &[
                at(neck, -0.105, 0.015),
                at(neck, -0.035, 0.055),
                at(neck, 0.035, 0.055),
                at(neck, 0.105, 0.015),
                at(hip, 0.085, -0.06),
                at(hip, hem_w, hem_y),
                at(hip, 0.0, hem_y - 0.03),
                at(hip, -hem_w, hem_y),
                at(hip, -0.085, -0.06),
            ],
            COAT,
            edge,
        );
        for k in [-0.045f32, 0.03] {
            painter.line_segment([at(neck, k, 0.11), at(hip, k * 1.9, hem_y - 0.04)], edge);
        }
        painter.line_segment([at(hip, -0.09, -0.05), at(hip, 0.09, -0.05)], Stroke::new(h * 0.026, LEATHER));

        self.paint_head(painter, at(neck, self.bow * 0.02, -0.105 + self.bow * 0.025));
        if praying {
            // Both palms pressed together over his chest.
            self.paint_arm(painter, -1.0, far_target);
        }
        if self.right_arm {
            let target = self.reach.unwrap_or(match self.stance {
                Stance::Kneeling => at(neck, 0.085, 0.27),
                Stance::Walking(phase) => at(hip, 0.15 + phase.sin() * 0.05, 0.02),
                Stance::Seated => at(hip, 0.20, -0.02),
            });
            self.paint_arm(painter, 1.0, target);
        }
    }

    fn paint_head(&self, painter: &Painter, c: Pos2) {
        let u = self.height * 0.22;
        let turn = self.turn.clamp(-1.0, 1.0);
        let face = turn * 0.13;
        let p = |x: f32, y: f32| c + Vec2::new(x, y + self.bow * 0.04 * x.signum()) * u;
        let pts = |l: &[(f32, f32)]| l.iter().map(|&(x, y)| p(x, y)).collect::<Vec<_>>();
        let sway = self.wind * 0.05;
        let line = |a: (f32, f32), b: (f32, f32), w: f32, color: Color32| {
            painter.line_segment([p(a.0, a.1), p(b.0, b.1)], Stroke::new((w * u).max(1.0), color));
        };

        // Mail coif pushed back onto the shoulders.
        painter.add(Shape::ellipse_filled(p(0.0, 0.48), Vec2::new(0.34, 0.15) * u, MAIL_DARK));
        // Neck.
        polygon(painter, &pts(&[(-0.13, 0.18), (0.13, 0.18), (0.14, 0.52), (-0.14, 0.52)]), SKIN_SHADE, Stroke::NONE);
        // Hair behind, down to the shoulders.
        polygon(
            painter,
            &pts(&[
                (-0.33 + sway, 0.46),
                (-0.40, 0.08),
                (-0.34, -0.30),
                (-0.16, -0.48),
                (0.10, -0.49),
                (0.31, -0.33),
                (0.40, 0.05),
                (0.37 + sway, 0.46),
                (0.22 + sway, 0.38),
                (0.0, 0.25),
                (-0.20, 0.40),
            ]),
            HAIR,
            Stroke::new((u * 0.012).max(1.0), HAIR_SHADE),
        );
        // Long face, high cheekbones, firm jaw.
        let chin = face * 1.25;
        polygon(
            painter,
            &pts(&[
                (face - 0.235, -0.22),
                (face - 0.13, -0.34),
                (face + 0.13, -0.34),
                (face + 0.235, -0.22),
                (face + 0.245, -0.01),
                (face + 0.18, 0.14),
                (chin + 0.115, 0.32),
                (chin + 0.04, 0.375),
                (chin - 0.06, 0.37),
                (chin - 0.125, 0.31),
                (face - 0.18, 0.14),
                (face - 0.245, -0.01),
            ]),
            SKIN,
            Stroke::new((u * 0.012).max(1.0), SKIN_SHADE),
        );
        for s in [-1.0f32, 1.0] {
            line((face + s * 0.215, 0.03), (face + s * 0.10, 0.19), 0.022, SKIN_SHADE);
            let narrow = (1.0 - (turn * -s).max(0.0) * 0.4).max(0.4);
            let ex = face * 1.25 + s * 0.108;
            let frown = self.resolve * 0.025;
            line((ex + s * 0.085 * narrow, -0.125), (ex - s * 0.07 * narrow, -0.115 + frown), 0.030, HAIR_SHADE);
            painter.add(Shape::ellipse_filled(p(ex, -0.055), Vec2::new(0.062 * narrow, 0.028) * u, Color32::from_rgb(238, 234, 226)));
            painter.circle_filled(p(ex + turn * 0.02, -0.055), 0.026 * u, Color32::from_rgb(58, 86, 108));
            painter.circle_filled(p(ex + turn * 0.02, -0.055), 0.012 * u, INK);
            line((ex - 0.065 * narrow, -0.080), (ex + 0.065 * narrow, -0.080), 0.018, INK);
            // Lines of a hard campaign.
            line((ex - 0.05, 0.0), (ex + 0.04, 0.005), 0.012, SKIN_SHADE);
        }
        let nose = face * 1.25 + turn * 0.085;
        line((face * 1.25, -0.08), (nose + 0.012, 0.11), 0.022, SKIN_SHADE);
        line((nose + 0.012, 0.11), (face * 1.25 - 0.04, 0.125), 0.022, SKIN_SHADE);
        let mouth = face * 1.25;
        line((mouth - 0.085, 0.225), (mouth + 0.085, 0.22), 0.026, Color32::from_rgb(128, 82, 72));
        if self.speaking {
            painter.add(Shape::ellipse_filled(p(mouth, 0.24), Vec2::new(0.045, 0.022) * u, INK));
        }
        line((chin - 0.02, 0.31), (chin + 0.02, 0.31), 0.012, SKIN_SHADE);
        // Front locks and fringe swept off a high forehead.
        polygon(
            painter,
            &pts(&[(face - 0.20, -0.40), (face + 0.06, -0.47), (face + 0.27, -0.33), (face + 0.24, -0.20), (face + 0.06, -0.33), (face - 0.14, -0.29), (face - 0.27, -0.16)]),
            HAIR,
            Stroke::new((u * 0.01).max(1.0), HAIR_SHADE),
        );
        for s in [-1.0f32, 1.0] {
            line((face + s * 0.25, -0.24), (s * 0.32, 0.12), 0.075, HAIR);
            line((s * 0.32, 0.12), (s * 0.29 + sway, 0.42), 0.065, HAIR);
        }
    }
}
