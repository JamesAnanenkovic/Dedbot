//! Death. One set of drawing routines serves the game board, the introduction,
//! the menu portrait and the checkmate cinematic, so he always looks the same.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};

use crate::art::{self, limb, polygon};
use crate::observer::GameEvent;

const ROBE: Color32 = Color32::from_rgb(9, 9, 11);
const ROBE_FOLD: Color32 = Color32::from_rgb(34, 34, 40);
const ROBE_EDGE: Color32 = Color32::from_rgb(72, 72, 80);
const PALE: Color32 = Color32::from_rgb(232, 229, 221);
const PALE_SHADOW: Color32 = Color32::from_rgb(170, 166, 160);
const INK: Color32 = Color32::from_rgb(22, 20, 22);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Neutral,
    Thinking,
    Amused,
    Annoyed,
    Menacing,
    Surprised,
    Tired,
    Victorious,
    Defeated,
}

/// Everything that changes about Death's bearing. Distances are fractions of
/// the body unit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    /// Sideways tilt of the head.
    pub tilt: f32,
    /// How far the head is bowed.
    pub bow: f32,
    /// Shoulders up (positive) or down.
    pub lift: f32,
    /// Torso leaning towards the board.
    pub lean: f32,
    /// Eyes: -1 left, 1 right.
    pub gaze: f32,
    /// Eyes: 1 open, 0 shut.
    pub eyes: f32,
    pub brow: f32,
    pub smile: f32,
    pub mouth: f32,
    /// Left hand brought to the chin.
    pub chin: f32,
    /// Both arms raised, cloak spread.
    pub raise: f32,
    /// Whole body sunk behind the board.
    pub slump: f32,
}

impl Pose {
    pub fn for_state(state: Mood, t: f32) -> Self {
        let base = Self {
            lift: (t * 1.1).sin() * 0.008,
            eyes: 1.0,
            ..Self::default()
        };
        match state {
            Mood::Neutral => base,
            Mood::Thinking => Self { tilt: -0.07, bow: 0.04, brow: 0.5, chin: 1.0, ..base },
            Mood::Amused => Self { tilt: 0.08, smile: 1.0, eyes: 0.75, ..base },
            Mood::Annoyed => Self { brow: 1.0, smile: -0.6, lift: 0.03, ..base },
            Mood::Menacing => Self { bow: 0.05, lean: 0.12, brow: 0.7, smile: 0.4, eyes: 0.6, lift: 0.05, ..base },
            Mood::Surprised => Self { lean: -0.08, bow: -0.06, brow: -1.0, mouth: 0.6, eyes: 1.35, lift: 0.07, ..base },
            Mood::Tired => Self { tilt: 0.06, bow: 0.06, eyes: 0.55, lift: -0.03, ..base },
            Mood::Victorious => Self { bow: -0.05, smile: 0.8, raise: 1.0, lift: 0.07, ..base },
            Mood::Defeated => Self { tilt: 0.16, bow: 0.22, eyes: 0.08, smile: -1.0, lift: -0.09, slump: 1.0, ..base },
        }
    }

    fn lerp(&mut self, to: Self, a: f32) {
        let m = |x: &mut f32, y: f32| *x += (y - *x) * a;
        m(&mut self.tilt, to.tilt);
        m(&mut self.bow, to.bow);
        m(&mut self.lift, to.lift);
        m(&mut self.lean, to.lean);
        m(&mut self.gaze, to.gaze);
        m(&mut self.eyes, to.eyes);
        m(&mut self.brow, to.brow);
        m(&mut self.smile, to.smile);
        m(&mut self.mouth, to.mouth);
        m(&mut self.chin, to.chin);
        m(&mut self.raise, to.raise);
        m(&mut self.slump, to.slump);
    }
}

/// Where Death's body is on screen. `unit` is roughly the height from the
/// shoulders to the crown of the hood.
#[derive(Clone, Copy, Debug)]
pub struct Figure {
    pub neck: Pos2,
    pub unit: f32,
    pub half_shoulders: f32,
    /// Bottom of the robe.
    pub hem: f32,
}

impl Figure {
    /// The figure after the pose has moved it.
    pub fn posed(mut self, pose: &Pose) -> Self {
        self.neck.y += (pose.lean * 0.4 + pose.slump * 0.22) * self.unit;
        self
    }

    pub fn shoulder(&self, pose: &Pose, right: bool) -> Pos2 {
        let side = if right { 1.0 } else { -1.0 };
        let droop = pose.slump * 0.08;
        Pos2::new(
            self.neck.x + side * self.half_shoulders * (1.0 - droop),
            self.neck.y + (0.14 - pose.lift + droop) * self.unit,
        )
    }

    pub fn head(&self, pose: &Pose) -> Pos2 {
        self.neck + Vec2::new(pose.tilt * 0.35, -0.40 + pose.bow * 0.7) * self.unit
    }
}

/// Torso, hood and face. Arms are painted separately so they can pass over
/// the board.
pub fn paint_torso(painter: &egui::Painter, figure: Figure, pose: &Pose) {
    let u = figure.unit;
    let edge = Stroke::new((u * 0.008).max(1.0), ROBE_EDGE);
    let left = figure.shoulder(pose, false);
    let right = figure.shoulder(pose, true);
    let n = figure.neck;
    let w = figure.half_shoulders;
    let hem = figure.hem.max(n.y + u * 0.5);

    let body = [
        Pos2::new(n.x - w * 1.12, hem),
        left + Vec2::new(-u * 0.05, u * 0.10),
        left + Vec2::new(u * 0.01, -u * 0.03),
        Pos2::new(n.x - w * 0.45, n.y - u * 0.02),
        Pos2::new(n.x, n.y - u * 0.08),
        Pos2::new(n.x + w * 0.45, n.y - u * 0.02),
        right + Vec2::new(-u * 0.01, -u * 0.03),
        right + Vec2::new(u * 0.05, u * 0.10),
        Pos2::new(n.x + w * 1.12, hem),
    ];
    polygon(painter, &body, ROBE, edge);
    for k in [-0.62f32, -0.25, 0.25, 0.62] {
        painter.line_segment(
            [
                Pos2::new(n.x + k * w * 0.55, n.y + u * 0.20),
                Pos2::new(n.x + k * w, hem),
            ],
            Stroke::new((u * 0.012).max(1.0), ROBE_FOLD),
        );
    }
    paint_head(painter, figure.head(pose), u, n, pose);
}

fn paint_head(painter: &egui::Painter, c: Pos2, u: f32, neck: Pos2, pose: &Pose) {
    let (sin, cos) = (pose.tilt * 0.9).sin_cos();
    let p = |x: f32, y: f32| c + Vec2::new(x * cos - y * sin, x * sin + y * cos) * u;
    let pts = |list: &[(f32, f32)]| list.iter().map(|&(x, y)| p(x, y)).collect::<Vec<_>>();
    let edge = Stroke::new((u * 0.008).max(1.0), ROBE_EDGE);

    // Hood, falling into the shoulders so head and body are one piece.
    let mut hood = vec![neck + Vec2::new(-0.52, 0.16) * u];
    hood.extend(pts(&[
        (-0.35, 0.12),
        (-0.34, -0.20),
        (-0.20, -0.39),
        (0.0, -0.45),
        (0.20, -0.39),
        (0.34, -0.20),
        (0.35, 0.12),
    ]));
    hood.push(neck + Vec2::new(0.52, 0.16) * u);
    hood.push(neck + Vec2::new(0.0, 0.34) * u);
    polygon(painter, &hood, ROBE, edge);

    // Black cap framing a chalk-white face.
    polygon(
        painter,
        &pts(&[
            (-0.235, 0.10),
            (-0.245, -0.17),
            (-0.14, -0.32),
            (0.0, -0.355),
            (0.14, -0.32),
            (0.245, -0.17),
            (0.235, 0.10),
            (0.10, 0.34),
            (-0.10, 0.34),
        ]),
        Color32::from_rgb(3, 3, 4),
        Stroke::new((u * 0.006).max(1.0), ROBE_FOLD),
    );
    polygon(
        painter,
        &pts(&[
            (-0.165, -0.15),
            (-0.09, -0.235),
            (0.0, -0.245),
            (0.09, -0.235),
            (0.165, -0.15),
            (0.170, 0.01),
            (0.135, 0.16),
            (0.060, 0.27 + pose.mouth * 0.02),
            (0.0, 0.29 + pose.mouth * 0.025),
            (-0.060, 0.27 + pose.mouth * 0.02),
            (-0.135, 0.16),
            (-0.170, 0.01),
        ]),
        PALE,
        Stroke::new((u * 0.007).max(1.0), PALE_SHADOW),
    );
    // Hollow cheeks.
    for s in [-1.0f32, 1.0] {
        polygon(
            painter,
            &pts(&[(s * 0.158, 0.03), (s * 0.135, 0.15), (s * 0.075, 0.20), (s * 0.105, 0.09)]),
            Color32::from_rgba_unmultiplied(90, 86, 92, 60),
            Stroke::NONE,
        );
    }
    let line = |a: (f32, f32), b: (f32, f32), width: f32, color: Color32| {
        painter.line_segment([p(a.0, a.1), p(b.0, b.1)], Stroke::new((width * u).max(1.0), color));
    };
    for s in [-1.0f32, 1.0] {
        let brow = pose.brow * 0.022;
        line((s * 0.130, -0.085 - brow * 0.4), (s * 0.035, -0.080 + brow), 0.016, INK);
        let open = 0.022 * pose.eyes.clamp(0.0, 1.5);
        let ex = s * 0.080;
        painter.add(Shape::ellipse_filled(
            p(ex, -0.035),
            Vec2::new(0.045, 0.012 + open) * u,
            Color32::from_rgba_unmultiplied(80, 74, 84, 70),
        ));
        if pose.eyes > 0.2 {
            painter.add(Shape::ellipse_filled(p(ex, -0.035), Vec2::new(0.036, open) * u, Color32::from_rgb(248, 246, 240)));
            painter.circle_filled(p(ex + pose.gaze * 0.018, -0.035), open.min(0.020) * u, INK);
        }
        line((ex - 0.042, -0.035 - open), (ex + 0.042, -0.035 - open), 0.010, INK);
    }
    line((0.005, -0.04), (-0.016, 0.085), 0.010, PALE_SHADOW);
    line((-0.016, 0.085), (0.022, 0.092), 0.010, PALE_SHADOW);
    let corner = 0.170 - pose.smile * 0.020;
    let mouth = Color32::from_rgb(96, 82, 84);
    line((-0.065, corner), (0.0, 0.170), 0.012, mouth);
    line((0.0, 0.170), (0.065, corner), 0.012, mouth);
    if pose.mouth > 0.05 {
        painter.add(Shape::ellipse_filled(p(0.0, 0.182), Vec2::new(0.035, 0.022 * pose.mouth) * u, INK));
    }
}

/// A whole arm: one sleeve from the shoulder to the wrist, with the hand
/// growing out of its cuff and reaching for `grip_point`.
pub fn paint_arm(
    painter: &egui::Painter,
    figure: Figure,
    shoulder: Pos2,
    grip_point: Pos2,
    grip: f32,
    right: bool,
    hand_size: f32,
) {
    let (elbow, wrist) = arm_joints(figure, shoulder, grip_point, right, hand_size);
    let thumb = if right { 1.0 } else { -1.0 };
    paint_posed_arm(painter, figure.unit, [shoulder, elbow, wrist], grip_point, grip, thumb, hand_size);
}

/// The same arm with the elbow and wrist chosen by the caller.
pub fn paint_posed_arm(
    painter: &egui::Painter,
    u: f32,
    [shoulder, elbow, wrist]: [Pos2; 3],
    grip_point: Pos2,
    grip: f32,
    thumb: f32,
    hand_size: f32,
) {
    let edge = Stroke::new((u * 0.008).max(1.0), ROBE_EDGE);
    limb(painter, shoulder, elbow, wrist, u * 0.15, hand_size * 0.24, ROBE, edge);
    painter.add(Shape::line(
        vec![shoulder.lerp(elbow, 0.35), shoulder.lerp(elbow, 0.75).lerp(wrist, 0.25), elbow.lerp(wrist, 0.80)],
        Stroke::new((u * 0.012).max(1.0), ROBE_FOLD),
    ));
    art::hand(painter, wrist, grip_point, grip, hand_size, thumb, PALE, INK);
}

/// An arm with its elbow hanging naturally, for standing and seated figures.
pub fn paint_hanging_arm(
    painter: &egui::Painter,
    u: f32,
    shoulder: Pos2,
    grip_point: Pos2,
    grip: f32,
    right: bool,
    hand_size: f32,
) {
    let joints = hanging_joints(u, shoulder, grip_point, right, hand_size);
    let thumb = if right { 1.0 } else { -1.0 };
    paint_posed_arm(painter, u, joints, grip_point, grip, thumb, hand_size);
}

pub fn hanging_joints(u: f32, shoulder: Pos2, grip_point: Pos2, right: bool, hand_size: f32) -> [Pos2; 3] {
    let side = if right { 1.0 } else { -1.0 };
    let wrist = grip_point + (shoulder - grip_point).normalized() * hand_size * 0.74;
    [shoulder, shoulder.lerp(wrist, 0.5) + Vec2::new(side * u * 0.12, u * 0.24), wrist]
}

/// Elbow control point and wrist. The wrist always sits a fixed hand-length
/// behind the fingers, on the shoulder's side.
pub fn arm_joints(figure: Figure, shoulder: Pos2, grip_point: Pos2, right: bool, hand_size: f32) -> (Pos2, Pos2) {
    let toward = (shoulder - grip_point).normalized() * 0.5 + Vec2::new(0.0, -0.8);
    let wrist = grip_point + toward.normalized() * hand_size * 0.74;
    let side = if right { 1.0 } else { -1.0 };
    let reach = (wrist - shoulder).length();
    // A short reach bends the elbow out; a long one straightens it.
    let slack = (figure.unit * 2.2 - reach).max(0.0);
    let out = (slack * 0.8 + figure.unit * 0.3).min(figure.unit * 0.95);
    let elbow = shoulder.lerp(wrist, 0.5) + Vec2::new(side * out, -slack * 0.08);
    (elbow, wrist)
}

/// The cloak hanging from a raised arm.
pub fn paint_drape(painter: &egui::Painter, figure: Figure, [shoulder, elbow, wrist]: [Pos2; 3], right: bool, amount: f32) {
    if amount <= 0.02 {
        return;
    }
    let u = figure.unit;
    let hang = figure.hem.min(wrist.y + u * 1.5 * amount);
    let side = if right { 1.0 } else { -1.0 };
    let cloth = [
        shoulder,
        elbow,
        wrist,
        Pos2::new(wrist.x - side * u * 0.10, wrist.y + (hang - wrist.y) * 0.55),
        Pos2::new(elbow.x - side * u * 0.05, hang),
        Pos2::new(figure.neck.x + side * figure.half_shoulders * 0.9, figure.hem),
    ];
    polygon(painter, &cloth, ROBE, Stroke::new((u * 0.008).max(1.0), ROBE_EDGE));
    for k in [0.35f32, 0.65] {
        painter.line_segment(
            [shoulder.lerp(wrist, k), Pos2::new(shoulder.lerp(wrist, k).x, hang - u * 0.1)],
            Stroke::new((u * 0.012).max(1.0), ROBE_FOLD),
        );
    }
}

#[derive(Clone)]
pub struct DeathCharacter {
    mood: Mood,
    base: Mood,
    until: f32,
    pose: Pose,
    last_t: f32,
    blink_until: f32,
    next_blink: f32,
    move_pulse: f32,
    capture_pulse: f32,
    check_pulse: f32,
    defeat_at: Option<f32>,
    gaze_side: f32,
    gaze_until: f32,
    speaking: bool,
}

impl Default for DeathCharacter {
    fn default() -> Self {
        Self::new()
    }
}

impl DeathCharacter {
    pub fn new() -> Self {
        Self {
            mood: Mood::Neutral,
            base: Mood::Neutral,
            until: 0.0,
            pose: Pose::for_state(Mood::Neutral, 0.0),
            last_t: 0.0,
            blink_until: 0.0,
            next_blink: 2.5,
            move_pulse: -10.0,
            capture_pulse: -10.0,
            check_pulse: -10.0,
            defeat_at: None,
            gaze_side: 0.0,
            gaze_until: 0.0,
            speaking: false,
        }
    }

    pub fn reset(&mut self, now: f32) {
        *self = Self::new();
        self.last_t = now;
        self.next_blink = now + 2.0;
    }

    pub fn react(&mut self, event: GameEvent, now: f32) {
        let (mood, dur) = match event {
            GameEvent::HumanPieceCaptured(_) => (Mood::Amused, 2.8),
            GameEvent::DedbotPieceCaptured(_) => (Mood::Annoyed, 2.8),
            GameEvent::HumanLosesQueen => (Mood::Amused, 4.0),
            GameEvent::DedbotLosesQueen => (Mood::Menacing, 4.0),
            GameEvent::HumanBlunder => (Mood::Amused, 3.2),
            GameEvent::DedbotBlunder => (Mood::Annoyed, 3.0),
            GameEvent::HumanInCheck => (Mood::Menacing, 3.5),
            GameEvent::DedbotInCheck => (Mood::Surprised, 2.2),
            GameEvent::Promotion => (Mood::Surprised, 2.0),
            GameEvent::CheckmateDedbotWins | GameEvent::FastCheckmateDedbotWins => {
                (Mood::Victorious, f32::INFINITY)
            }
            GameEvent::CheckmateHumanWins | GameEvent::TimeoutHumanWins => {
                self.defeat_at = Some(now);
                (Mood::Defeated, f32::INFINITY)
            }
            GameEvent::Stalemate => (Mood::Annoyed, 4.0),
            GameEvent::TimeoutDedbotWins => (Mood::Victorious, f32::INFINITY),
            GameEvent::MajorMaterialLoss
            | GameEvent::FirstCaptureBefore
            | GameEvent::FirstCaptureAfter
            | GameEvent::GameStarted => (Mood::Neutral, 0.0),
        };
        if dur > 0.0 {
            self.mood = mood;
            self.until = now + dur;
        }
        match event {
            GameEvent::HumanPieceCaptured(_) | GameEvent::DedbotPieceCaptured(_) => {
                self.capture_pulse = now
            }
            GameEvent::HumanInCheck | GameEvent::DedbotInCheck => self.check_pulse = now,
            _ => {}
        }
    }

    pub fn note_move(&mut self, by_death: bool, now: f32) {
        self.move_pulse = now;
        if by_death && now >= self.until {
            self.mood = Mood::Neutral;
        }
    }

    /// Look towards a square: `side` is -1 (left) to 1 (right).
    pub fn watch(&mut self, side: f32, now: f32) {
        self.gaze_side = side.clamp(-1.0, 1.0);
        self.gaze_until = now + 1.6;
    }

    pub fn set_speaking(&mut self, speaking: bool) {
        self.speaking = speaking;
    }

    pub fn update(&mut self, now: f32, fullmove: u32, game_over: bool, thinking: bool) {
        let dt = (now - self.last_t).clamp(0.0, 0.1);
        self.last_t = now;
        if now >= self.next_blink {
            self.blink_until = now + 0.12;
            self.next_blink = now + 2.8 + ((now * 13.0).sin().abs() * 2.2);
        }
        if now >= self.until {
            self.base = if game_over {
                self.base
            } else if thinking {
                Mood::Thinking
            } else if fullmove >= 40 {
                Mood::Tired
            } else {
                Mood::Neutral
            };
            self.mood = self.base;
        } else if thinking && matches!(self.mood, Mood::Neutral | Mood::Thinking | Mood::Tired) {
            self.mood = Mood::Thinking;
        }
        let mut target = Pose::for_state(self.mood, now);
        if now < self.gaze_until {
            target.gaze = self.gaze_side;
            target.tilt += self.gaze_side * 0.04;
        }
        let pulse = |start: f32, len: f32| {
            let age = now - start;
            if (0.0..len).contains(&age) {
                (age / len * std::f32::consts::PI).sin()
            } else {
                0.0
            }
        };
        target.bow += 0.08 * pulse(self.move_pulse, 0.7);
        target.lean += 0.14 * pulse(self.capture_pulse, 0.9);
        target.lift += 0.08 * pulse(self.check_pulse, 0.8);
        if self.speaking {
            target.mouth += 0.7 * (now * 11.0).sin().abs();
        }
        self.pose.lerp(target, 1.0 - (-dt * 7.0).exp());
    }

    /// The pose to draw this instant (includes blinking).
    pub fn pose_at(&self, now: f32) -> Pose {
        let mut pose = self.pose;
        if now < self.blink_until {
            pose.eyes = 0.0;
        }
        pose
    }

    pub fn defeat_anim_active(&self, now: f32) -> bool {
        self.defeat_at.is_some_and(|start| now - start < 4.5)
    }

    /// Head-and-shoulders portrait.
    pub fn draw(&self, ui: &mut egui::Ui, size: f32, now: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, size * 0.06, Color32::from_rgb(52, 55, 60));
        let figure = Figure {
            neck: Pos2::new(rect.center().x, rect.top() + size * 0.80),
            unit: size * 0.92,
            half_shoulders: size * 0.50,
            hem: rect.bottom() + size,
        };
        paint_torso(&painter, figure, &self.pose_at(now));
    }

    /// Standing-height figure for the menu.
    pub fn paint(&self, painter: &egui::Painter, rect: Rect, now: f32) {
        let s = rect.height();
        art::glow(painter, rect.center(), Vec2::splat(s * 0.65), Color32::from_rgb(58, 60, 68));
        let figure = Figure {
            neck: Pos2::new(rect.center().x, rect.top() + s * 0.43),
            unit: s * 0.42,
            half_shoulders: s * 0.20,
            hem: rect.bottom(),
        };
        let pose = self.pose_at(now);
        paint_torso(painter, figure, &pose);
        for right in [false, true] {
            let shoulder = figure.shoulder(&pose, right);
            let hand = shoulder + Vec2::new(if right { 0.08 } else { -0.08 }, 0.34) * s;
            paint_hanging_arm(painter, figure.unit, shoulder, hand, 0.1, right, s * 0.11);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hands_stay_attached_to_their_shoulders() {
        let figure = Figure { neck: Pos2::new(400.0, 200.0), unit: 200.0, half_shoulders: 130.0, hem: 600.0 };
        let pose = Pose::for_state(Mood::Neutral, 0.0);
        for right in [false, true] {
            let shoulder = figure.shoulder(&pose, right);
            for target in [Pos2::new(200.0, 300.0), Pos2::new(650.0, 560.0), Pos2::new(400.0, 260.0)] {
                let (_, wrist) = arm_joints(figure, shoulder, target, right, 50.0);
                // The fingers reach 0.94 hand-lengths past the wrist.
                assert!((wrist.distance(target) - 37.0).abs() < 0.01);
            }
        }
    }

    #[test]
    fn head_and_shoulders_move_together() {
        let figure = Figure { neck: Pos2::new(400.0, 200.0), unit: 200.0, half_shoulders: 130.0, hem: 600.0 };
        let slumped = figure.posed(&Pose::for_state(Mood::Defeated, 0.0));
        assert!(slumped.neck.y > figure.neck.y);
    }

    #[test]
    fn every_reaction_has_its_own_pose() {
        use Mood::*;
        let moods = [Neutral, Thinking, Amused, Annoyed, Menacing, Surprised, Tired, Victorious, Defeated];
        for (i, a) in moods.iter().enumerate() {
            for b in &moods[i + 1..] {
                assert_ne!(Pose::for_state(*a, 0.0), Pose::for_state(*b, 0.0), "{a:?} vs {b:?}");
            }
        }
    }

    #[test]
    fn defeat_reaction_sets_defeat_animation() {
        let mut death = DeathCharacter::new();
        death.react(GameEvent::CheckmateHumanWins, 10.0);
        assert_eq!(death.mood, Mood::Defeated);
        assert!(death.defeat_anim_active(11.0));
        assert!(!death.defeat_anim_active(20.0));
    }
}
