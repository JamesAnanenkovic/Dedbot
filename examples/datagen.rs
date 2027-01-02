//! Self-play training data for the evaluation network.
//!
//! `cargo run --release --example datagen -- OUT_DIR THREADS MINUTES [NODES]`
//!
//! Each record is 32 bytes: occupancy (u64), one nibble per occupied square in
//! ascending order (16 bytes, piece code - 1), white-relative score (i16),
//! white result (0 loss, 1 draw, 2 win), side to move, 4 spare bytes.

use std::fs::File;
use std::io::Write;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dedbot::board::movegen::generate_legal;
use dedbot::board::position::Position;
use dedbot::board::{Color, FLAG_EP};
use dedbot::engine::search::{Searcher, MATE};
use dedbot::engine::time::SearchLimits;

const RECORD: usize = 32;

fn encode(pos: &Position, white_score: i32) -> [u8; RECORD] {
    let mut r = [0u8; RECORD];
    let mut occ = pos.occ_all();
    r[..8].copy_from_slice(&occ.to_le_bytes());
    let mut i = 0;
    while occ != 0 {
        let sq = occ.trailing_zeros() as usize;
        occ &= occ - 1;
        r[8 + i / 2] |= (pos.board[sq] - 1) << (4 * (i % 2));
        i += 1;
    }
    r[24..26].copy_from_slice(&(white_score.clamp(-30000, 30000) as i16).to_le_bytes());
    r[27] = pos.side as u8;
    r
}

/// Plays one game and returns its quiet positions, or None for a bad opening.
fn play(searcher: &mut Searcher, random: &mut impl FnMut() -> u64, nodes: u64) -> Option<Vec<[u8; RECORD]>> {
    let mut pos = Position::startpos();
    for _ in 0..8 + random() % 2 {
        let moves = generate_legal(&mut pos);
        if moves.is_empty() {
            return None;
        }
        pos.make_move(moves[random() as usize % moves.len()]);
    }

    searcher.clear();
    let limits = SearchLimits {
        nodes: Some(nodes),
        ..Default::default()
    };
    let mut records = Vec::new();
    let (mut winning, mut level) = (0i32, 0);

    let result = loop {
        if generate_legal(&mut pos).is_empty() {
            break match (pos.in_check(pos.side), pos.side) {
                (false, _) => 1,
                (true, Color::White) => 0,
                (true, Color::Black) => 2,
            };
        }
        if pos.halfmove >= 100 || pos.repetition_count() >= 2 || pos.insufficient_material() {
            break 1;
        }
        let found = searcher.search(&mut pos, &limits, |_| {});
        let mv = found.best_move?;
        let score = if pos.side == Color::White { found.score } else { -found.score };
        if records.is_empty() && pos.fullmove <= 6 && score.abs() > 600 {
            return None;
        }

        // Adjudicate games whose outcome is no longer in doubt.
        winning = match score {
            s if s >= 1500 => winning.max(0) + 1,
            s if s <= -1500 => winning.min(0) - 1,
            _ => 0,
        };
        level = if score.abs() <= 8 && pos.fullmove >= 40 { level + 1 } else { 0 };

        let quiet = !pos.in_check(pos.side)
            && pos.board[mv.to as usize] == 0
            && mv.flag != FLAG_EP
            && mv.promo == 0
            && score.abs() < MATE / 2;
        if quiet {
            records.push(encode(&pos, score));
        }
        if winning.abs() >= 5 {
            break if winning > 0 { 2 } else { 0 };
        }
        if level >= 12 || pos.fullmove > 250 {
            break 1;
        }
        pos.make_move(mv);
    };

    for r in &mut records {
        r[26] = result;
    }
    Some(records)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, threads, minutes, rest @ ..] = args.as_slice() else {
        eprintln!("usage: datagen OUT_DIR THREADS MINUTES [NODES]");
        std::process::exit(2);
    };
    let threads: u64 = threads.parse().expect("threads");
    let end = Instant::now() + Duration::from_secs(60 * minutes.parse::<u64>().expect("minutes"));
    let nodes: u64 = rest.first().map_or(5000, |n| n.parse().expect("nodes"));
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as u64;

    std::thread::scope(|scope| {
        for t in 0..threads {
            scope.spawn(move || {
                let mut state = (stamp ^ (t + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1;
                let mut random = move || {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    state
                };
                let mut file = File::create(format!("{dir}/{stamp}-{t}.bin")).expect("output file");
                let mut searcher = Searcher::new();
                searcher.tt.resize(4);
                while Instant::now() < end {
                    if let Some(records) = play(&mut searcher, &mut random, nodes) {
                        file.write_all(&records.concat()).expect("write");
                    }
                }
            });
        }
    });
}
