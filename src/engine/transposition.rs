//! Fixed-size transposition table with age-aware replacement.

use crate::board::Move;

pub const DEFAULT_HASH_MB: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Bound {
    None = 0,
    Exact = 1,
    Lower = 2,
    Upper = 3,
}

#[derive(Clone, Copy)]
pub struct TTEntry {
    pub key: u64,
    pub best: Move,
    pub score: i32,
    pub eval: i16,
    pub depth: i8,
    pub bound: Bound,
    age: u8,
}

const EMPTY: TTEntry = TTEntry {
    key: 0,
    best: Move::NULL,
    score: 0,
    eval: 0,
    depth: 0,
    bound: Bound::None,
    age: 0,
};

pub struct TranspositionTable {
    entries: Vec<TTEntry>,
    age: u8,
}

impl TranspositionTable {
    pub fn new() -> TranspositionTable {
        Self::with_megabytes(DEFAULT_HASH_MB)
    }

    pub fn with_megabytes(mb: usize) -> TranspositionTable {
        let count = (mb.max(1) << 20) / std::mem::size_of::<TTEntry>();
        TranspositionTable {
            entries: vec![EMPTY; count],
            age: 0,
        }
    }

    pub fn resize(&mut self, mb: usize) {
        *self = Self::with_megabytes(mb);
    }

    pub fn clear(&mut self) {
        self.entries.fill(EMPTY);
    }

    pub fn new_search(&mut self) {
        self.age = self.age.wrapping_add(1);
    }

    #[inline]
    fn index(&self, hash: u64) -> usize {
        // Multiply-shift maps the hash onto any table length.
        ((hash as u128 * self.entries.len() as u128) >> 64) as usize
    }

    #[inline]
    pub fn probe(&self, hash: u64) -> Option<TTEntry> {
        let e = self.entries[self.index(hash)];
        (e.bound != Bound::None && e.key == hash).then_some(e)
    }

    pub fn store(&mut self, hash: u64, best: Move, score: i32, eval: i32, depth: i32, bound: Bound) {
        let age = self.age;
        let idx = self.index(hash);
        let e = &mut self.entries[idx];
        let same = e.key == hash;
        if same && bound != Bound::Exact && e.age == age && depth + 4 <= e.depth as i32 {
            return;
        }
        // Keep the old move when this search found none.
        let best = if best.is_null() && same { e.best } else { best };
        *e = TTEntry {
            key: hash,
            best,
            score,
            eval: eval.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
            depth: depth.clamp(0, i8::MAX as i32) as i8,
            bound,
            age,
        };
    }

    /// Permille of the table written during the current search.
    pub fn hash_full(&self) -> usize {
        self.entries
            .iter()
            .take(1000)
            .filter(|e| e.bound != Bound::None && e.age == self.age)
            .count()
    }
}

impl Default for TranspositionTable {
    fn default() -> Self {
        Self::new()
    }
}
