//! UCI front end. stdout is reserved exclusively for protocol lines.

pub mod commands;

use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::board::fen::parse_fen;
use crate::board::move_to_uci;
use crate::board::position::Position;
use crate::engine::search::{Searcher, MATE, MAX_PLY};
use crate::engine::transposition::DEFAULT_HASH_MB;
use crate::personality::{self, Event};

static OUT_LOCK: Mutex<()> = Mutex::new(());

fn out(line: String) {
    let _guard = OUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    println!("{}", line);
    let _ = io::stdout().flush();
}

struct UciState {
    position: Position,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    spare_searcher: Option<Searcher>,
    reclaimed: Option<Receiver<Searcher>>,
    bum_mode: bool,
    personality: bool,
    hash_mb: usize,
}

impl UciState {
    fn new() -> UciState {
        UciState {
            position: Position::startpos(),
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
            spare_searcher: None,
            reclaimed: None,
            bum_mode: false,
            personality: true,
            hash_mb: DEFAULT_HASH_MB,
        }
    }

    fn stop_search(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        if let Some(rx) = self.reclaimed.take() {
            if let Ok(searcher) = rx.try_recv() {
                self.spare_searcher = Some(searcher);
            }
        }
        self.stop.store(false, Ordering::SeqCst);
    }

    fn handle_position(&mut self, args: &[&str]) {
        if args.is_empty() {
            return;
        }

        let mut base;
        let mut idx;
        if args[0] == "startpos" {
            base = Position::startpos();
            idx = 1;
        } else if args[0] == "fen" {
            idx = 1;
            let mut fen_parts = Vec::new();
            while idx < args.len() && args[idx] != "moves" {
                fen_parts.push(args[idx]);
                idx += 1;
            }
            let fen = fen_parts.join(" ");
            match parse_fen(&fen) {
                Ok(p) => base = p,
                Err(e) => {
                    eprintln!("[DEDBOT] bad FEN: {}", e);
                    return;
                }
            }
        } else {
            return;
        }

        if idx < args.len() && args[idx] == "moves" {
            idx += 1;
        }

        while idx < args.len() {
            match commands::parse_uci_move(&mut base, args[idx]) {
                Some(mv) => {
                    base.make_move(mv);
                }
                None => {
                    eprintln!("[DEDBOT] invalid move '{}'", args[idx]);
                    break;
                }
            }
            idx += 1;
        }

        self.position = base;
    }

    fn set_option(&mut self, args: &[&str]) {
        let mut name_parts = Vec::new();
        let mut value_parts = Vec::new();
        let mut in_value = false;

        for &arg in args {
            if arg.eq_ignore_ascii_case("name") && !in_value {
                continue;
            }
            if arg.eq_ignore_ascii_case("value") {
                in_value = true;
                continue;
            }
            if in_value {
                value_parts.push(arg);
            } else {
                name_parts.push(arg);
            }
        }

        let name = name_parts.join(" ");
        let value = value_parts.join(" ");
        let enabled = value.eq_ignore_ascii_case("true") || value == "1";

        if name.eq_ignore_ascii_case("Hash") {
            if let Ok(mb) = value.parse::<usize>() {
                self.stop_search();
                self.hash_mb = mb.clamp(1, 4096);
                self.spare_searcher = None;
            }
        } else if name.eq_ignore_ascii_case("Threads") {
            // Single-threaded; accepted so that match runners can set it.
        } else if name.eq_ignore_ascii_case("BumMode") {
            self.bum_mode = enabled;
        } else if name.eq_ignore_ascii_case("Personality") {
            self.personality = enabled;
        } else {
            eprintln!("[DEDBOT] unknown option '{}'", name);
        }
    }

    fn go(&mut self, args: &[&str]) {
        self.stop_search();

        let limits = commands::parse_go(args);
        let mut pos = self.position.clone();
        let stop = self.stop.clone();
        stop.store(false, Ordering::SeqCst);

        let bum_mode = self.bum_mode;
        let personality_on = self.personality;

        let mut searcher = self.spare_searcher.take().unwrap_or_else(|| {
            let mut searcher = Searcher::new();
            if self.hash_mb != DEFAULT_HASH_MB {
                searcher.tt.resize(self.hash_mb);
            }
            searcher
        });
        searcher.stop = stop;
        searcher.bum_mode = bum_mode;

        let (tx, rx) = mpsc::channel();
        self.reclaimed = Some(rx);

        let handle = std::thread::spawn(move || {
            let result = searcher.search(&mut pos, &limits, |info| {
                let elapsed = info.elapsed.as_millis().max(1);
                let nps = info.nodes as u128 * 1000 / elapsed;

                let score = if info.score.abs() > MATE - MAX_PLY as i32 {
                    let plies = MATE - info.score.abs();
                    let moves = (plies + 1) / 2;
                    if info.score >= 0 {
                        format!("mate {}", moves)
                    } else {
                        format!("mate -{}", moves)
                    }
                } else {
                    format!("cp {}", info.score)
                };

                let mut line = format!(
                    "info depth {} score {} nodes {} nps {} time {}",
                    info.depth, score, info.nodes, nps, elapsed
                );
                if !info.pv.is_empty() {
                    line.push_str(" pv");
                    for mv in &info.pv {
                        line.push(' ');
                        line.push_str(&move_to_uci(mv));
                    }
                }
                out(line);
            });

            match result.best_move {
                Some(mv) => out(format!("bestmove {}", move_to_uci(&mv))),
                None => out("bestmove 0000".to_string()),
            }

            if personality_on {
                personality::say(Event::BestMove);
            }

            let _ = tx.send(searcher);
        });

        self.thread = Some(handle);
    }

    fn uci(&self) {
        out("id name DEDBOT".to_string());
        out("id author DEDBOT Development".to_string());
        out(format!("option name Hash type spin default {DEFAULT_HASH_MB} min 1 max 4096"));
        out("option name Threads type spin default 1 min 1 max 1".to_string());
        out("option name BumMode type check default false".to_string());
        out("option name Personality type check default true".to_string());
        out("uciok".to_string());
    }
}

pub fn run() {
    let mut state = UciState::new();
    if state.personality {
        personality::say(Event::Startup);
    }

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        match tokens[0] {
            "uci" => state.uci(),
            "isready" => out("readyok".to_string()),
            "ucinewgame" => {
                state.stop_search();
                state.spare_searcher = None;
                state.position = Position::startpos();
                if state.personality {
                    personality::say(Event::NewGame);
                }
            }
            "position" => state.handle_position(&tokens[1..]),
            "go" => state.go(&tokens[1..]),
            "stop" => state.stop_search(),
            "quit" => {
                state.stop_search();
                break;
            }
            "setoption" => state.set_option(&tokens[1..]),
            "d" => eprintln!("{}", state.position.pretty()),
            "debug" => {}
            _ => {
                // Unknown commands are ignored per UCI convention.
            }
        }
    }

    state.stop_search();
}
