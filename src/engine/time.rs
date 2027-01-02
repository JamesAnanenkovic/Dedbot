//! UCI clock parsing helpers and time allocation.

use std::time::{Duration, Instant};

use crate::board::Color;

#[derive(Default, Clone, Debug)]
pub struct SearchLimits {
    pub depth: Option<u32>,
    pub movetime: Option<u64>,
    pub wtime: Option<u64>,
    pub btime: Option<u64>,
    pub winc: Option<u64>,
    pub binc: Option<u64>,
    pub movestogo: Option<u64>,
    pub infinite: bool,
    pub nodes: Option<u64>,
}

impl SearchLimits {
    /// Upper bound on iterative-deepening depth. Never unbounded: `go` with no
    /// arguments falls back to a fixed depth.
    pub fn max_depth(&self) -> u32 {
        if let Some(d) = self.depth {
            return d.clamp(1, 64);
        }
        if self.infinite {
            return 64;
        }
        if self.movetime.is_some() || self.nodes.is_some() || self.wtime.is_some() || self.btime.is_some() {
            return 64;
        }
        6
    }

    pub fn compute_deadline(&self, side: Color, now: Instant) -> Option<Instant> {
        if let Some(ms) = self.movetime {
            let budget = ms.saturating_sub((ms / 50).max(1));
            return Some(now + Duration::from_millis(budget.max(1)));
        }

        if self.infinite {
            return None;
        }

        let time = match side {
            Color::White => self.wtime,
            Color::Black => self.btime,
        };

        let time = time?;

        // Hard limit: never exceeded, whatever the search is doing.
        let soft = self.soft_budget(side)?;
        let reserve = (time / 20).max(30);
        let cap = time.saturating_sub(reserve).max(1);
        Some(now + Duration::from_millis((soft * 3).clamp(1, cap)))
    }

    /// The time a move should normally take; no new iteration starts beyond it.
    pub fn soft_budget(&self, side: Color) -> Option<u64> {
        if self.infinite || self.movetime.is_some() {
            return None;
        }
        let (time, inc) = match side {
            Color::White => (self.wtime?, self.winc.unwrap_or(0)),
            Color::Black => (self.btime?, self.binc.unwrap_or(0)),
        };
        let moves_to_go = self.movestogo.unwrap_or(22).max(1);
        Some((time / moves_to_go + (inc * 3) / 4).clamp(1, (time * 2 / 3).max(1)))
    }
}
