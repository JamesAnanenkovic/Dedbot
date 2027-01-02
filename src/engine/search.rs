//! Iterative-deepening principal variation search with the usual selective
//! techniques: transposition table, quiescence, null move, reverse futility,
//! late move reductions and pruning, singular extensions and history-based
//! move ordering.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::board::movegen::{generate_legal, generate_pseudo};
use crate::board::position::Position;
use crate::board::{code_kind, Color, Move, PieceType, FLAG_EP};
use crate::engine::nnue::Nnue;
use crate::engine::see::see_ge;
use crate::engine::time::SearchLimits;
use crate::engine::transposition::{Bound, TranspositionTable};

pub const INF: i32 = 1_000_000;
/// Mate scores are `MATE - ply_to_mate`.
pub const MATE: i32 = 300_000;
pub const MAX_PLY: usize = 128;
pub const MAX_MATE_PLY: i32 = MAX_PLY as i32;
const MATE_BOUND: i32 = MATE - MAX_MATE_PLY;

const PIECE_TO: usize = 12 * 64;
const CORRECTION_SIZE: usize = 16384;
const HISTORY_MAX: i32 = 16384;

#[inline]
fn is_mate_score(score: i32) -> bool {
    score.abs() >= MATE_BOUND
}

/// Convert a node-relative mate score into the ply-independent form stored in
/// the transposition table, and back again.
#[inline]
fn score_to_tt(score: i32, ply: usize) -> i32 {
    if score >= MATE_BOUND {
        score + ply as i32
    } else if score <= -MATE_BOUND {
        score - ply as i32
    } else {
        score
    }
}

#[inline]
fn score_from_tt(score: i32, ply: usize) -> i32 {
    if score >= MATE_BOUND {
        score - ply as i32
    } else if score <= -MATE_BOUND {
        score + ply as i32
    } else {
        score
    }
}

#[inline]
fn mover_king_is_safe(pos: &Position, us: Color) -> bool {
    !pos.is_square_attacked(pos.king_square(us), pos.side)
}

#[inline]
fn has_non_pawn_material(pos: &Position, color: Color) -> bool {
    let c = &pos.pieces[color.index()];
    c[PieceType::Knight.index()]
        | c[PieceType::Bishop.index()]
        | c[PieceType::Rook.index()]
        | c[PieceType::Queen.index()]
        != 0
}

#[inline]
fn is_capture(pos: &Position, mv: Move) -> bool {
    pos.board[mv.to as usize] != 0 || mv.flag == FLAG_EP
}

/// Index of "this piece arrives on that square".
#[inline]
fn piece_to(pos: &Position, mv: Move) -> usize {
    (pos.board[mv.from as usize] as usize - 1) * 64 + mv.to as usize
}

/// Nudge a history value towards `bonus`, saturating smoothly.
#[inline]
fn gravity(entry: &mut i16, bonus: i32) {
    let v = *entry as i32;
    *entry = (v + bonus - v * bonus.abs() / HISTORY_MAX) as i16;
}

#[derive(Clone, Debug)]
pub struct SearchInfo {
    pub depth: i32,
    pub score: i32,
    pub nodes: u64,
    pub elapsed: Duration,
    pub best: Option<Move>,
    pub pv: Vec<Move>,
}

#[derive(Clone, Copy, Debug)]
pub struct SearchResult {
    pub best_move: Option<Move>,
    pub score: i32,
    pub depth: i32,
    pub nodes: u64,
    pub time_ms: u128,
}

#[derive(Clone, Copy)]
struct Ply {
    static_eval: i32,
    /// `piece_to` of the move being searched from this ply; None after a null.
    played: Option<usize>,
    excluded: Move,
    killers: [Move; 2],
}

const EMPTY_PLY: Ply = Ply {
    static_eval: 0,
    played: None,
    excluded: Move::NULL,
    killers: [Move::NULL; 2],
};

/// What the search has learnt about which moves tend to be good.
struct Histories {
    /// Quiet moves by side, from and to.
    quiet: Vec<i16>,
    /// Captures by moving piece, target square and victim.
    capture: Vec<i16>,
    /// Quiet moves following an earlier move.
    continuation: Vec<i16>,
    /// How far static evaluation was off, by side and pawn structure.
    correction: Vec<i32>,
}

impl Histories {
    fn new() -> Self {
        Self {
            quiet: vec![0; 2 * 64 * 64],
            capture: vec![0; PIECE_TO * 7],
            continuation: vec![0; PIECE_TO * PIECE_TO],
            correction: vec![0; 2 * CORRECTION_SIZE],
        }
    }
}

pub struct Searcher {
    pub tt: TranspositionTable,
    pub nodes: u64,
    pub stop: Arc<AtomicBool>,
    pub deadline: Option<Instant>,
    pub stopped: bool,
    pub bum_mode: bool,
    node_limit: u64,
    nnue: Nnue,
    histories: Histories,
    stack: Vec<Ply>,
    pv: Vec<Vec<Move>>,
    reductions: Vec<i32>,
    rng: u64,
}

impl Searcher {
    pub fn new() -> Searcher {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x1234_5678_9ABC_DEF0)
            | 1;

        let reductions = (0..64 * 64)
            .map(|i| {
                let (depth, moves) = ((i / 64).max(1) as f64, (i % 64).max(1) as f64);
                (0.8 + depth.ln() * moves.ln() / 2.3) as i32
            })
            .collect();

        Searcher {
            tt: TranspositionTable::new(),
            nodes: 0,
            stop: Arc::new(AtomicBool::new(false)),
            deadline: None,
            stopped: false,
            bum_mode: false,
            node_limit: u64::MAX,
            nnue: Nnue::new(),
            histories: Histories::new(),
            stack: vec![EMPTY_PLY; MAX_PLY + 4],
            pv: vec![Vec::new(); MAX_PLY + 4],
            reductions,
            rng: seed,
        }
    }

    /// Forget everything learnt from earlier positions.
    pub fn clear(&mut self) {
        self.tt.clear();
        self.histories = Histories::new();
    }

    pub fn search<F>(&mut self, pos: &mut Position, limits: &SearchLimits, mut on_info: F) -> SearchResult
    where
        F: FnMut(&SearchInfo),
    {
        self.nodes = 0;
        self.stopped = false;
        let start = Instant::now();
        self.deadline = limits.compute_deadline(pos.side, start);
        let soft = limits.soft_budget(pos.side);
        self.node_limit = limits.nodes.unwrap_or(u64::MAX);
        self.stack.fill(EMPTY_PLY);
        self.tt.new_search();

        let mut best_move: Option<Move> = None;
        let mut best_score = 0;
        let mut completed_depth = 0;
        let mut stability = 0;

        for depth in 1..=limits.max_depth() as i32 {
            let mut delta = 15;
            let (mut alpha, mut beta) = if depth >= 5 {
                (best_score - delta, best_score + delta)
            } else {
                (-INF, INF)
            };

            let score = loop {
                let score = self.negamax(pos, depth, alpha, beta, 0, false);
                if self.stopped {
                    break score;
                }
                if score <= alpha {
                    beta = (alpha + beta) / 2;
                    alpha = (score - delta).max(-INF);
                } else if score >= beta {
                    beta = (score + delta).min(INF);
                } else {
                    break score;
                }
                delta += delta / 2;
            };

            // A stopped iteration still counts if it finished a move that
            // beat the window: that move is better than the previous one.
            let line = &self.pv[0];
            if self.stopped {
                if best_move.is_none() {
                    best_move = line.first().copied();
                }
                break;
            }

            let mv = line.first().copied();
            stability = if mv == best_move { stability + 1 } else { 0 };
            best_move = mv.or(best_move);
            best_score = score;
            completed_depth = depth;

            on_info(&SearchInfo {
                depth,
                score,
                nodes: self.nodes,
                elapsed: start.elapsed(),
                best: best_move,
                pv: self.pv[0].clone(),
            });

            // Stop early on a forced mate.
            if is_mate_score(score) && depth >= 8 && !limits.infinite && limits.depth.is_none() {
                break;
            }
            // Think less when the best move has settled.
            if let Some(soft) = soft {
                let scale = 1.4 - 0.1 * stability.min(7) as f64;
                if start.elapsed().as_secs_f64() * 1000.0 >= soft as f64 * scale {
                    break;
                }
            }
            if self.time_up() {
                break;
            }
        }

        // UCI: an infinite search must not answer before it is told to stop,
        // even when there is nothing left to search.
        while limits.infinite && !self.stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
        }

        if best_move.is_none() {
            best_move = generate_legal(pos).first().copied();
        }

        if self.bum_mode {
            if let Some(m) = self.maybe_bum(pos) {
                best_move = Some(m);
            }
        }

        SearchResult {
            best_move,
            score: best_score,
            depth: completed_depth,
            nodes: self.nodes,
            time_ms: start.elapsed().as_millis(),
        }
    }

    fn time_up(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
            || self.nodes >= self.node_limit
            || self.deadline.is_some_and(|dl| Instant::now() >= dl)
    }

    fn should_stop(&mut self) -> bool {
        if !self.stopped
            && (self.nodes >= self.node_limit || (self.nodes & 1023 == 0 && self.time_up()))
        {
            self.stopped = true;
        }
        self.stopped
    }

    fn correction_index(pos: &Position) -> usize {
        pos.side.index() * CORRECTION_SIZE + pos.pawn_hash as usize % CORRECTION_SIZE
    }

    fn corrected(&self, pos: &Position, raw: i32) -> i32 {
        let correction = self.histories.correction[Self::correction_index(pos)] / 256;
        (raw + correction).clamp(-MATE_BOUND + 1, MATE_BOUND - 1)
    }

    /// Continuation-history rows for the moves one and two plies back.
    fn previous(&self, ply: usize) -> [Option<usize>; 2] {
        [1, 2].map(|back| ply.checked_sub(back).and_then(|p| self.stack[p].played))
    }

    fn quiet_history(&self, pos: &Position, mv: Move, previous: [Option<usize>; 2]) -> i32 {
        let h = &self.histories;
        let to = piece_to(pos, mv);
        let mut score = h.quiet[pos.side.index() * 4096 + mv.from as usize * 64 + mv.to as usize] as i32;
        for prev in previous.into_iter().flatten() {
            score += h.continuation[prev * PIECE_TO + to] as i32;
        }
        score
    }

    fn capture_index(pos: &Position, mv: Move) -> usize {
        let victim = match pos.board[mv.to as usize] {
            0 => 0,
            code => code_kind(code).index() + 1,
        };
        piece_to(pos, mv) * 7 + victim
    }

    fn score_moves(&self, pos: &Position, moves: &[Move], tt_move: Move, ply: usize) -> Vec<(i32, Move)> {
        const VICTIM: [i32; 6] = [100, 320, 330, 500, 950, 0];
        let previous = self.previous(ply);
        let killers = self.stack[ply].killers;
        moves
            .iter()
            .map(|&mv| {
                let score = if mv == tt_move {
                    i32::MAX
                } else if is_capture(pos, mv) || mv.promo != 0 {
                    let victim = match pos.board[mv.to as usize] {
                        0 if mv.flag == FLAG_EP => 100,
                        0 => 0,
                        code => VICTIM[code_kind(code).index()],
                    };
                    let promo = if mv.promo == 4 { 900 } else { 0 };
                    let order = (victim + promo) * 16 + self.histories.capture[Self::capture_index(pos, mv)] as i32 / 8;
                    // Losing captures and under-promotions go after the quiets.
                    if (mv.promo == 0 || mv.promo == 4) && see_ge(pos, mv, -order / 64) {
                        1_000_000 + order
                    } else {
                        -1_000_000 + order
                    }
                } else if mv == killers[0] {
                    900_000
                } else if mv == killers[1] {
                    800_000
                } else {
                    self.quiet_history(pos, mv, previous)
                };
                (score, mv)
            })
            .collect()
    }

    fn update_quiet(&mut self, pos: &Position, mv: Move, ply: usize, bonus: i32) {
        let previous = self.previous(ply);
        let to = piece_to(pos, mv);
        let h = &mut self.histories;
        gravity(&mut h.quiet[pos.side.index() * 4096 + mv.from as usize * 64 + mv.to as usize], bonus);
        for prev in previous.into_iter().flatten() {
            gravity(&mut h.continuation[prev * PIECE_TO + to], bonus);
        }
    }

    fn negamax(
        &mut self,
        pos: &mut Position,
        mut depth: i32,
        mut alpha: i32,
        mut beta: i32,
        ply: usize,
        cut_node: bool,
    ) -> i32 {
        self.pv[ply].clear();
        let root = ply == 0;
        let pv_node = beta - alpha > 1;

        if depth <= 0 {
            return self.quiescence(pos, alpha, beta, ply);
        }
        if self.should_stop() {
            return 0;
        }
        self.nodes += 1;

        let in_check = pos.in_check(pos.side);
        if !root {
            if pos.halfmove >= 100 || pos.is_repetition() || pos.insufficient_material() {
                return 0;
            }
            if ply >= MAX_PLY - 1 {
                return if in_check { 0 } else { self.nnue.evaluate(pos) };
            }
            // No line from here can beat a shorter mate already found.
            alpha = alpha.max(-MATE + ply as i32);
            beta = beta.min(MATE - ply as i32 - 1);
            if alpha >= beta {
                return alpha;
            }
        }

        let excluded = self.stack[ply].excluded;
        let entry = if excluded.is_null() { self.tt.probe(pos.hash) } else { None };
        let tt_move = entry.map_or(Move::NULL, |e| e.best);
        let tt_score = entry.map(|e| score_from_tt(e.score, ply));
        if let (Some(e), Some(score)) = (entry, tt_score) {
            if !pv_node && e.depth as i32 >= depth && pos.halfmove < 90 {
                let cutoff = match e.bound {
                    Bound::Exact => true,
                    Bound::Lower => score >= beta,
                    Bound::Upper => score <= alpha,
                    Bound::None => false,
                };
                if cutoff {
                    return score;
                }
            }
        }

        // Static evaluation, corrected by experience and by the table.
        let raw_eval = match entry {
            _ if in_check => 0,
            Some(e) => e.eval as i32,
            None => self.nnue.evaluate(pos),
        };
        let static_eval = if in_check { -INF } else { self.corrected(pos, raw_eval) };
        let mut eval = static_eval;
        if let (Some(e), Some(score)) = (entry, tt_score) {
            let tighter = match e.bound {
                Bound::Exact => true,
                Bound::Lower => score > eval,
                Bound::Upper => score < eval,
                Bound::None => false,
            };
            if !in_check && tighter && !is_mate_score(score) {
                eval = score;
            }
        }
        self.stack[ply].static_eval = static_eval;
        self.stack[ply + 2].killers = [Move::NULL; 2];
        let improving = !in_check && ply >= 2 && static_eval > self.stack[ply - 2].static_eval;

        if !pv_node && !in_check && excluded.is_null() && !is_mate_score(beta) {
            // Reverse futility: so far ahead that a shallow search won't matter.
            if depth <= 8 && eval - 75 * (depth - improving as i32) >= beta {
                return eval;
            }
            // Razoring: so far behind that only captures could help.
            if depth <= 3 && eval + 200 * depth <= alpha {
                let score = self.quiescence(pos, alpha, beta, ply);
                if score <= alpha {
                    return score;
                }
            }
            // Null move: if passing still fails high, so will a real move.
            if depth >= 3
                && eval >= beta
                && static_eval >= beta - 20 * depth + 100
                && ply > 0
                && self.stack[ply - 1].played.is_some()
                && has_non_pawn_material(pos, pos.side)
            {
                let reduction = 3 + depth / 3 + ((eval - beta) / 200).min(3);
                self.stack[ply].played = None;
                let undo = pos.make_null();
                let score = -self.negamax(pos, depth - reduction, -beta, -beta + 1, ply + 1, !cut_node);
                pos.unmake_null(undo);
                if self.stopped {
                    return 0;
                }
                if score >= beta {
                    return if is_mate_score(score) { beta } else { score };
                }
            }
        }

        // Without a table move this node is cheap to revisit later.
        if depth >= 4 && tt_move.is_null() && (pv_node || cut_node) {
            depth -= 1;
        }

        let us = pos.side;
        let mut moves = Vec::with_capacity(64);
        generate_pseudo(pos, &mut moves);
        let mut scored = self.score_moves(pos, &moves, tt_move, ply);

        let mut best_score = -INF;
        let mut best_move = Move::NULL;
        let original_alpha = alpha;
        let mut searched = 0i32;
        let mut quiets: Vec<Move> = Vec::new();
        let mut captures: Vec<Move> = Vec::new();

        for i in 0..scored.len() {
            // Selection sort: a cutoff usually comes before the list is needed.
            let mut top = i;
            for j in i + 1..scored.len() {
                if scored[j].0 > scored[top].0 {
                    top = j;
                }
            }
            scored.swap(i, top);
            let (order, mv) = scored[i];
            if mv == excluded {
                continue;
            }

            let capture = is_capture(pos, mv);
            let quiet = !capture && mv.promo == 0;
            let history = if quiet {
                self.quiet_history(pos, mv, self.previous(ply))
            } else {
                0
            };

            if !root && best_score > -MATE_BOUND && has_non_pawn_material(pos, us) {
                let lmr_depth = (depth - self.reduction(depth, searched)).max(0);
                if quiet {
                    // Late quiet moves rarely matter at low depth.
                    if depth <= 8 && searched >= (3 + depth * depth) / (2 - improving as i32) {
                        continue;
                    }
                    if !in_check && lmr_depth <= 7 && static_eval + 120 + 90 * lmr_depth <= alpha && order < 800_000 {
                        continue;
                    }
                    if depth <= 5 && history < -3500 * depth {
                        continue;
                    }
                }
                let margin = if quiet { -25 * lmr_depth * lmr_depth } else { -100 * depth };
                if depth <= 8 && order < 1_000_000 && !see_ge(pos, mv, margin) {
                    continue;
                }
            }

            // Singular extension: look deeper when one move stands alone.
            let mut extension = 0;
            if !root && depth >= 7 && mv == tt_move && excluded.is_null() && ply < 2 * depth.max(8) as usize {
                if let (Some(e), Some(score)) = (entry, tt_score) {
                    if e.depth as i32 >= depth - 3
                        && matches!(e.bound, Bound::Lower | Bound::Exact)
                        && !is_mate_score(score)
                    {
                        let target = score - 2 * depth;
                        self.stack[ply].excluded = mv;
                        let value = self.negamax(pos, (depth - 1) / 2, target - 1, target, ply, cut_node);
                        self.stack[ply].excluded = Move::NULL;
                        self.pv[ply].clear();
                        if value < target {
                            extension = 1 + (!pv_node && value < target - 20) as i32;
                        } else if target >= beta {
                            // Several moves beat beta: no need to search on.
                            return target;
                        } else if score >= beta {
                            extension = -2;
                        } else if cut_node {
                            extension = -1;
                        }
                    }
                }
            }

            let moved = piece_to(pos, mv);
            let undo = pos.make_move(mv);
            if !mover_king_is_safe(pos, us) {
                pos.unmake_move(mv, undo);
                continue;
            }
            self.stack[ply].played = Some(moved);
            searched += 1;

            let gives_check = pos.in_check(pos.side);
            if extension == 0 && gives_check && ply < 2 * depth.max(8) as usize {
                extension = 1;
            }
            let new_depth = depth - 1 + extension;

            let mut score = -INF;
            let full_window = pv_node && searched == 1;
            if !full_window {
                let mut reduction = 0;
                if depth >= 3 && searched > 1 + root as i32 {
                    reduction = self.reduction(depth, searched);
                    if quiet {
                        reduction -= history / 8192;
                    } else {
                        reduction /= 2;
                    }
                    reduction += cut_node as i32 + !improving as i32;
                    reduction -= pv_node as i32 + gives_check as i32 + (order >= 800_000 && quiet) as i32;
                    reduction = reduction.clamp(0, (new_depth - 1).max(0));
                }
                score = -self.negamax(pos, new_depth - reduction, -alpha - 1, -alpha, ply + 1, true);
                if score > alpha && reduction > 0 {
                    score = -self.negamax(pos, new_depth, -alpha - 1, -alpha, ply + 1, !cut_node);
                }
            }
            if pv_node && (full_window || (score > alpha && (root || score < beta))) {
                score = -self.negamax(pos, new_depth, -beta, -alpha, ply + 1, false);
            }
            pos.unmake_move(mv, undo);

            if self.stopped {
                return 0;
            }

            if score > best_score {
                best_score = score;
                if score > alpha {
                    best_move = mv;
                    alpha = score;
                    if pv_node {
                        let (here, below) = self.pv.split_at_mut(ply + 1);
                        here[ply].clear();
                        here[ply].push(mv);
                        here[ply].extend_from_slice(&below[0]);
                    }
                    if alpha >= beta {
                        break;
                    }
                }
            }
            if quiet {
                quiets.push(mv);
            } else if capture {
                captures.push(mv);
            }
        }

        if searched == 0 {
            return if !excluded.is_null() {
                alpha
            } else if in_check {
                -MATE + ply as i32
            } else {
                0
            };
        }

        if best_score >= beta {
            let bonus = (150 * depth - 100).min(1600);
            if !is_capture(pos, best_move) && best_move.promo == 0 {
                let killers = &mut self.stack[ply].killers;
                if killers[0] != best_move {
                    killers[1] = killers[0];
                    killers[0] = best_move;
                }
                self.update_quiet(pos, best_move, ply, bonus);
                for &mv in quiets.iter().filter(|&&m| m != best_move) {
                    self.update_quiet(pos, mv, ply, -bonus);
                }
            } else if is_capture(pos, best_move) {
                gravity(&mut self.histories.capture[Self::capture_index(pos, best_move)], bonus);
            }
            for &mv in captures.iter().filter(|&&m| m != best_move) {
                gravity(&mut self.histories.capture[Self::capture_index(pos, mv)], -bonus);
            }
        }

        if excluded.is_null() {
            let bound = if best_score >= beta {
                Bound::Lower
            } else if best_score > original_alpha {
                Bound::Exact
            } else {
                Bound::Upper
            };
            // Learn how wrong the static evaluation was for this structure.
            if !in_check
                && (best_move.is_null() || (!is_capture(pos, best_move) && best_move.promo == 0))
                && !(bound == Bound::Lower && best_score <= static_eval)
                && !(bound == Bound::Upper && best_score >= static_eval)
                && !is_mate_score(best_score)
            {
                let weight = (depth + 1).min(16);
                let target = (best_score - raw_eval).clamp(-400, 400) * 256;
                let slot = &mut self.histories.correction[Self::correction_index(pos)];
                *slot = ((*slot * (256 - weight) + target * weight) / 256).clamp(-96 * 256, 96 * 256);
            }
            self.tt.store(pos.hash, best_move, score_to_tt(best_score, ply), raw_eval, depth, bound);
        }

        best_score
    }

    #[inline]
    fn reduction(&self, depth: i32, moves: i32) -> i32 {
        self.reductions[depth.min(63) as usize * 64 + moves.clamp(0, 63) as usize]
    }

    /// Resolve captures so that the evaluation is only applied to quiet
    /// positions.
    fn quiescence(&mut self, pos: &mut Position, mut alpha: i32, beta: i32, ply: usize) -> i32 {
        self.pv[ply].clear();

        if self.should_stop() {
            return 0;
        }
        self.nodes += 1;

        if pos.halfmove >= 100 || pos.is_repetition() || pos.insufficient_material() {
            return 0;
        }
        let in_check = pos.in_check(pos.side);
        if ply >= MAX_PLY - 1 {
            return if in_check { 0 } else { self.nnue.evaluate(pos) };
        }

        let pv_node = beta - alpha > 1;
        let entry = self.tt.probe(pos.hash);
        if let Some(e) = entry {
            let score = score_from_tt(e.score, ply);
            let cutoff = match e.bound {
                Bound::Exact => true,
                Bound::Lower => score >= beta,
                Bound::Upper => score <= alpha,
                Bound::None => false,
            };
            if !pv_node && cutoff {
                return score;
            }
        }

        let raw_eval = match entry {
            _ if in_check => 0,
            Some(e) => e.eval as i32,
            None => self.nnue.evaluate(pos),
        };
        let stand_pat = if in_check { -INF } else { self.corrected(pos, raw_eval) };
        let mut best = stand_pat;
        if best >= beta {
            return best;
        }
        alpha = alpha.max(best);

        let mut moves = Vec::with_capacity(64);
        generate_pseudo(pos, &mut moves);
        if !in_check {
            moves.retain(|&m| is_capture(pos, m) || m.promo == 4);
        }
        let tt_move = entry.map_or(Move::NULL, |e| e.best);
        let mut scored = self.score_moves(pos, &moves, tt_move, ply);

        let us = pos.side;
        let mut best_move = Move::NULL;
        let mut searched = 0;

        for i in 0..scored.len() {
            let mut top = i;
            for j in i + 1..scored.len() {
                if scored[j].0 > scored[top].0 {
                    top = j;
                }
            }
            scored.swap(i, top);
            let mv = scored[i].1;

            if best > -MATE_BOUND {
                // Only exchanges that do not lose material, and that could
                // plausibly lift us back to alpha.
                if !see_ge(pos, mv, 0) {
                    continue;
                }
                if !in_check && mv.promo == 0 && stand_pat + 150 <= alpha && !see_ge(pos, mv, 1) {
                    continue;
                }
            }

            let moved = piece_to(pos, mv);
            let undo = pos.make_move(mv);
            if !mover_king_is_safe(pos, us) {
                pos.unmake_move(mv, undo);
                continue;
            }
            self.stack[ply].played = Some(moved);
            searched += 1;
            let score = -self.quiescence(pos, -beta, -alpha, ply + 1);
            pos.unmake_move(mv, undo);

            if self.stopped {
                return 0;
            }
            if score > best {
                best = score;
                if score > alpha {
                    best_move = mv;
                    alpha = score;
                    if pv_node {
                        let (here, below) = self.pv.split_at_mut(ply + 1);
                        here[ply].clear();
                        here[ply].push(mv);
                        here[ply].extend_from_slice(&below[0]);
                    }
                    if alpha >= beta {
                        break;
                    }
                }
            }
        }

        if in_check && searched == 0 {
            return -MATE + ply as i32;
        }

        let bound = if best >= beta { Bound::Lower } else { Bound::Upper };
        self.tt.store(pos.hash, best_move, score_to_tt(best, ply), raw_eval, 0, bound);
        best
    }

    fn next_random(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn maybe_bum(&mut self, pos: &mut Position) -> Option<Move> {
        let r = self.next_random();
        if r % 100 < 30 {
            let moves = generate_legal(pos);
            if !moves.is_empty() {
                let idx = (self.next_random() as usize) % moves.len();
                return Some(moves[idx]);
            }
        }
        None
    }
}

impl Default for Searcher {
    fn default() -> Self {
        Self::new()
    }
}

/// Material-only helper kept for callers that want a quick static score.
pub fn static_score(pos: &Position) -> i32 {
    let mut score = 0;
    for (c, pieces) in pos.pieces.iter().enumerate() {
        for (k, &bb) in pieces.iter().enumerate() {
            if k == PieceType::King.index() {
                continue;
            }
            let sign = if c == 0 { 1 } else { -1 };
            score += bb.count_ones() as i32 * crate::engine::evaluation::PIECE_VALUE[k] * sign;
        }
    }
    if pos.side == Color::Black {
        -score
    } else {
        score
    }
}
