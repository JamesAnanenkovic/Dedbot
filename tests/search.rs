use dedbot::board::fen::parse_fen;
use dedbot::board::move_to_uci;
use dedbot::engine::search::{Searcher, MATE};
use dedbot::engine::time::SearchLimits;

fn search(fen: &str, depth: u32) -> (Option<String>, i32) {
    let mut pos = parse_fen(fen).expect("valid fen");
    let mut searcher = Searcher::new();
    let limits = SearchLimits {
        depth: Some(depth),
        ..Default::default()
    };
    let result = searcher.search(&mut pos, &limits, |_| {});
    (result.best_move.map(|m| move_to_uci(&m)), result.score)
}

#[test]
fn finds_mate_in_one() {
    let (best, score) = search("6k1/5ppp/8/8/8/8/5PPP/4R1K1 w - - 0 1", 2);
    assert_eq!(best.as_deref(), Some("e1e8"));
    assert!(score > MATE - 100, "score was {}", score);
}

#[test]
fn detects_stalemate() {
    let (best, score) = search("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1", 2);
    assert_eq!(best, None);
    assert_eq!(score, 0);
}

#[test]
fn detects_checkmate() {
    let (best, score) = search("7k/6Q1/6K1/8/8/8/8/8 b - - 0 1", 1);
    assert_eq!(best, None);
    assert_eq!(score, -MATE);
}

#[test]
fn returns_legal_move_from_startpos() {
    let (best, _) = search(
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        3,
    );
    let best = best.expect("a move must be returned");
    let mut pos = parse_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
    assert!(
        dedbot::uci::commands::parse_uci_move(&mut pos, &best).is_some(),
        "engine returned illegal move {}",
        best
    );
}

#[test]
fn mate_score_is_positive_for_side_to_move() {
    let (_, score) = search("6k1/5ppp/8/8/8/8/5PPP/4R1K1 w - - 0 1", 1);
    assert!(score > 0);
}

#[test]
fn bum_mode_never_returns_illegal_moves() {
    let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    for _ in 0..12 {
        let mut pos = parse_fen(fen).unwrap();
        let mut searcher = Searcher::new();
        searcher.bum_mode = true;
        let limits = SearchLimits {
            depth: Some(1),
            ..Default::default()
        };
        let result = searcher.search(&mut pos, &limits, |_| {});
        let mv = result.best_move.expect("legal move expected");
        let text = move_to_uci(&mv);
        let mut check = parse_fen(fen).unwrap();
        assert!(
            dedbot::uci::commands::parse_uci_move(&mut check, &text).is_some(),
            "bum mode returned illegal move {}",
            text
        );
    }
}

#[test]
fn infinite_search_waits_for_stop_even_after_finding_mate() {
    use std::sync::atomic::Ordering;
    let mut searcher = dedbot::engine::search::Searcher::new();
    let stop = searcher.stop.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut pos = dedbot::board::fen::parse_fen("6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1").unwrap();
        let limits = dedbot::engine::time::SearchLimits {
            infinite: true,
            ..Default::default()
        };
        let _ = tx.send(searcher.search(&mut pos, &limits, |_| {}).best_move);
    });
    assert!(rx.recv_timeout(std::time::Duration::from_millis(300)).is_err());
    stop.store(true, Ordering::SeqCst);
    assert!(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap().is_some());
}
