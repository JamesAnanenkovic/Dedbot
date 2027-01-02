//! The four-scene introduction: the knight prays, sits at the stone table,
//! Death arrives, and the game is agreed with a handshake.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, Vec2};
use dedbot::board::{Color, PieceType};

use crate::art::{self, ease, polygon};
use crate::character::{hanging_joints, paint_drape, paint_hanging_arm, paint_posed_arm, paint_torso, Figure, Mood, Pose};
use crate::knight::{Knight, Stance};

const SCENE2: f32 = 7.0;
const SCENE3: f32 = 27.5;
const SCENE4: f32 = 64.5;
const SHAKE_START: f32 = 66.5;
const CLASPED: f32 = 68.3;
const RELEASE: f32 = 70.8;
const SHAKE_END: f32 = 72.4;
pub const INTRO_END: f32 = 81.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    Knight,
    Death,
}

#[derive(Clone, Copy, Debug)]
pub struct IntroCue {
    pub at: f32,
    pub until: f32,
    pub speaker: Speaker,
    pub text: &'static str,
}

const fn knight(at: f32, until: f32, text: &'static str) -> IntroCue {
    IntroCue { at, until, speaker: Speaker::Knight, text }
}

const fn death(at: f32, until: f32, text: &'static str) -> IntroCue {
    IntroCue { at, until, speaker: Speaker::Death, text }
}

pub const CUES: &[IntroCue] = &[
    knight(13.0, 15.2, "Who are you?"),
    death(15.8, 18.0, "I am Death."),
    knight(18.6, 20.8, "You have come for me?"),
    death(21.4, 24.4, "I have been at your side for a long time."),
    knight(25.0, 26.8, "I know."),
    death(29.8, 31.6, "Are you prepared?"),
    knight(32.2, 35.0, "My flesh is afraid, but I am not."),
    death(35.6, 37.4, "Are you ready?"),
    knight(38.0, 39.8, "Wait a moment."),
    death(40.4, 43.4, "You all say that, but I have no respite."),
    knight(44.0, 46.2, "You play chess, don't you?"),
    death(46.8, 48.6, "How do you know that?"),
    knight(49.2, 51.8, "I have seen it in the paintings."),
    death(52.4, 55.0, "Yes, I am quite a skillful player."),
    knight(55.6, 57.6, "But no more so than I."),
    death(58.2, 61.2, "Why do you wish to play chess to stop me?"),
    knight(61.8, 63.6, "That's my concern."),
    knight(73.2, 79.8, "As long as I resist you, I live; if I win, you set me free."),
];

#[derive(Clone, Debug, Default)]
pub struct IntroState {
    pub started_at: f32,
}

impl IntroState {
    pub fn start(&mut self, now: f32) {
        self.started_at = now;
    }

    pub fn elapsed(&self, now: f32) -> f32 {
        (now - self.started_at).max(0.0)
    }

    /// Jump to the next line or scene. The handshake always plays in full.
    pub fn advance(&mut self, now: f32) {
        let t = self.elapsed(now);
        if (SCENE4..SHAKE_END).contains(&t) {
            return;
        }
        let next = CUES
            .iter()
            .map(|c| c.at)
            .chain([SCENE2, SCENE3, SCENE4])
            .filter(|&at| at > t + 0.05)
            .fold(f32::INFINITY, f32::min);
        if next.is_finite() {
            self.started_at = now - next;
        }
    }
}

pub fn cue_at(t: f32) -> Option<IntroCue> {
    CUES.iter().copied().find(|c| t >= c.at && t <= c.until)
}

pub fn scene_at(t: f32) -> u8 {
    match t {
        t if t < SCENE2 => 0,
        t if t < SCENE3 => 1,
        t if t < SCENE4 => 2,
        _ => 3,
    }
}

/// 0 = hands at rest, 1 = clasped.
pub fn shake_progress(t: f32) -> f32 {
    if t < CLASPED {
        ease((t - SHAKE_START) / (CLASPED - SHAKE_START))
    } else if t < RELEASE {
        1.0
    } else {
        1.0 - ease((t - RELEASE) / (SHAKE_END - RELEASE))
    }
}

/// Maps composition coordinates (x from the centre, y down from the top, both
/// in stage heights) to the screen.
#[derive(Clone, Copy)]
struct Stage {
    origin: Pos2,
    h: f32,
}

impl Stage {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.origin + Vec2::new(x, y) * self.h
    }

    fn pts(&self, list: &[(f32, f32)]) -> Vec<Pos2> {
        list.iter().map(|&(x, y)| self.p(x, y)).collect()
    }
}

pub fn paint_intro(painter: &egui::Painter, rect: Rect, t: f32) {
    let scene = scene_at(t);
    let (begin, end) = [(0.0, SCENE2), (SCENE2, SCENE3), (SCENE3, SCENE4), (SCENE4, INTRO_END)][scene as usize];
    let progress = (t - begin) / (end - begin);

    // The art stays above the dialogue band.
    let view = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + rect.height() * 0.04),
        Pos2::new(rect.right(), rect.bottom() - rect.height() * 0.22),
    );
    painter.rect_filled(rect, 0.0, Color32::BLACK);
    let clipped = painter.with_clip_rect(view);
    let zoom = 1.0 + 0.05 * ease(progress);
    let h = view.height().min(view.width() / 1.25) * zoom;
    let stage = Stage {
        origin: Pos2::new(view.center().x, view.center().y - h * 0.5),
        h,
    };

    paint_landscape(&clipped, view, stage, t);
    match scene {
        0 => paint_prayer(&clipped, stage, t),
        1 => paint_arrival(&clipped, stage, t),
        2 => paint_meeting(&clipped, stage, t),
        _ => paint_agreement(&clipped, stage, t),
    }

    // Dip to black between scenes.
    let edge = (t - begin).min(end - t);
    let black = 1.0 - (edge / 0.6).clamp(0.0, 1.0);
    if black > 0.0 {
        clipped.rect_filled(view, 0.0, Color32::from_black_alpha((black * 255.0) as u8));
    }

    if let Some(cue) = cue_at(t) {
        paint_dialogue(painter, rect, view.bottom(), cue, t - cue.at);
    }
}

fn paint_landscape(painter: &egui::Painter, view: Rect, s: Stage, t: f32) {
    let horizon = s.p(0.0, 0.46).y;
    let sky = Rect::from_min_max(view.min, Pos2::new(view.right(), horizon));
    art::gradient(painter, sky, Color32::from_rgb(58, 64, 74), Color32::from_rgb(168, 170, 168));
    // Overcast, drifting slowly.
    for i in 0..14 {
        let f = i as f32;
        let x = ((f * 0.618).fract() * 2.6 - 1.3 + t * (0.006 + 0.002 * (i % 3) as f32) + 1.3).rem_euclid(2.6) - 1.3;
        let y = 0.04 + (f * 0.377).fract() * 0.30;
        let shade = 60 + (i % 5) as u8 * 22;
        art::glow(
            painter,
            s.p(x, y),
            Vec2::new(0.34, 0.06) * s.h,
            Color32::from_rgba_unmultiplied(shade, shade + 4, shade + 10, 150),
        );
    }
    let sea = Rect::from_min_max(Pos2::new(view.left(), horizon), view.max);
    art::gradient(painter, sea, Color32::from_rgb(92, 104, 112), Color32::from_rgb(24, 32, 40));
    for row in 0..16 {
        let d = row as f32 / 16.0;
        let y = horizon + (d * d * 0.36 + 0.008) * s.h;
        let amp = (0.002 + d * 0.006) * s.h;
        let wave: Vec<Pos2> = (0..=60)
            .map(|i| {
                let x = view.left() + view.width() * i as f32 / 60.0;
                let phase = i as f32 * 0.9 + t * (1.1 + d) + row as f32 * 2.3;
                Pos2::new(x, y + phase.sin() * amp)
            })
            .collect();
        painter.add(Shape::line(
            wave,
            Stroke::new(1.0 + d * 1.5, Color32::from_rgba_unmultiplied(200, 208, 212, (40.0 + d * 50.0) as u8)),
        ));
    }
    // Rocky shore.
    let shore = [
        (-1.5, 0.75), (-1.05, 0.70), (-0.82, 0.74), (-0.55, 0.715), (-0.30, 0.76), (-0.05, 0.735),
        (0.22, 0.775), (0.48, 0.72), (0.70, 0.75), (0.95, 0.69), (1.5, 0.73), (1.5, 1.3), (-1.5, 1.3),
    ];
    polygon(painter, &s.pts(&shore), Color32::from_rgb(70, 68, 66), Stroke::new(1.5, Color32::from_rgb(122, 118, 112)));
    for i in 0..60 {
        let f = i as f32;
        let x = (f * 0.618).fract() * 2.4 - 1.2;
        let y = 0.80 + (f * 0.377).fract() * 0.22;
        let r = Vec2::new(0.012 + (f * 0.29).fract() * 0.03, 0.006 + (f * 0.47).fract() * 0.012) * s.h;
        let tone = 46 + (i % 6) as u8 * 9;
        painter.add(Shape::ellipse_filled(s.p(x, y), r, Color32::from_rgb(tone, tone - 2, tone - 5)));
    }
}

/// A faceted boulder standing on `(x, ground)`.
fn paint_rock(painter: &egui::Painter, s: Stage, x: f32, ground: f32, w: f32, height: f32) {
    let shape = [
        (-0.55, 0.0), (-0.47, -0.42), (-0.34, -0.50), (-0.26, -0.86), (-0.04, -1.0),
        (0.10, -0.88), (0.28, -0.93), (0.42, -0.55), (0.52, -0.40), (0.56, 0.0),
    ];
    let at = |&(a, b): &(f32, f32)| s.p(x + a * w, ground + b * height);
    let points: Vec<Pos2> = shape.iter().map(at).collect();
    polygon(painter, &points, Color32::from_rgb(82, 80, 77), Stroke::new(1.5, Color32::from_rgb(132, 128, 120)));
    let face: Vec<Pos2> = [(-0.04, -1.0), (0.10, -0.88), (0.06, -0.45), (0.20, 0.0), (-0.14, 0.0), (-0.16, -0.55)]
        .iter()
        .map(at)
        .collect();
    polygon(painter, &face, Color32::from_rgb(64, 62, 60), Stroke::NONE);
}

const GROUND: f32 = 0.93;
const SEAT: f32 = 0.74;
const TABLE_TOP: f32 = 0.70;
const KNIGHT_X: f32 = -0.37;
const DEATH_X: f32 = 0.37;

fn knight_in(s: Stage, x: f32, y: f32, stance: Stance, t: f32) -> Knight {
    let mut k = Knight::new(s.p(x, y), s.h * 0.66, stance);
    k.wind = (t * 1.6).sin() * 0.6 + (t * 3.7).sin() * 0.25;
    let cue = cue_at(t);
    k.speaking = cue.is_some_and(|c| c.speaker == Speaker::Knight) && (t * 9.0).sin() > -0.3;
    k
}

/// The tall formations behind each player and the stones they sit on.
fn paint_formations(painter: &egui::Painter, s: Stage) {
    paint_rock(painter, s, -0.66, 0.87, 0.34, 0.50);
    paint_rock(painter, s, 0.66, 0.87, 0.34, 0.54);
    paint_rock(painter, s, KNIGHT_X - 0.03, GROUND, 0.30, GROUND - SEAT);
    paint_rock(painter, s, DEATH_X + 0.03, GROUND, 0.30, GROUND - SEAT);
}

fn paint_table(painter: &egui::Painter, s: Stage) {
    paint_rock(painter, s, 0.0, GROUND + 0.02, 0.30, GROUND - TABLE_TOP - 0.02);
    let slab = [(-0.23, TABLE_TOP + 0.035), (-0.19, TABLE_TOP - 0.055), (0.20, TABLE_TOP - 0.06), (0.235, TABLE_TOP + 0.03), (0.19, TABLE_TOP + 0.085), (-0.18, TABLE_TOP + 0.09)];
    polygon(painter, &s.pts(&slab), Color32::from_rgb(98, 95, 90), Stroke::new(1.5, Color32::from_rgb(150, 146, 136)));

    // Board in perspective with the pieces set out: Death's side on the right.
    let (top, depth) = (TABLE_TOP - 0.035, 0.085);
    let corner = |file: f32, rank: f32| {
        let d = rank / 8.0;
        s.p((file / 8.0 - 0.5) * (0.28 + 0.06 * d), top + depth * d)
    };
    for r in 0..8 {
        for f in 0..8 {
            let (f0, r0) = (f as f32, r as f32);
            let quad = vec![corner(f0, r0), corner(f0 + 1.0, r0), corner(f0 + 1.0, r0 + 1.0), corner(f0, r0 + 1.0)];
            let fill = if (r + f) % 2 == 0 { Color32::from_rgb(206, 198, 182) } else { Color32::from_rgb(62, 56, 52) };
            painter.add(Shape::convex_polygon(quad, fill, Stroke::NONE));
        }
    }
    use PieceType::*;
    let back = [Rook, Knight_, Bishop, Queen, King, Bishop, Knight_, Rook];
    let cell = s.h * 0.047;
    for rank in 0..8 {
        // Files run across the table: the two armies face each other.
        for (file, color) in [(0, Color::White), (1, Color::White), (6, Color::Black), (7, Color::Black)] {
            let kind = if file == 0 || file == 7 { back[rank] } else { Pawn };
            let centre = corner(file as f32 + 0.5, rank as f32 + 0.5) - Vec2::new(0.0, cell * 0.32);
            crate::draw_piece(painter, centre, cell, crate::piece_code(color, kind));
        }
    }
}

use PieceType::Knight as Knight_;

fn paint_prayer(painter: &egui::Painter, s: Stage, t: f32) {
    paint_rock(painter, s, -0.70, 0.84, 0.44, 0.30);
    paint_rock(painter, s, 0.62, 0.80, 0.26, 0.17);
    let mut k = Knight::new(s.p(-0.04, 0.95), s.h * 0.74, Stance::Kneeling);
    k.wind = (t * 1.6).sin() * 0.7 + (t * 3.7).sin() * 0.3;
    k.turn = 0.75;
    k.bow = 0.8 + (t * 0.9).sin() * 0.08;
    k.paint(painter);
}

fn paint_arrival(painter: &egui::Painter, s: Stage, t: f32) {
    let local = t - SCENE2;
    paint_formations(painter, s);
    const WALK: f32 = 3.6;
    let mut k = if local < WALK {
        let p = ease(local / WALK);
        let x = -0.95 + (KNIGHT_X + 0.95) * p;
        let mut k = knight_in(s, x, GROUND, Stance::Walking(p * 14.0), t);
        k.turn = 0.8;
        k
    } else {
        let sit = ease((local - WALK) / 0.9);
        let mut k = knight_in(s, KNIGHT_X, GROUND + (SEAT - GROUND) * sit, Stance::Seated, t);
        // Settles facing the board, then turns to us.
        k.turn = 0.8 * (1.0 - ease((local - WALK - 1.2) / 1.2));
        k
    };
    k.resolve = 0.4;
    k.paint(painter);
    paint_table(painter, s);
}

fn death_pose(t: f32) -> Pose {
    let cue = cue_at(t);
    let mood = match cue.map(|c| c.text) {
        Some("How do you know that?") => Mood::Surprised,
        Some("Yes, I am quite a skillful player.") => Mood::Amused,
        Some("Why do you wish to play chess to stop me?") => Mood::Menacing,
        _ => Mood::Neutral,
    };
    let mut pose = Pose::for_state(mood, t);
    pose.gaze = -0.6;
    // He only moves gently; surprise is a small tilt, not a start.
    pose.lean *= 0.4;
    pose.brow *= 0.5;
    pose.mouth *= 0.3;
    if mood == Mood::Surprised {
        pose.tilt = -0.07;
    }
    if cue.is_some_and(|c| c.speaker == Speaker::Death) {
        pose.mouth += 0.6 * (t * 10.0).sin().abs();
    }
    if (t * 0.9).sin() > 0.995 {
        pose.eyes = 0.0;
    }
    pose
}

fn paint_meeting(painter: &egui::Painter, s: Stage, t: f32) {
    let local = t - SCENE3;
    paint_formations(painter, s);
    let mut k = knight_in(s, KNIGHT_X, SEAT, Stance::Seated, t);
    k.turn = 0.7;
    let text = cue_at(t).map(|c| c.text);
    k.bow = match text {
        Some("My flesh is afraid, but I am not.") => 0.35,
        _ => 0.0,
    };
    k.resolve = if matches!(text, Some("But no more so than I." | "That's my concern.")) { 1.0 } else { 0.4 };
    if text == Some("Wait a moment.") {
        k.reach = Some(s.p(KNIGHT_X + 0.22, 0.40));
    }
    k.paint(painter);
    paint_table(painter, s);

    // Death stands, then lifts his arm and the cloak with it.
    let pose = death_pose(t);
    let figure = Figure { neck: s.p(0.43, 0.38), unit: s.h * 0.23, half_shoulders: s.h * 0.125, hem: s.p(0.0, 0.99).y };
    let raise = ease((local - 1.0) / 1.6);
    let shoulder = figure.shoulder(&pose, true);
    let hanging = shoulder + Vec2::new(0.05, 0.28) * s.h;
    let raised = shoulder + Vec2::new(0.23, -0.17) * s.h;
    let hand = hanging + (raised - hanging) * raise;
    let size = s.h * 0.085;
    let joints = hanging_joints(figure.unit, shoulder, hand, true, size);
    paint_drape(painter, figure, joints, true, raise);
    paint_torso(painter, figure, &pose);
    paint_hanging_arm(painter, figure.unit, shoulder, hand, 0.1, true, size);
    let left = figure.shoulder(&pose, false);
    paint_hanging_arm(painter, figure.unit, left, left + Vec2::new(-0.03, 0.28) * s.h, 0.1, false, size);

    // He arrives out of the grey.
    let veil = 1.0 - ease(local / 1.8);
    if veil > 0.0 {
        art::glow(painter, s.p(0.45, 0.6), Vec2::new(0.34, 0.65) * s.h, Color32::from_rgba_unmultiplied(110, 114, 118, (veil * 255.0) as u8));
    }
}

fn paint_agreement(painter: &egui::Painter, s: Stage, t: f32) {
    paint_formations(painter, s);
    let reach = shake_progress(t);
    let pump = if (CLASPED..RELEASE).contains(&t) { ((t - CLASPED) * 9.0).sin() * 0.018 } else { 0.0 };
    let meet = (0.0, 0.47 + pump);

    let mut k = knight_in(s, KNIGHT_X, SEAT, Stance::Seated, t);
    k.turn = 0.75;
    k.resolve = 1.0;
    k.right_arm = false;
    let knee = s.p(KNIGHT_X + 0.14, 0.70);
    k.reach = Some(knee + (s.p(meet.0 + 0.012, meet.1) - knee) * reach);
    k.paint(painter);

    let mut pose = death_pose(t);
    pose.lean = 0.06 * reach;
    let figure = Figure { neck: s.p(DEATH_X, 0.40), unit: s.h * 0.22, half_shoulders: s.h * 0.125, hem: s.p(0.0, SEAT + 0.05).y }.posed(&pose);
    paint_torso(painter, figure, &pose);
    let size = s.h * 0.085;
    let right = figure.shoulder(&pose, true);
    // His lap and the fall of the robe, so that he sits on his stone.
    let lap = [(0.12, 0.62), (-0.10, 0.66), (-0.20, 0.72), (-0.19, 0.93), (-0.08, 0.93), (-0.08, 0.80), (0.14, 0.79)];
    let lap: Vec<Pos2> = lap.iter().map(|&(x, y)| s.p(DEATH_X + x, y)).collect();
    polygon(painter, &lap, Color32::from_rgb(9, 9, 11), Stroke::new(1.5, Color32::from_rgb(72, 72, 80)));
    paint_hanging_arm(painter, figure.unit, right, s.p(DEATH_X + 0.05, 0.69), 0.3, true, size);

    paint_table(painter, s);

    let shoulder = figure.shoulder(&pose, false);
    let lap = s.p(DEATH_X - 0.14, 0.70);
    let target = lap + (s.p(meet.0 - 0.012, meet.1) - lap) * reach;
    let wrist = target + (shoulder - target).normalized() * s.h * 0.065;
    let elbow = shoulder.lerp(wrist, 0.5) + Vec2::new(0.02, 0.09) * s.h;
    paint_posed_arm(painter, figure.unit, [shoulder, elbow, wrist], target, 0.2 + 0.5 * reach, 1.0, size);
    k.paint_right_arm(painter);
}

fn paint_dialogue(painter: &egui::Painter, rect: Rect, top: f32, cue: IntroCue, age: f32) {
    let fade_out = (cue.until - cue.at - age) / 0.3;
    let alpha = (age / 0.3).min(fade_out).clamp(0.0, 1.0);
    let shown: String = cue.text.chars().take((age * 30.0) as usize).collect();
    let (name, accent, x, align) = match cue.speaker {
        Speaker::Knight => ("KNIGHT", Color32::from_rgb(214, 196, 150), rect.left() + rect.width() * 0.07, Align2::LEFT_TOP),
        Speaker::Death => ("DEATH", Color32::from_rgb(196, 84, 90), rect.right() - rect.width() * 0.07, Align2::RIGHT_TOP),
    };
    let family = match cue.speaker {
        Speaker::Knight => crate::fonts::knight(),
        Speaker::Death => crate::fonts::death(),
    };
    let size = (rect.width() * 0.024).clamp(20.0, 30.0);
    painter.text(Pos2::new(x, top + 16.0), align, name, FontId::new(17.0, family.clone()), accent.gamma_multiply(alpha));
    // Lay out the whole line once so that right-aligned text does not slide.
    let ink = Color32::from_rgb(240, 236, 226).gamma_multiply(alpha);
    let width = painter.layout_no_wrap(cue.text.to_owned(), FontId::new(size, family.clone()), ink).size().x;
    let wrap = rect.width() * 0.86;
    let left = match cue.speaker {
        Speaker::Knight => x,
        Speaker::Death => x - width.min(wrap),
    };
    let galley = painter.layout(shown, FontId::new(size, family), ink, wrap);
    painter.galley(Pos2::new(left, top + 40.0), galley, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_play_in_exact_order() {
        assert_eq!(scene_at(0.0), 0);
        assert_eq!(scene_at(SCENE2), 1);
        assert_eq!(scene_at(SCENE3), 2);
        assert_eq!(scene_at(SCENE4), 3);
    }

    #[test]
    fn cues_follow_the_script_without_overlapping() {
        for pair in CUES.windows(2) {
            assert!(pair[0].until < pair[1].at);
        }
        let in_scene = |n| CUES.iter().filter(|c| scene_at(c.at) == n).count();
        assert_eq!([in_scene(0), in_scene(1), in_scene(2), in_scene(3)], [0, 5, 12, 1]);
        assert_eq!(cue_at(13.5).unwrap().text, "Who are you?");
        assert!(CUES.last().unwrap().at > SHAKE_END);
        assert!(CUES.last().unwrap().until < INTRO_END);
    }

    #[test]
    fn handshake_clasps_and_releases() {
        assert_eq!(shake_progress(SHAKE_START), 0.0);
        assert_eq!(shake_progress(CLASPED + 0.5), 1.0);
        assert_eq!(shake_progress(SHAKE_END), 0.0);
    }

    #[test]
    fn continuing_never_skips_the_handshake() {
        let mut intro = IntroState::default();
        let mut now = 0.0;
        for _ in 0..100 {
            let before = intro.elapsed(now);
            intro.advance(now);
            let after = intro.elapsed(now);
            assert!(!(before < SHAKE_START && after >= SHAKE_END), "{before} -> {after}");
            now += 0.5;
        }
        assert!(intro.elapsed(now) > SHAKE_END);
    }
}
