//! Static exchange evaluation: does a move come out ahead once every capture
//! on its destination square has been played out?

use crate::board::attacks::{bishop_attacks, rook_attacks, tables};
use crate::board::position::Position;
use crate::board::{code_kind, Bitboard, Color, Move, PieceType, FLAG_NORMAL};

const VALUE: [i32; 6] = [100, 320, 330, 500, 950, 20_000];

fn attackers(pos: &Position, sq: u8, occ: Bitboard) -> Bitboard {
    let t = tables();
    let both = |k: PieceType| pos.pieces[0][k.index()] | pos.pieces[1][k.index()];
    let queens = both(PieceType::Queen);
    (t.pawn[Color::Black.index()][sq as usize] & pos.pieces[0][0])
        | (t.pawn[Color::White.index()][sq as usize] & pos.pieces[1][0])
        | (t.knight[sq as usize] & both(PieceType::Knight))
        | (t.king[sq as usize] & both(PieceType::King))
        | (bishop_attacks(sq, occ) & (both(PieceType::Bishop) | queens))
        | (rook_attacks(sq, occ) & (both(PieceType::Rook) | queens))
}

/// True if the exchange started by `mv` wins at least `threshold`.
pub fn see_ge(pos: &Position, mv: Move, threshold: i32) -> bool {
    // Castling, en passant and promotions are treated as even.
    if mv.flag >= crate::board::FLAG_CASTLE || mv.promo != 0 {
        return threshold <= 0;
    }
    debug_assert!(mv.flag == FLAG_NORMAL || mv.flag == crate::board::FLAG_DOUBLE);

    let victim = pos.board[mv.to as usize];
    let mut swap = if victim == 0 { 0 } else { VALUE[code_kind(victim).index()] } - threshold;
    if swap < 0 {
        return false;
    }
    swap = VALUE[code_kind(pos.board[mv.from as usize]).index()] - swap;
    if swap <= 0 {
        return true;
    }

    let mut occ = pos.occ_all() & !(1u64 << mv.from) & !(1u64 << mv.to);
    let mut all = attackers(pos, mv.to, occ);
    let mut side = pos.side;
    let mut result = true;

    loop {
        side = side.opposite();
        all &= occ;
        let mine = all & pos.occ[side.index()];
        if mine == 0 {
            break;
        }
        result = !result;

        let (kind, bit) = (0..6)
            .find_map(|k| {
                let b = mine & pos.pieces[side.index()][k];
                (b != 0).then_some((k, b & b.wrapping_neg()))
            })
            .expect("attacker has a kind");

        if kind == PieceType::King.index() {
            // The king may only capture if nothing can recapture.
            return if all & !pos.occ[side.index()] != 0 { !result } else { result };
        }
        swap = VALUE[kind] - swap;
        if swap < result as i32 {
            break;
        }
        occ &= !bit;
        // Uncover sliders standing behind the piece that just captured.
        let queens = pos.pieces[0][4] | pos.pieces[1][4];
        all |= (bishop_attacks(mv.to, occ) & (pos.pieces[0][2] | pos.pieces[1][2] | queens))
            | (rook_attacks(mv.to, occ) & (pos.pieces[0][3] | pos.pieces[1][3] | queens));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::fen::parse_fen;
    use crate::board::movegen::generate_legal;
    use crate::board::move_to_uci;

    fn see(fen: &str, uci: &str, threshold: i32) -> bool {
        let mut pos = parse_fen(fen).unwrap();
        let mv = generate_legal(&mut pos)
            .into_iter()
            .find(|m| move_to_uci(m) == uci)
            .unwrap();
        see_ge(&pos, mv, threshold)
    }

    #[test]
    fn exchanges_are_scored() {
        // Undefended pawn.
        assert!(see("4k3/8/8/3p4/8/8/8/3RK3 w - - 0 1", "d1d5", 100));
        // Defended pawn: rook for pawn loses.
        assert!(!see("4k3/8/4p3/3p4/8/8/8/3RK3 w - - 0 1", "d1d5", 0));
        // A second rook behind the first wins the exchange back.
        assert!(see("3rk3/8/8/3p4/8/8/3R4/3RK3 w - - 0 1", "d2d5", 100));
        // Quiet move onto an attacked square.
        assert!(!see("4k3/8/4p3/8/8/8/8/3QK3 w - - 0 1", "d1d5", 0));
    }
}
