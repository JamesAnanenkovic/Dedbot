//! Turns a legal move the engine has already made into a sequence of
//! "pick up, carry, put down" steps for Death's hands. It only reads the
//! positions before and after; it never decides anything about the game.

use eframe::egui::{Pos2, Vec2};

use crate::art::ease;
use dedbot::board::{code_kind, Move, PieceType};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Square(u8),
    /// Beside the board, where captured and spare pieces live.
    Aside,
}

#[derive(Clone, Copy, Debug)]
struct Carry {
    piece: u8,
    from: Spot,
    to: Spot,
}

// Fractions of one step.
const REACHED: f32 = 0.28;
const GRIPPED: f32 = 0.38;
const PLACED: f32 = 0.74;
const RELEASED: f32 = 0.84;

#[derive(Clone, Debug)]
pub struct Choreography {
    before: [u8; 64],
    steps: Vec<Carry>,
    pub right_hand: bool,
    start: f32,
    step_time: f32,
}

pub struct Frame {
    /// Where the moving hand's fingers are, and how closed they are.
    pub hand: Pos2,
    pub grip: f32,
    pub carried: Option<(u8, Pos2)>,
    /// Pieces standing on the board right now.
    pub board: [u8; 64],
}

impl Choreography {
    pub fn new(before: &[u8; 64], after: &[u8; 64], mv: Move, right_hand: bool, start: f32) -> Self {
        let mover = before[mv.from as usize];
        let placed = after[mv.to as usize];
        let file = |sq: u8| sq & 7;
        let mut steps = Vec::new();

        let captured = if before[mv.to as usize] != 0 {
            Some(mv.to)
        } else if code_kind(mover) == PieceType::Pawn && file(mv.from) != file(mv.to) {
            Some((mv.from & 56) | file(mv.to))
        } else {
            None
        };
        if let Some(sq) = captured {
            steps.push(Carry { piece: before[sq as usize], from: Spot::Square(sq), to: Spot::Aside });
        }
        steps.push(Carry { piece: mover, from: Spot::Square(mv.from), to: Spot::Square(mv.to) });
        if code_kind(mover) == PieceType::King && file(mv.from).abs_diff(file(mv.to)) == 2 {
            let (from, to) = if file(mv.to) == 6 { (7, 5) } else { (0, 3) };
            let rank = mv.to & 56;
            steps.push(Carry {
                piece: before[(rank | from) as usize],
                from: Spot::Square(rank | from),
                to: Spot::Square(rank | to),
            });
        }
        if placed != mover {
            steps.push(Carry { piece: mover, from: Spot::Square(mv.to), to: Spot::Aside });
            steps.push(Carry { piece: placed, from: Spot::Aside, to: Spot::Square(mv.to) });
        }
        let step_time = if steps.len() == 1 { 1.35 } else { 1.05 };
        Self { before: *before, steps, right_hand, start, step_time }
    }

    pub fn duration(&self) -> f32 {
        self.step_time * self.steps.len() as f32
    }

    pub fn finished(&self, now: f32) -> bool {
        now - self.start >= self.duration()
    }

    pub fn frame(&self, now: f32, rest: Pos2, lift: f32, place: impl Fn(Spot) -> Pos2) -> Frame {
        let elapsed = (now - self.start).clamp(0.0, self.duration());
        let index = ((elapsed / self.step_time) as usize).min(self.steps.len() - 1);
        let p = (elapsed / self.step_time - index as f32).clamp(0.0, 1.0);

        let mut board = self.before;
        for (i, step) in self.steps.iter().enumerate() {
            if i < index || (i == index && p >= GRIPPED) {
                if let Spot::Square(sq) = step.from {
                    board[sq as usize] = 0;
                }
            }
            if i < index || (i == index && p >= PLACED) {
                if let Spot::Square(sq) = step.to {
                    board[sq as usize] = step.piece;
                }
            }
        }

        let step = self.steps[index];
        let (from, to) = (place(step.from), place(step.to));
        let previous = if index == 0 { rest } else { place(self.steps[index - 1].to) };
        let arc = |k: f32| Vec2::new(0.0, -lift * (k * std::f32::consts::PI).sin());
        let (hand, grip, carried) = if p < REACHED {
            let k = p / REACHED;
            (previous + (from - previous) * ease(k) + arc(k), 0.0, None)
        } else if p < GRIPPED {
            (from, (p - REACHED) / (GRIPPED - REACHED), None)
        } else if p < PLACED {
            let k = (p - GRIPPED) / (PLACED - GRIPPED);
            let pos = from + (to - from) * ease(k) + arc(k);
            (pos, 1.0, Some((step.piece, pos)))
        } else if p < RELEASED {
            (to, 1.0 - (p - PLACED) / (RELEASED - PLACED), None)
        } else if index + 1 == self.steps.len() {
            let k = (p - RELEASED) / (1.0 - RELEASED);
            (to + (rest - to) * ease(k), 0.0, None)
        } else {
            (to, 0.0, None)
        };
        Frame { hand, grip, carried, board }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dedbot::board::fen::parse_fen;
    use dedbot::board::movegen::generate_legal;

    fn place(spot: Spot) -> Pos2 {
        match spot {
            Spot::Square(sq) => Pos2::new((sq & 7) as f32 * 10.0, (sq >> 3) as f32 * 10.0),
            Spot::Aside => Pos2::new(200.0, 0.0),
        }
    }

    /// Every legal move in positions with castling, en passant, captures and
    /// promotions must end on the engine's board and hold what it carries.
    #[test]
    fn hands_follow_every_kind_of_legal_move() {
        for fen in [
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "rnbqkbnr/ppp1p1pp/8/3pPp2/8/8/PPPP1PPP/RNBQKBNR w KQkq f6 0 3",
            "1n2k3/P7/8/8/8/8/7p/4K1N1 w - - 0 1",
            "1n2k3/P7/8/8/8/8/7p/4K1N1 b - - 0 1",
        ] {
            let mut position = parse_fen(fen).unwrap();
            for mv in generate_legal(&mut position) {
                let before = position.board;
                let mut after = position.clone();
                after.make_move(mv);
                let anim = Choreography::new(&before, &after.board, mv, true, 0.0);
                let rest = Pos2::new(-50.0, -50.0);
                let end = anim.frame(anim.duration(), rest, 5.0, place);
                assert_eq!(end.board, after.board, "{fen} {mv:?}");
                assert_eq!(anim.frame(0.0, rest, 5.0, place).board, before);
                let mut t = 0.0;
                while t < anim.duration() {
                    let frame = anim.frame(t, rest, 5.0, place);
                    if let Some((_, pos)) = frame.carried {
                        assert_eq!(pos, frame.hand, "piece left the hand");
                        assert_eq!(frame.grip, 1.0);
                    }
                    t += 0.02;
                }
            }
        }
    }

    #[test]
    fn a_capture_removes_the_victim_before_the_mover_leaves() {
        let mut position = parse_fen("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1").unwrap();
        let mv = generate_legal(&mut position).into_iter().find(|m| m.to == 35 && m.from == 28).unwrap();
        let before = position.board;
        position.make_move(mv);
        let anim = Choreography::new(&before, &position.board, mv, true, 0.0);
        let mid = anim.frame(anim.duration() * 0.5, Pos2::ZERO, 5.0, place);
        assert_eq!(mid.board[35], 0);
        assert_eq!(mid.board[28], before[28]);
    }
}
