//! Pre-computed leaper attacks and on-the-fly sliding attacks.

use super::{Bitboard, Color};
use std::sync::OnceLock;

pub struct AttackTables {
    pub knight: [Bitboard; 64],
    pub king: [Bitboard; 64],
    /// `pawn[color][sq]` = squares attacked by a pawn of `color` standing on `sq`.
    pub pawn: [[Bitboard; 64]; 2],
}

static TABLES: OnceLock<AttackTables> = OnceLock::new();

pub fn tables() -> &'static AttackTables {
    TABLES.get_or_init(|| {
        let mut t = AttackTables {
            knight: [0; 64],
            king: [0; 64],
            pawn: [[0; 64]; 2],
        };

        const KNIGHT_OFFSETS: [(i32, i32); 8] = [
            (1, 2),
            (2, 1),
            (2, -1),
            (1, -2),
            (-1, -2),
            (-2, -1),
            (-2, 1),
            (-1, 2),
        ];

        for sq in 0..64u8 {
            let f = (sq & 7) as i32;
            let r = (sq >> 3) as i32;

            for (df, dr) in KNIGHT_OFFSETS {
                let nf = f + df;
                let nr = r + dr;
                if (0..8).contains(&nf) && (0..8).contains(&nr) {
                    t.knight[sq as usize] |= 1u64 << (nr * 8 + nf);
                }
            }

            for df in -1..=1 {
                for dr in -1..=1 {
                    if df == 0 && dr == 0 {
                        continue;
                    }
                    let nf = f + df;
                    let nr = r + dr;
                    if (0..8).contains(&nf) && (0..8).contains(&nr) {
                        t.king[sq as usize] |= 1u64 << (nr * 8 + nf);
                    }
                }
            }

            for (df, dr) in [(-1, 1), (1, 1)] {
                let nf = f + df;
                let nr = r + dr;
                if (0..8).contains(&nf) && (0..8).contains(&nr) {
                    t.pawn[Color::White.index()][sq as usize] |= 1u64 << (nr * 8 + nf);
                }
            }
            for (df, dr) in [(-1, -1), (1, -1)] {
                let nf = f + df;
                let nr = r + dr;
                if (0..8).contains(&nf) && (0..8).contains(&nr) {
                    t.pawn[Color::Black.index()][sq as usize] |= 1u64 << (nr * 8 + nf);
                }
            }
        }

        t
    })
}

const BISHOP_DIRS: [(i32, i32); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
const ROOK_DIRS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

#[inline]
fn sliding_attacks(sq: u8, occ: Bitboard, dirs: &[(i32, i32); 4]) -> Bitboard {
    let mut attacks = 0u64;
    let f = (sq & 7) as i32;
    let r = (sq >> 3) as i32;

    for &(df, dr) in dirs {
        let mut nf = f + df;
        let mut nr = r + dr;
        while (0..8).contains(&nf) && (0..8).contains(&nr) {
            let s = (nr * 8 + nf) as u8;
            let bit = 1u64 << s;
            attacks |= bit;
            if occ & bit != 0 {
                break;
            }
            nf += df;
            nr += dr;
        }
    }

    attacks
}

/// Magic bitboards: the relevant blockers of a slider are hashed by a
/// multiplication into a per-square slice of one shared table.
struct Magic {
    mask: Bitboard,
    factor: u64,
    shift: u32,
    offset: usize,
}

impl Magic {
    #[inline]
    fn index(&self, occ: Bitboard) -> usize {
        self.offset + ((occ & self.mask).wrapping_mul(self.factor) >> self.shift) as usize
    }
}

struct Sliders {
    bishop: [Magic; 64],
    rook: [Magic; 64],
    table: Vec<Bitboard>,
}

static SLIDERS: OnceLock<Sliders> = OnceLock::new();

/// Find a collision-free factor for every square (takes a few milliseconds).
fn build_magics(dirs: &[(i32, i32); 4], table: &mut Vec<Bitboard>, seed: &mut u64) -> [Magic; 64] {
    let mut random = move || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    };
    std::array::from_fn(|sq| {
        const EDGE_FILES: Bitboard = super::FILE_A | super::FILE_H;
        const EDGE_RANKS: Bitboard = 0xFF00_0000_0000_00FF;
        let file = super::FILE_A << (sq & 7);
        let rank = 0xFFu64 << (sq & 56);
        let edges = (EDGE_FILES & !file) | (EDGE_RANKS & !rank);
        let mask = sliding_attacks(sq as u8, 0, dirs) & !edges;
        let bits = mask.count_ones();

        let mut subsets = Vec::with_capacity(1 << bits);
        let mut subset = 0u64;
        loop {
            subsets.push((subset, sliding_attacks(sq as u8, subset, dirs)));
            subset = subset.wrapping_sub(mask) & mask;
            if subset == 0 {
                break;
            }
        }

        let offset = table.len();
        table.resize(offset + (1 << bits), 0);
        loop {
            let magic = Magic {
                mask,
                factor: random() & random() & random(),
                shift: 64 - bits,
                offset,
            };
            table[offset..].fill(0);
            // Slider attacks are never empty, so 0 marks a free slot.
            let fits = subsets.iter().all(|&(occ, attacks)| {
                let slot = &mut table[magic.index(occ)];
                if *slot == 0 {
                    *slot = attacks;
                }
                *slot == attacks
            });
            if fits {
                return magic;
            }
        }
    })
}

#[inline]
fn sliders() -> &'static Sliders {
    SLIDERS.get_or_init(|| {
        let mut table = Vec::new();
        let mut seed = 0x2545_F491_4F6C_DD1D;
        let bishop = build_magics(&BISHOP_DIRS, &mut table, &mut seed);
        let rook = build_magics(&ROOK_DIRS, &mut table, &mut seed);
        Sliders { bishop, rook, table }
    })
}

#[inline]
pub fn bishop_attacks(sq: u8, occ: Bitboard) -> Bitboard {
    let s = sliders();
    s.table[s.bishop[sq as usize].index(occ)]
}

#[inline]
pub fn rook_attacks(sq: u8, occ: Bitboard) -> Bitboard {
    let s = sliders();
    s.table[s.rook[sq as usize].index(occ)]
}

#[inline]
pub fn queen_attacks(sq: u8, occ: Bitboard) -> Bitboard {
    bishop_attacks(sq, occ) | rook_attacks(sq, occ)
}
