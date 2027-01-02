//! Efficiently updatable neural network evaluation, trained on the engine's
//! own games (see `tools/nnue`).
//!
//! Shape: (768 -> 256) for each side's point of view, then one of eight output
//! layers chosen by the number of pieces. The board is mirrored so that the
//! king of the point of view is always on files a to d.

use std::sync::OnceLock;

use crate::board::position::Position;
use crate::board::{Color, PieceType};

const INPUTS: usize = 768;
const HIDDEN: usize = 256;
const BUCKETS: usize = 8;
const QA: i32 = 255;
const QB: i32 = 64;
const SCALE: i32 = 400;

static FILE: &[u8] = include_bytes!("net.nnue");

#[derive(Clone, Copy)]
#[repr(C, align(32))]
struct Column([i16; HIDDEN]);

struct Network {
    features: Vec<Column>,
    bias: Column,
    output: [[Column; 2]; BUCKETS],
    output_bias: [i16; BUCKETS],
}

fn network() -> &'static Network {
    static NETWORK: OnceLock<Box<Network>> = OnceLock::new();
    NETWORK.get_or_init(|| {
        let expected = 2 * (INPUTS * HIDDEN + HIDDEN + BUCKETS * 2 * HIDDEN + BUCKETS);
        assert_eq!(FILE.len(), expected, "net.nnue has the wrong size");
        let mut values = FILE.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]));
        let mut next = move || values.next().expect("size checked");
        let column = |next: &mut dyn FnMut() -> i16| Column(std::array::from_fn(|_| next()));
        let features = (0..INPUTS).map(|_| column(&mut next)).collect();
        let bias = column(&mut next);
        let output = std::array::from_fn(|_| std::array::from_fn(|_| column(&mut next)));
        let output_bias = std::array::from_fn(|_| next());
        Box::new(Network { features, bias, output, output_bias })
    })
}

/// The first layer's sums for one point of view, and the pieces they include.
#[derive(Clone, Copy)]
struct Accumulator {
    values: Column,
    pieces: [[u64; 6]; 2],
}

/// Rather than being updated on every move, each accumulator is brought up to
/// date with the board only when an evaluation is needed, by adding and
/// removing whatever changed since it was last used.
pub struct Nnue {
    /// By point of view and by mirroring.
    cache: [[Accumulator; 2]; 2],
}

impl Nnue {
    pub fn new() -> Nnue {
        let empty = Accumulator {
            values: network().bias,
            pieces: [[0; 6]; 2],
        };
        Nnue { cache: [[empty; 2]; 2] }
    }

    /// Centipawns from the side to move's point of view.
    pub fn evaluate(&mut self, pos: &Position) -> i32 {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: the processor was just checked for AVX2.
            return unsafe { self.evaluate_avx2(pos) };
        }
        self.evaluate_impl(pos)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn evaluate_avx2(&mut self, pos: &Position) -> i32 {
        self.evaluate_impl(pos)
    }

    #[inline(always)]
    fn evaluate_impl(&mut self, pos: &Position) -> i32 {
        let net = network();
        let mirrored = [Color::White, Color::Black].map(|c| (pos.king_square(c) & 7 >= 4) as usize);
        for view in 0..2 {
            let flip = (view * 56) ^ (mirrored[view] * 7);
            let entry = &mut self.cache[view][mirrored[view]];
            for color in 0..2 {
                let base = (color ^ view) * 384;
                for kind in 0..6 {
                    let now = pos.pieces[color][kind];
                    let before = entry.pieces[color][kind];
                    let mut changed = now ^ before;
                    while changed != 0 {
                        let sq = changed.trailing_zeros() as usize;
                        changed &= changed - 1;
                        let column = &net.features[base + kind * 64 + (sq ^ flip)].0;
                        if now & (1u64 << sq) != 0 {
                            for (v, w) in entry.values.0.iter_mut().zip(column) {
                                *v = v.wrapping_add(*w);
                            }
                        } else {
                            for (v, w) in entry.values.0.iter_mut().zip(column) {
                                *v = v.wrapping_sub(*w);
                            }
                        }
                    }
                    entry.pieces[color][kind] = now;
                }
            }
        }

        let stm = pos.side.index();
        let bucket = ((pos.occ_all().count_ones() as usize).saturating_sub(2) / 4).min(BUCKETS - 1);
        let mut sum = 0i32;
        for (half, view) in [stm, stm ^ 1].into_iter().enumerate() {
            let values = &self.cache[view][mirrored[view]].values.0;
            for (&v, &w) in values.iter().zip(&net.output[bucket][half].0) {
                let clipped = v.clamp(0, QA as i16);
                // Squared clipped ReLU; clipped * weight still fits in i16.
                sum += clipped.wrapping_mul(w) as i32 * clipped as i32;
            }
        }
        let output = sum / QA + net.output_bias[bucket] as i32;

        // Fade towards a draw as the fifty-move counter runs out, and value an
        // advantage more while there is material left to convert it.
        let value = (output as i64 * SCALE as i64 / (QA * QB) as i64) as i32;
        let material: i32 = [PieceType::Knight, PieceType::Bishop, PieceType::Rook, PieceType::Queen]
            .iter()
            .zip([3, 3, 5, 9])
            .map(|(k, v)| (pos.pieces[0][k.index()] | pos.pieces[1][k.index()]).count_ones() as i32 * v)
            .sum();
        value * (200 - pos.halfmove.min(100) as i32) / 200 * (700 + 5 * material) / 1000
    }
}

impl Default for Nnue {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::fen::parse_fen;
    use crate::board::movegen::generate_legal;

    #[test]
    fn cached_evaluation_matches_a_fresh_one() {
        let mut cached = Nnue::new();
        let mut pos =
            parse_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1").unwrap();
        for i in 0..300 {
            let moves = generate_legal(&mut pos);
            if moves.is_empty() {
                break;
            }
            pos.make_move(moves[i * 7 % moves.len()]);
            assert_eq!(cached.evaluate(&pos), Nnue::new().evaluate(&pos), "ply {i}");
        }
    }

    #[test]
    fn a_queen_up_is_winning_for_either_colour() {
        let mut net = Nnue::new();
        let white = parse_fen("rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
        let black = parse_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNB1KBNR b KQkq - 0 1").unwrap();
        assert!(net.evaluate(&white) > 400);
        assert!(net.evaluate(&black) > 400);
    }
}
