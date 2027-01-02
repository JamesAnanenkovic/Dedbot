#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod art;
mod character;
mod choreo;
mod clock;
mod config;
mod dialogue;
mod dialogue_data;
mod effects;
mod finale;
mod fonts;
mod intro;
mod knight;
mod material;
mod observer;
#[cfg(test)]
mod snapshot;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use dedbot::board::movegen::generate_legal;
use dedbot::board::position::Position;
use dedbot::board::{code_color, code_kind, move_to_uci, Color, Move, PieceType};
use dedbot::engine::search::{SearchResult, Searcher};
use dedbot::engine::time::SearchLimits;

use crate::character::{arm_joints, paint_arm, paint_drape, paint_torso, DeathCharacter, Figure, Pose};
use crate::choreo::{Choreography, Spot};
use crate::clock::{format_time, ChessClock};
use crate::config::{GameMode, GuiConfig};
use crate::dialogue::DialogueManager;
use crate::effects::Effects;
use crate::finale::Finale;
use crate::intro::{paint_intro, IntroState, INTRO_END};
use crate::material::Material;
use crate::observer::{GameEvent, GameObserver};

const BACKGROUND: Color32 = Color32::from_rgb(14, 14, 16);
const PANEL_BG: Color32 = Color32::from_rgb(22, 22, 26);
const LIGHT_SQUARE: Color32 = Color32::from_rgb(214, 210, 202);
const DARK_SQUARE: Color32 = Color32::from_rgb(78, 78, 84);
const ACCENT: Color32 = Color32::from_rgb(214, 210, 202);
const MUTED: Color32 = Color32::from_rgb(150, 150, 156);
const SELECTED: Color32 = Color32::from_rgba_unmultiplied_const(180, 180, 190, 110);
const HOVER: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 28);
const LEGAL_DOT: Color32 = Color32::from_rgba_unmultiplied_const(20, 20, 20, 90);
const LEGAL_CAPTURE: Color32 = Color32::from_rgba_unmultiplied_const(20, 20, 20, 120);
const CHECK: Color32 = Color32::from_rgba_unmultiplied_const(150, 30, 38, 150);
const CHECK_TEXT: Color32 = Color32::from_rgb(196, 72, 78);

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("The Seventh Game")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 640.0]),
        ..Default::default()
    };

    eframe::run_native(
        "The Seventh Game",
        options,
        Box::new(|cc| Ok(Box::new(DedbotApp::new(cc)))),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Welcome,
    Intro,
    Game,
}

struct DedbotApp {
    screen: Screen,
    finale: Finale,
    position: Position,
    legal: Vec<Move>,
    selected: Option<u8>,
    last_move: Option<Move>,
    last_move_at: f64,
    human_color: Color,
    depth: u32,
    searcher: Option<Searcher>,
    rx: Option<Receiver<(u64, Searcher, SearchResult)>>,
    current_stop: Option<Arc<AtomicBool>>,
    generation: u64,
    message: String,
    engine_info: String,
    status: String,
    game_over: bool,
    config: GuiConfig,
    observer: GameObserver,
    dialogue: DialogueManager,
    character: DeathCharacter,
    clock: ChessClock,
    effects: Effects,
    material: Material,
    move_history: Vec<Move>,
    material_flash: Option<(i32, f32)>,
    intro: IntroState,
    hand_anim: Option<Choreography>,
}

impl DedbotApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        fonts::install(&cc.egui_ctx);
        let now = cc.egui_ctx.input(|input| input.time) as f32;
        DedbotApp::with_config(GuiConfig::load(), now)
    }

    #[cfg(test)]
    fn fresh() -> Self {
        let mut app = DedbotApp::with_config(
            GuiConfig {
                mode: GameMode::FreePlay,
                dedbot_dialogue: false,
                backteller: false,
                ..Default::default()
            },
            0.0,
        );
        app.screen = Screen::Game;
        app
    }

    #[cfg(test)]
    fn fresh_with_dialogue() -> Self {
        let mut app = DedbotApp::with_config(GuiConfig::default(), 0.0);
        app.screen = Screen::Game;
        app
    }

    fn with_config(config: GuiConfig, now: f32) -> Self {
        let (initial, increment) = clock_times(&config);
        let mut app = DedbotApp {
            screen: Screen::Welcome,
            finale: Finale::new(),
            position: Position::startpos(),
            legal: Vec::new(),
            selected: None,
            last_move: None,
            last_move_at: 0.0,
            human_color: Color::White,
            depth: 6,
            searcher: None,
            rx: None,
            current_stop: None,
            generation: 0,
            message: String::new(),
            engine_info: String::new(),
            status: String::new(),
            game_over: false,
            config,
            observer: GameObserver::new(Color::White),
            dialogue: DialogueManager::new(),
            character: DeathCharacter::new(),
            intro: IntroState::default(),
            hand_anim: None,
            clock: ChessClock::new(initial, increment),
            effects: Effects::default(),
            material: Material::from_position(&Position::startpos()),
            move_history: Vec::new(),
            material_flash: None,
        };
        app.reset_game_at(now);
        app
    }

    #[cfg(test)]
    fn reset_game(&mut self) {
        self.reset_game_at(0.0);
    }

    fn reset_game_at(&mut self, now: f32) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(stop) = self.current_stop.take() {
            stop.store(true, Ordering::SeqCst);
        }
        self.rx = None;
        self.searcher = None;
        self.position = Position::startpos();
        self.selected = None;
        self.last_move = None;
        self.last_move_at = 0.0;
        self.engine_info.clear();
        self.message = "New game.".to_owned();
        self.move_history.clear();
        self.material = Material::from_position(&self.position);
        self.material_flash = None;
        self.effects.clear();
        self.finale.clear();
        self.hand_anim = None;
        let (initial, increment) = clock_times(&self.config);
        self.clock.reset(initial, increment);
        self.observer.reset(self.human_color);
        let (dedbot_voice, backteller_voice) = self.effective_voices();
        self.dialogue.set_enabled(dedbot_voice, backteller_voice);
        self.dialogue.reset_game(now, dedbot_voice);
        self.character.reset(now);
        self.refresh();
    }

    fn story_enabled(&self) -> bool {
        self.config.mode == GameMode::Story
    }

    /// Voices only exist in Story mode; Free Play is silent however the
    /// toggles are set.
    fn effective_voices(&self) -> (bool, bool) {
        if self.story_enabled() {
            (self.config.dedbot_dialogue, self.config.backteller)
        } else {
            (false, false)
        }
    }

    fn choose_mode(&mut self, mode: GameMode, now: f32) {
        self.config.mode = mode;
        self.config.save();
        if mode == GameMode::Story {
            self.clock.stop();
            self.intro.start(now);
            self.screen = Screen::Intro;
        } else {
            self.screen = Screen::Game;
            self.reset_game_at(now);
        }
    }

    fn to_welcome(&mut self) {
        if let Some(stop) = self.current_stop.take() {
            stop.store(true, Ordering::SeqCst);
        }
        self.rx = None;
        self.searcher = None;
        self.finale.clear();
        self.screen = Screen::Welcome;
    }

    fn refresh(&mut self) {
        self.legal = generate_legal(&mut self.position);

        if self.legal.is_empty() {
            self.game_over = true;
            self.clock.stop();
            if self.position.in_check(self.position.side) {
                self.status = if self.position.side == self.human_color {
                    "Checkmate. Dedbot wins.".to_owned()
                } else {
                    "Checkmate. You win!".to_owned()
                };
            } else {
                self.status = "Stalemate. Draw.".to_owned();
            }
            return;
        }

        if self.position.halfmove >= 100 {
            self.game_over = true;
            self.clock.stop();
            self.status = "Draw by fifty-move rule.".to_owned();
            return;
        }
        if self.position.insufficient_material() {
            self.game_over = true;
            self.clock.stop();
            self.status = "Draw by insufficient material.".to_owned();
            return;
        }
        if self.position.repetition_count() >= 2 {
            self.game_over = true;
            self.clock.stop();
            self.status = "Draw by threefold repetition.".to_owned();
            return;
        }

        self.game_over = false;
        self.status = if self.position.in_check(self.position.side) {
            if self.position.side == self.human_color {
                "You are in check.".to_owned()
            } else {
                "Dedbot is in check.".to_owned()
            }
        } else if self.position.side == self.human_color {
            "Your move.".to_owned()
        } else {
            "Dedbot to move.".to_owned()
        };
    }

    fn is_human_turn(&self, now: f32) -> bool {
        self.screen == Screen::Game
            && !self.game_over
            && self.rx.is_none()
            && self.position.side == self.human_color
            && !self.dialogue.opening_gate_active(now)
    }

    fn maybe_start_engine(&mut self, now: f32) {
        if self.screen != Screen::Game
            || self.game_over
            || self.rx.is_some()
            || self.position.side == self.human_color
            || self.dialogue.opening_gate_active(now)
        {
            return;
        }

        let mut pos = self.position.clone();
        // The depth setting caps strength; the clock caps thinking time.
        let clock_now = Instant::now();
        let millis = |color| Some(self.clock.remaining(color, clock_now).as_millis() as u64);
        let increment = Some(self.config.increment_seconds as u64 * 1000);
        let limits = SearchLimits {
            depth: Some(self.depth),
            wtime: millis(Color::White),
            btime: millis(Color::Black),
            winc: increment,
            binc: increment,
            ..Default::default()
        };
        let generation = self.generation;
        let mut searcher = self.searcher.take().unwrap_or_default();
        let stop = Arc::new(AtomicBool::new(false));
        searcher.stop = stop.clone();
        self.current_stop = Some(stop);
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.selected = None;
        self.message = "Dedbot is thinking...".to_owned();

        std::thread::spawn(move || {
            let result = searcher.search(&mut pos, &limits, |_| {});
            let _ = tx.send((generation, searcher, result));
        });
    }

    fn poll_engine(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.rx.take() else {
            return;
        };
        let now = ctx.input(|input| input.time) as f32;

        match rx.try_recv() {
            Ok((generation, searcher, result)) => {
                if generation == self.generation {
                    self.current_stop = None;
                    self.searcher = Some(searcher);
                    if !self.game_over {
                        if let Some(mv) = result.best_move {
                            self.apply_engine_move(mv, &result, now);
                        } else {
                            self.refresh();
                            self.message = "No legal moves.".to_owned();
                        }
                    }
                }
            }
            Err(TryRecvError::Empty) => {
                self.rx = Some(rx);
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            Err(TryRecvError::Disconnected) => {
                self.current_stop = None;
                self.message = "Engine stopped unexpectedly.".to_owned();
            }
        }
    }

    fn apply_engine_move(&mut self, mv: Move, result: &SearchResult, now: f32) {
        self.apply_move_common(mv, now);
        self.engine_info = format!(
            "depth {}  ·  eval {}  ·  {} nodes  ·  {} ms",
            result.depth,
            format_score(result.score),
            result.nodes,
            result.time_ms
        );
        self.message = format!("Dedbot: {}", move_to_uci(&mv));
    }

    fn apply_human_move(&mut self, mv: Move, now: f32) {
        self.apply_move_common(mv, now);
        self.message = format!("You: {}", move_to_uci(&mv));
    }

    fn apply_move_common(&mut self, mv: Move, now: f32) {
        let before = self.position.clone();
        let material_before = Material::from_position(&before);
        let mover_was_human = before.side == self.human_color;
        self.observer.pre_move(&before, mv);
        self.position.make_move(mv);
        self.move_history.push(mv);
        self.last_move = Some(mv);
        self.last_move_at = now as f64;
        self.selected = None;

        let mut legal_position = self.position.clone();
        let legal_after = generate_legal(&mut legal_position);
        let report = self
            .observer
            .post_move(&before, &self.position, mv, &legal_after);
        let quiet_move = report.as_ref().is_some_and(|report| {
            report.captured.is_none()
                && report.promotion.is_none()
                && !report.check
                && !report.checkmate
                && !report.stalemate
        });

        self.clock
            .press(self.position.side.opposite(), Instant::now());

        if let Some(report) = report {
            self.material = report.material;
            if let Some(captured) = report.captured {
                self.effects.push_capture(
                    now,
                    self.config.effects,
                    captured.square,
                    captured.color,
                    captured.value,
                );
            }
            if report.promotion.is_some() {
                self.effects.push_promotion(
                    now,
                    self.config.effects,
                    mv.to,
                    self.position.side.opposite(),
                );
            }
            if report.checkmate {
                self.effects.push_checkmate(
                    now,
                    self.config.effects,
                    self.position.side.opposite(),
                );
                // Story-mode losing cinematic: DEDBOT gets his sword, the
                // world goes white, and the blade falls on our king.
                if self.position.side.opposite() != self.human_color
                    && self.story_enabled()
                    && self.config.effects
                {
                    // Let his hand finish the mating move first.
                    let delay = if self.config.animations { 1.4 } else { 0.0 };
                    self.finale.start(now + delay);
                }
            }
            let advantage = self.material.advantage(self.human_color);
            let before_advantage = material_before.advantage(self.human_color);
            if advantage != before_advantage {
                self.material_flash = Some((advantage, now));
            }
        } else {
            self.material = Material::from_position(&self.position);
        }

        let events = self.observer.drain_events();
        if self.story_enabled() {
            self.dialogue.handle_events(&events.clone(), now);
            for event in &events {
                self.character.react(*event, now);
            }
        }
        // The hands only replay what the engine has already done.
        let file = screen_file(mv.to, self.human_color);
        if mover_was_human {
            self.hand_anim = None;
            self.character.watch((file as f32 - 3.5) / 3.5, now);
        } else if self.config.animations {
            self.hand_anim = Some(Choreography::new(
                &before.board,
                &self.position.board,
                mv,
                file >= 4,
                now,
            ));
        }
        self.character.note_move(!mover_was_human, now);
        self.refresh();
        if quiet_move && !self.game_over && self.story_enabled() {
            self.dialogue.maybe_filler(now, self.position.fullmove);
        }
    }

    fn on_square_click(&mut self, sq: u8, now: f32) {
        if !self.is_human_turn(now) {
            return;
        }

        if let Some(from) = self.selected {
            if from == sq {
                self.selected = None;
                return;
            }
            if let Some(mv) = self
                .legal
                .iter()
                .copied()
                .filter(|m| m.from == from && m.to == sq)
                .max_by_key(|m| m.promo)
            {
                self.apply_human_move(mv, now);
                return;
            }
        }

        if self.own_piece_at(sq) {
            self.selected = Some(sq);
        } else {
            self.selected = None;
        }
    }

    fn check_clock(&mut self, now: f32) {
        if self.game_over {
            return;
        }
        let flagged = self
            .clock
            .tick(Instant::now())
            .or_else(|| self.clock.flagged_side());
        if let Some(flagged) = flagged {
            self.game_over = true;
            self.clock.stop();
            if flagged == self.human_color {
                self.status = "You ran out of time. Dedbot wins.".to_owned();
                if self.story_enabled() {
                    self.dialogue.handle_event(GameEvent::TimeoutDedbotWins, now);
                    self.character.react(GameEvent::TimeoutDedbotWins, now);
                }
            } else {
                self.status = "Dedbot ran out of time. You win.".to_owned();
                if self.story_enabled() {
                    self.dialogue.handle_event(GameEvent::TimeoutHumanWins, now);
                    self.character.react(GameEvent::TimeoutHumanWins, now);
                }
            }
            if let Some(stop) = self.current_stop.take() {
                stop.store(true, Ordering::SeqCst);
            }
            self.rx = None;
        }
    }

    fn own_piece_at(&self, sq: u8) -> bool {
        let code = self.position.board[sq as usize];
        code != 0 && code_color(code) == self.position.side
    }

    fn draw_game_stage(&mut self, ui: &mut egui::Ui, now: f32) {
        let avail = ui.available_rect_before_wrap();
        let layout = StageLayout::new(avail, self.story_enabled());
        let board = layout.board;

        draw_falling_stars(ui.painter(), avail, now as f64);
        if self.position.in_check(self.position.side) && self.position.side == self.human_color {
            draw_check_glow(ui.painter(), avail, board, now as f64);
        }

        if self.hand_anim.as_ref().is_some_and(|anim| anim.finished(now)) {
            self.hand_anim = None;
        }
        // Death's body goes down first, so the board hides the rest of him.
        let pose = self.character.pose_at(now);
        let figure = layout.figure().posed(&pose);
        paint_torso(ui.painter(), figure, &pose);

        let scene = self.death_scene(board, figure, &pose, now);
        let size = layout.cell() * 1.05;
        let arms = |painter: &egui::Painter| {
            for (i, (point, grip)) in scene.hands.into_iter().enumerate() {
                let right = i == 1;
                let shoulder = figure.shoulder(&pose, right);
                paint_arm(painter, figure, shoulder, point, grip, right, size);
            }
        };
        // The spread cloak hangs behind the board.
        for (i, (point, _)) in scene.hands.into_iter().enumerate() {
            let right = i == 1;
            let shoulder = figure.shoulder(&pose, right);
            let (elbow, wrist) = arm_joints(figure, shoulder, point, right, size);
            paint_drape(ui.painter(), figure, [shoulder, elbow, wrist], right, pose.raise);
        }
        // Beaten, his arms drop behind the table.
        let beaten = pose.slump > 0.3 && self.hand_anim.is_none();
        if beaten {
            arms(ui.painter());
        }
        self.draw_board_at(ui, board, &scene.board, now);

        // Arms and hands are painted over the board, rooted in his shoulders.
        if let Some((code, pos)) = scene.carried {
            draw_piece(ui.painter(), pos, layout.cell(), code);
        }
        if !beaten {
            arms(ui.painter());
        }

        if let Some(box_rect) = layout.dialogue {
            ui.painter().rect_filled(box_rect, 6.0, Color32::from_rgb(14, 14, 16));
            ui.painter().rect_stroke(
                box_rect,
                6.0,
                Stroke::new(1.0, Color32::from_rgb(86, 86, 92)),
                StrokeKind::Inside,
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new().max_rect(box_rect.shrink2(Vec2::new(12.0, 8.0))),
            );
            self.dedbot_panel(&mut child, now);
        }
    }

    /// Where both hands are and which pieces stand on the board right now.
    fn death_scene(&self, board: Rect, figure: Figure, pose: &Pose, now: f32) -> DeathScene {
        let cell = board.width() / 8.0;
        let reach = pose.raise.clamp(0.0, 1.0);
        let chin = pose.chin.clamp(0.0, 1.0);
        let slump = pose.slump.clamp(0.0, 1.0);

        // Resting beside the board; reactions move the hands from there.
        let rest = |right: bool| {
            let side = if right { 1.0 } else { -1.0 };
            let mut p = Pos2::new(
                board.center().x + side * (board.width() / 2.0 + cell * 0.85),
                board.top() + board.height() * 0.40,
            );
            let raised = figure.shoulder(pose, right) + Vec2::new(side * 0.75, -0.50) * figure.unit;
            p += (raised - p) * reach;
            if !right {
                let jaw = figure.head(pose) + Vec2::new(-0.06, 0.34) * figure.unit;
                p += (jaw - p) * chin * (1.0 - reach);
            }
            p.y += slump * board.height() * 0.45;
            p
        };
        let idle = 0.1 + 0.5 * pose.brow.max(0.0);
        let mut scene = DeathScene {
            hands: [(rest(false), idle), (rest(true), idle)],
            carried: None,
            board: self.position.board,
        };

        if let Some(anim) = &self.hand_anim {
            let side = anim.right_hand as usize;
            let frame = anim.frame(now, scene.hands[side].0, cell * 0.45, |spot| match spot {
                Spot::Square(sq) => square_rect(sq, board, cell, self.human_color).center(),
                Spot::Aside => Pos2::new(
                    if anim.right_hand { board.right() + cell * 0.8 } else { board.left() - cell * 0.8 },
                    board.top() + cell * 1.5,
                ),
            });
            scene.hands[side] = (frame.hand - Vec2::new(0.0, cell * 0.14 * frame.grip), frame.grip);
            scene.carried = frame.carried;
            scene.board = frame.board;
        }
        scene
    }

    fn draw_board_at(&mut self, ui: &mut egui::Ui, board_rect: Rect, pieces: &[u8; 64], now_f32: f32) {
        let cell = board_rect.width() / 8.0;
        let response = ui.interact(
            board_rect,
            ui.scope_id().with("dedbot_board"),
            Sense::click(),
        );

        let now = now_f32 as f64;
        // Falling background stars animate even when nothing else moves.
        ui.ctx().request_repaint_after(Duration::from_millis(50));
        if (self.last_move.is_some() && now - self.last_move_at < 2.0)
            || self.position.in_check(self.position.side)
            || self.effects.is_active()
            || self.material_flash.is_some()
            || self.hand_anim.is_some()
            || self.character.defeat_anim_active(now_f32)
        {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }

        let checked = self
            .position
            .in_check(self.position.side)
            .then_some(self.position.side);
        let hover_sq = response
            .hover_pos()
            .and_then(|p| screen_to_square(p, board_rect, cell, self.human_color));
        let check_sq = checked.map(|side| self.position.king_square(side));

        draw_board_frame(ui.painter(), board_rect);
        let painter = ui.painter_at(board_rect);

        for sq in 0..64u8 {
            let rect = square_rect(sq, board_rect, cell, self.human_color);
            let light = (sq + (sq >> 3)) % 2 == 1;
            let base = if light { LIGHT_SQUARE } else { DARK_SQUARE };
            painter.rect_filled(rect, 0.0, base);

            if self.last_move.is_some_and(|m| m.from == sq || m.to == sq) {
                let age = (now - self.last_move_at) as f32;
                let alpha = if age < 2.0 {
                    0.18 + 0.12 * ((age * 8.0).sin() * 0.5 + 0.5)
                } else {
                    0.22
                };
                let tint = Color32::from_rgba_unmultiplied(220, 216, 206, (alpha * 255.0) as u8);
                painter.rect_filled(rect, 0.0, tint);
            }

            if self.selected == Some(sq) {
                painter.rect_filled(rect, 0.0, SELECTED);
                painter.rect_stroke(
                    rect.shrink(1.0),
                    0.0,
                    Stroke::new(2.0, Color32::from_rgb(140, 220, 255)),
                    StrokeKind::Inside,
                );
            } else if hover_sq == Some(sq) && self.is_human_turn(now_f32) {
                painter.rect_filled(rect, 0.0, HOVER);
            }

            if check_sq == Some(sq) {
                let pulse = ((now * 6.0).sin() * 0.5 + 0.5) as f32;
                let tint = Color32::from_rgba_unmultiplied(
                    255,
                    58,
                    52,
                    (CHECK.a() as f32 * (0.65 + 0.35 * pulse)) as u8,
                );
                painter.rect_filled(rect, 0.0, tint);
            }

            if let Some(from) = self.selected {
                if self.legal.iter().any(|m| m.from == from && m.to == sq) {
                    if self.position.board[sq as usize] != 0 {
                        painter.circle_stroke(
                            rect.center(),
                            cell * 0.45,
                            Stroke::new(cell * 0.05, LEGAL_CAPTURE),
                        );
                    } else {
                        painter.circle_filled(rect.center(), cell * 0.12, LEGAL_DOT);
                    }
                }
            }
        }

        if let Some(mv) = self.last_move {
            let from = square_rect(mv.from, board_rect, cell, self.human_color).center();
            let to = square_rect(mv.to, board_rect, cell, self.human_color).center();
            painter.line_segment(
                [from, to],
                Stroke::new(
                    cell * 0.08,
                    Color32::from_rgba_unmultiplied_const(255, 205, 60, 70),
                ),
            );
        }

        draw_coordinates(&painter, board_rect, cell, self.human_color);

        for sq in 0..64u8 {
            let code = pieces[sq as usize];
            if code != 0 {
                let rect = square_rect(sq, board_rect, cell, self.human_color);
                draw_piece(&painter, rect.center(), cell, code);
            }
        }

        self.effects.draw(
            ui.painter(),
            board_rect,
            self.human_color == Color::White,
            now_f32,
        );

        if let Some((value, started_at)) = self.material_flash {
            let age = now_f32 - started_at;
            if age < 1.6 {
                let alpha = (1.0 - age / 1.6).clamp(0.0, 1.0);
                let color = if value > 0 {
                    Color32::from_rgb(250, 218, 132)
                } else if value < 0 {
                    Color32::from_rgb(255, 120, 100)
                } else {
                    Color32::WHITE
                };
                painter.text(
                    board_rect.center_top() + Vec2::new(0.0, cell * 0.58),
                    Align2::CENTER_CENTER,
                    format!("{value:+}"),
                    FontId::proportional(cell * 0.42),
                    color.gamma_multiply(alpha),
                );
            } else {
                self.material_flash = None;
            }
        }

        if response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                if let Some(sq) = screen_to_square(pos, board_rect, cell, self.human_color) {
                    self.on_square_click(sq, now_f32);
                }
            }
        }
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        let human_remaining = self.clock.remaining(self.human_color, now);
        let dedbot_remaining = self.clock.remaining(self.human_color.opposite(), now);
        let human_material = self.material.for_color(self.human_color);
        let dedbot_material = self.material.for_color(self.human_color.opposite());
        let advantage = self.material.advantage(self.human_color);
        let human_color = if self.clock.flagged_side() == Some(self.human_color) {
            CHECK_TEXT
        } else {
            Color32::WHITE
        };
        let dedbot_color = if self.clock.flagged_side() == Some(self.human_color.opposite()) {
            CHECK_TEXT
        } else {
            Color32::WHITE
        };
        let game_clock_now = ui.input(|input| input.time) as f32;

        egui::Panel::right("controls")
            .resizable(false)
            .exact_size(286.0)
            .frame(
                egui::Frame::default()
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::same(18)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.heading(egui::RichText::new("THE SEVENTH GAME").size(21.0).strong().color(ACCENT));
                        ui.label(egui::RichText::new("Play a while with Death.").small().color(MUTED));

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("You").small().color(human_color));
                            ui.add_space(4.0);
                            ui.monospace(
                                egui::RichText::new(format_time(human_remaining))
                                    .size(18.0)
                                    .color(human_color),
                            );
                            if self.clock.is_active(self.human_color) {
                                ui.label(egui::RichText::new("active").small().color(ACCENT));
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("DEATH").small().color(dedbot_color));
                            ui.add_space(4.0);
                            ui.monospace(
                                egui::RichText::new(format_time(dedbot_remaining))
                                    .size(18.0)
                                    .color(dedbot_color),
                            );
                            if self.clock.is_active(self.human_color.opposite()) {
                                ui.label(egui::RichText::new("active").small().color(ACCENT));
                            }
                        });

                        if !self.clock.is_started() {
                            ui.label(
                                egui::RichText::new("Clock starts after the first move.")
                                    .small()
                                    .color(MUTED),
                            );
                        }

                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Material  You {human_material}  ·  Dedbot {dedbot_material}"
                            ))
                            .small()
                            .color(MUTED),
                        );
                        if advantage != 0 {
                            ui.label(
                                egui::RichText::new(format!("Advantage {advantage:+}"))
                                    .strong()
                                    .color(if advantage > 0 {
                                        Color32::from_rgb(250, 218, 132)
                                    } else {
                                        CHECK_TEXT
                                    }),
                            );
                        } else {
                            ui.label(
                                egui::RichText::new("Material is even.")
                                    .small()
                                    .color(MUTED),
                            );
                        }

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(8.0);
                        let in_check = self.position.in_check(self.position.side);
                        let status_color = if self.game_over {
                            ACCENT
                        } else if in_check {
                            CHECK_TEXT
                        } else {
                            Color32::WHITE
                        };
                        if in_check {
                            ui.label(
                                egui::RichText::new("CHECK")
                                    .size(12.0)
                                    .strong()
                                    .color(CHECK_TEXT),
                            );
                        }
                        ui.label(
                            egui::RichText::new(&self.status)
                                .size(20.0)
                                .strong()
                                .color(status_color),
                        );
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(&self.message).italics().color(MUTED));
                        if self.rx.is_some() {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(egui::RichText::new("thinking...").small().color(MUTED));
                                if ui.small_button("Stop").clicked() {
                                    if let Some(stop) = self.current_stop.clone() {
                                        stop.store(true, Ordering::SeqCst);
                                    }
                                    self.message = "Stopping...".to_owned();
                                }
                            });
                        }

                        if !self.engine_info.is_empty() {
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new(&self.engine_info).small().color(MUTED));
                        }

                        ui.add_space(14.0);
                        ui.separator();
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            ui.label("Mode");
                            if ui
                                .selectable_label(self.config.mode == GameMode::Story, "Story")
                                .clicked()
                                && self.config.mode != GameMode::Story
                            {
                                self.choose_mode(GameMode::Story, game_clock_now);
                            }
                            if ui
                                .selectable_label(
                                    self.config.mode == GameMode::FreePlay,
                                    "Free play",
                                )
                                .clicked()
                                && self.config.mode != GameMode::FreePlay
                            {
                                self.choose_mode(GameMode::FreePlay, game_clock_now);
                            }
                        });
                        if self.config.mode == GameMode::FreePlay {
                            ui.label(
                                egui::RichText::new("No voices, no opening gate. Just chess.")
                                    .small()
                                    .color(MUTED),
                            );
                        }

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label("Play as");
                            if ui
                                .selectable_label(self.human_color == Color::White, "White")
                                .clicked()
                                && self.human_color != Color::White
                            {
                                self.human_color = Color::White;
                                self.reset_game_at(game_clock_now);
                            }
                            if ui
                                .selectable_label(self.human_color == Color::Black, "Black")
                                .clicked()
                                && self.human_color != Color::Black
                            {
                                self.human_color = Color::Black;
                                self.reset_game_at(game_clock_now);
                            }
                        });

                        ui.add_space(8.0);
                        ui.add(egui::Slider::new(&mut self.depth, 1..=12).text("engine depth"));

                        ui.add_space(8.0);
                        ui.collapsing("Voice & effects", |ui| {
                            ui.checkbox(&mut self.config.dedbot_dialogue, "Dedbot dialogue");
                            ui.checkbox(&mut self.config.backteller, "Backteller");
                            ui.checkbox(&mut self.config.animations, "Animations");
                            ui.checkbox(&mut self.config.effects, "Effects");
                            ui.add(
                                egui::Slider::new(&mut self.config.dialogue_speed, 8.0..=120.0)
                                    .text("text speed"),
                            );
                            ui.add(
                                egui::Slider::new(&mut self.config.dialogue_cooldown, 0.0..=30.0)
                                    .text("event cooldown"),
                            );
                        });

                        ui.collapsing("Time control", |ui| {
                            ui.add(
                                egui::Slider::new(&mut self.config.time_minutes, 1..=120)
                                    .text("minutes"),
                            );
                            ui.add(
                                egui::Slider::new(&mut self.config.increment_seconds, 0..=60)
                                    .text("increment"),
                            );
                            ui.label(
                                egui::RichText::new("Applies on the next game.")
                                    .small()
                                    .color(MUTED),
                            );
                        });

                        ui.add_space(10.0);
                        if ui
                            .add_sized(
                                [ui.available_width(), 36.0],
                                egui::Button::new(egui::RichText::new("New game").strong()),
                            )
                            .clicked()
                        {
                            self.reset_game_at(game_clock_now);
                        }
                        if ui
                            .add_sized(
                                [ui.available_width(), 30.0],
                                egui::Button::new(egui::RichText::new("Main menu")),
                            )
                            .clicked()
                        {
                            self.to_welcome();
                        }

                        ui.add_space(12.0);
                        ui.collapsing("Move history", |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(150.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if self.move_history.is_empty() {
                                        ui.label(
                                            egui::RichText::new("No moves yet.")
                                                .small()
                                                .color(MUTED),
                                        );
                                    }
                                    for (index, pair) in self.move_history.chunks(2).enumerate() {
                                        let white = move_to_uci(&pair[0]);
                                        let black =
                                            pair.get(1).map(move_to_uci).unwrap_or_default();
                                        ui.monospace(format!(
                                            "{:>2}. {:<5} {}",
                                            index + 1,
                                            white,
                                            black
                                        ));
                                    }
                                });
                        });

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(
                                "Click a piece, then a highlighted square. Promotion auto-queens.",
                            )
                            .small()
                            .color(MUTED),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new("The Seventh Game  ·  zero-dependency engine")
                                .small()
                                .color(MUTED),
                        );
                    });
            });
    }


    fn intro_screen(&mut self, ui: &mut egui::Ui, now: f32) {
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(10, 10, 12)))
            .show(ui, |ui| {
                let rect = ui.available_rect_before_wrap();
                let painter = ui.painter_at(rect);
                let t = self.intro.elapsed(now);
                paint_intro(&painter, rect, t);

                painter.text(
                    Pos2::new(rect.center().x, rect.bottom() - 14.0),
                    Align2::CENTER_CENTER,
                    "Click / Enter / Space to continue · Esc to skip",
                    FontId::proportional(13.0),
                    MUTED,
                );

                let clicked = ui.interact(rect, ui.scope_id().with("intro_click"), Sense::click()).clicked();
                let (skip, next) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::Escape),
                        i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space),
                    )
                });
                if skip || t >= INTRO_END {
                    self.screen = Screen::Game;
                    self.reset_game_at(now);
                } else if clicked || next {
                    self.intro.advance(now);
                }
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            });
    }
    fn welcome_screen(&mut self, ui: &mut egui::Ui, now: f32) {
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(BACKGROUND))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    let size = 180.0;
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
                    self.character.paint(ui.painter(), rect, now);
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("THE SEVENTH GAME").size(46.0).strong().color(ACCENT));
                    ui.label(egui::RichText::new("A game of chess with Death.").size(16.0).color(MUTED));
                    ui.add_space(22.0);
                    let columns_width = 240.0 * 2.0 + 18.0;
                    let lead = ((ui.available_width() - columns_width) / 2.0).max(0.0);
                    ui.horizontal(|ui| {
                        ui.add_space(lead);
                        ui.spacing_mut().item_spacing = egui::vec2(18.0, 0.0);
                        ui.vertical(|ui| {
                            if ui.add_sized([240.0, 86.0], egui::Button::new(egui::RichText::new("STORY MODE").size(22.0).strong())).clicked() {
                                self.choose_mode(GameMode::Story, now);
                            }
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new("A cinematic arrival.\nDeath speaks across the board.").small().color(MUTED));
                        });
                        ui.vertical(|ui| {
                            if ui.add_sized([240.0, 86.0], egui::Button::new(egui::RichText::new("FREE PLAY").size(22.0).strong())).clicked() {
                                self.choose_mode(GameMode::FreePlay, now);
                            }
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new("No voices, no opening gate.\nOnly the board.").small().color(MUTED));
                        });
                    });
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        let lead = ((ui.available_width() - 220.0) / 2.0).max(0.0);
                        ui.add_space(lead);
                        ui.label("Play as");
                        if ui.selectable_label(self.human_color == Color::White, "White").clicked() { self.human_color = Color::White; }
                        if ui.selectable_label(self.human_color == Color::Black, "Black").clicked() { self.human_color = Color::Black; }
                    });
                });
            });
    }

    fn dedbot_panel(&self, ui: &mut egui::Ui, now: f32) {
        ui.horizontal(|ui| {
            self.character.draw(ui, 66.0, now);
            ui.add_space(10.0);
            ui.vertical(|ui| {
                self.dialogue.draw_dedbot(ui, &self.config, now);
            });
        });
    }

    fn backteller_panel(&self, ui: &mut egui::Ui, now: f32) {
        egui::Panel::bottom("backteller_voice")
            .resizable(false)
            .exact_size(76.0)
            .frame(
                egui::Frame::default()
                    .fill(PANEL_BG)
                    .inner_margin(egui::Margin::symmetric(18, 10)),
            )
            .show(ui, |ui| {
                self.dialogue.draw_backteller(ui, &self.config, now);
            });
    }
}

impl eframe::App for DedbotApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

impl DedbotApp {
    fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let now_f32 = now as f32;
        if self.last_move_at == 0.0 && self.last_move.is_some() {
            self.last_move_at = now;
        }

        self.poll_engine(&ctx);
        self.check_clock(now_f32);
        self.maybe_start_engine(now_f32);
        self.character
            .set_speaking(self.dialogue.death_speaking(now_f32));
        self.character
            .update(now_f32, self.position.fullmove, self.game_over, self.rx.is_some() && self.position.side != self.human_color);
        if self.clock.active_side().is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        let (dedbot_voice, backteller_voice) = self.effective_voices();
        self.dialogue.set_enabled(dedbot_voice, backteller_voice);
        self.dialogue.set_cooldown(self.config.dialogue_cooldown);
        self.dialogue.update(
            now_f32,
            self.config.animations,
            dedbot_voice,
            backteller_voice,
            self.config.dialogue_speed,
        );
        if self.dialogue.is_animating() || self.dialogue.has_pending() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        self.effects.update(now_f32);

        if self.screen == Screen::Welcome {
            self.welcome_screen(ui, now_f32);
            return;
        }
        if self.screen == Screen::Intro {
            self.intro_screen(ui, now_f32);
            return;
        }

        let config_before = self.config.clone();
        self.side_panel(ui);
        if self.config != config_before {
            self.config.save();
        }
        if self.story_enabled() {
            self.backteller_panel(ui, now_f32);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(BACKGROUND))
            .show(ui, |ui| {
                self.draw_game_stage(ui, now_f32);
            });

        // Checkmate cinematic, over everything, until it ends.
        if self.finale.is_active() {
            ctx.request_repaint_after(Duration::from_millis(16));
            let painter = ctx.layer_painter(egui::LayerId {
                order: egui::Order::Foreground,
                id: egui::Id::unique("dedbot_finale"),
            });
            let screen_rect = ctx.viewport_rect();
            if !self.finale.draw(&painter, screen_rect, now_f32) {
                self.finale.clear();
            }
        }
    }
}

fn clock_times(config: &GuiConfig) -> (Duration, Duration) {
    (
        Duration::from_secs(config.time_minutes as u64 * 60),
        Duration::from_secs(config.increment_seconds as u64),
    )
}

fn piece_code(color: Color, kind: PieceType) -> u8 {
    let base = if color == Color::Black { 6 } else { 0 };
    base + kind.index() as u8 + 1
}

fn format_score(score: i32) -> String {
    const MATE_THRESHOLD: i32 = 290_000;
    if score.abs() >= MATE_THRESHOLD {
        let plies = 300_000 - score.abs();
        let moves = ((plies + 1) / 2).max(1);
        if score > 0 {
            format!("mate in {moves}")
        } else {
            format!("mated in {moves}")
        }
    } else {
        format!("{:+.2}", score as f32 / 100.0)
    }
}

fn draw_board_frame(painter: &egui::Painter, board: Rect) {
    let outer = board.expand(9.0);
    painter.rect_filled(
        outer.translate(Vec2::new(0.0, 5.0)),
        14.0,
        Color32::from_black_alpha(85),
    );
    painter.rect_filled(outer, 12.0, Color32::from_rgb(35, 28, 23));
    painter.rect_stroke(
        outer,
        12.0,
        Stroke::new(1.5, Color32::from_rgb(105, 76, 48)),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        board.expand(1.0),
        2.0,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 221, 168, 48)),
        StrokeKind::Inside,
    );
}

/// Subtle stars drifting down the panel background: low alpha, small
/// four-point sparkles, fading in/out at the top and bottom edges.
fn draw_falling_stars(painter: &egui::Painter, panel: Rect, time: f64) {
    for i in 0..26u32 {
        let x_frac = ((i as f32) * 0.618_034).fract();
        let speed = 0.55 + ((i * 37) % 10) as f32 * 0.07;
        let phase = ((i * 53) % 97) as f64 / 97.0;
        let cycle = (time * 0.018 * speed as f64 + phase).fract() as f32;
        let x = panel.left() + (0.02 + 0.96 * x_frac) * panel.width();
        let y = panel.top() + cycle * panel.height();
        let fade = (cycle * std::f32::consts::PI).sin();
        let twinkle = 0.7 + 0.3 * (time * 2.0 + i as f64 * 1.7).sin() as f32;
        let alpha = (52.0 * fade * twinkle).clamp(0.0, 70.0) as u8;
        if alpha < 6 {
            continue;
        }
        let r = 2.0 + ((i * 29) % 5) as f32 * 0.5;
        let color = Color32::from_rgba_unmultiplied(255, 242, 205, alpha);
        painter.line_segment(
            [Pos2::new(x, y - r * 2.4), Pos2::new(x, y + r * 2.4)],
            Stroke::new(r * 0.45, color),
        );
        painter.line_segment(
            [Pos2::new(x - r * 1.5, y), Pos2::new(x + r * 1.5, y)],
            Stroke::new(r * 0.40, color.gamma_multiply(0.7)),
        );
        painter.circle_filled(Pos2::new(x, y), r * 0.55, color);
    }
}

/// Danger light rising from behind the player's side of the board, with a few
/// embers. Drawn before the board, so it never covers pieces or faces.
fn draw_check_glow(painter: &egui::Painter, panel: Rect, board: Rect, time: f64) {
    let painter = painter.with_clip_rect(panel);
    let pulse = 0.85 + 0.15 * (time * 2.4).sin() as f32;
    art::glow(
        &painter,
        Pos2::new(board.center().x, board.bottom()),
        Vec2::new(board.width() * 0.95, board.height() * 0.55),
        Color32::from_rgba_unmultiplied(150, 18, 24, (150.0 * pulse) as u8),
    );
    for i in 0..28 {
        let across = (i as f32 * 0.618_034).fract();
        let rise = ((time * (0.16 + 0.015 * (i % 5) as f64) + i as f64 * 0.37) % 1.0) as f32;
        let sway = (time as f32 * 1.7 + i as f32).sin() * 5.0;
        let pos = Pos2::new(
            board.left() + (across * 1.5 - 0.25) * board.width() + sway,
            board.bottom() + board.height() * (0.08 - rise * 0.42),
        );
        let alpha = ((1.0 - rise) * 170.0 * pulse) as u8;
        painter.circle_filled(pos, 1.0 + (i % 3) as f32 * 0.6, Color32::from_rgba_unmultiplied(236, 104, 60, alpha));
    }
}

struct PieceArt<'a> {
    painter: &'a egui::Painter,
    center: Pos2,
    scale: f32,
    fill: Color32,
    light: Color32,
    shade: Color32,
    outline: Color32,
    accent: Color32,
    highlight: Color32,
}

impl<'a> PieceArt<'a> {
    fn new(painter: &'a egui::Painter, center: Pos2, cell: f32, color: Color) -> Self {
        let (fill, light, shade, outline, accent, highlight) = if color == Color::White {
            (
                Color32::from_rgb(242, 232, 214),
                Color32::from_rgb(255, 249, 236),
                Color32::from_rgb(194, 176, 146),
                Color32::from_rgb(57, 43, 31),
                Color32::from_rgb(176, 128, 60),
                Color32::from_rgba_unmultiplied(255, 255, 255, 78),
            )
        } else {
            (
                Color32::from_rgb(39, 40, 47),
                Color32::from_rgb(74, 76, 88),
                Color32::from_rgb(18, 19, 24),
                Color32::from_rgb(8, 9, 13),
                Color32::from_rgb(216, 174, 90),
                Color32::from_rgba_unmultiplied(154, 172, 204, 58),
            )
        };

        Self {
            painter,
            center,
            scale: cell * 0.82,
            fill,
            light,
            shade,
            outline,
            accent,
            highlight,
        }
    }

    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.center + Vec2::new(x * self.scale, y * self.scale)
    }

    fn stroke(&self) -> Stroke {
        Stroke::new(self.scale * 0.020, self.outline)
    }

    fn thin_stroke(&self, color: Color32, width: f32) -> Stroke {
        Stroke::new(self.scale * width, color)
    }

    fn poly(&self, points: &[(f32, f32)], fill: Color32, stroke: Stroke) {
        let points = points.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter
            .add(egui::Shape::convex_polygon(points, fill, stroke));
    }

    fn ell(&self, x: f32, y: f32, rx: f32, ry: f32, fill: Color32) {
        self.painter.add(egui::Shape::ellipse_filled(
            self.p(x, y),
            Vec2::new(rx * self.scale, ry * self.scale),
            fill,
        ));
    }

    fn ell_stroke(&self, x: f32, y: f32, rx: f32, ry: f32) {
        self.painter.add(egui::Shape::ellipse_stroke(
            self.p(x, y),
            Vec2::new(rx * self.scale, ry * self.scale),
            self.stroke(),
        ));
    }

    fn circle(&self, x: f32, y: f32, radius: f32, fill: Color32) {
        self.painter
            .circle_filled(self.p(x, y), radius * self.scale, fill);
    }

    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, stroke: Stroke) {
        self.painter
            .line_segment([self.p(x1, y1), self.p(x2, y2)], stroke);
    }

    fn contour(&self, points: &[(f32, f32)]) {
        let points = points.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.painter.add(egui::Shape::line(points, self.stroke()));
    }

    fn base(&self) {
        self.ell(0.0, 0.45, 0.36, 0.10, Color32::from_black_alpha(68));
        self.ell(0.0, 0.415, 0.335, 0.085, self.shade);
        self.poly(
            &[(-0.33, 0.35), (-0.30, 0.415), (0.30, 0.415), (0.33, 0.35)],
            self.fill,
            self.stroke(),
        );
        self.ell(0.0, 0.35, 0.33, 0.062, self.fill);
        self.ell_stroke(0.0, 0.35, 0.33, 0.062);
        self.ell(0.0, 0.328, 0.255, 0.038, self.light);
        self.line(
            -0.275,
            0.392,
            0.275,
            0.392,
            self.thin_stroke(self.shade, 0.012),
        );
    }

    fn sheen(&self, points: &[(f32, f32)]) {
        self.poly(points, self.highlight, Stroke::NONE);
    }

    fn pawn(&self) {
        self.base();
        self.poly(
            &[(-0.15, 0.34), (-0.11, 0.065), (0.11, 0.065), (0.15, 0.34)],
            self.fill,
            self.stroke(),
        );
        self.ell(0.0, 0.06, 0.13, 0.044, self.fill);
        self.ell_stroke(0.0, 0.06, 0.13, 0.044);
        self.ell(0.0, -0.105, 0.145, 0.145, self.fill);
        self.ell_stroke(0.0, -0.105, 0.145, 0.145);
        self.ell(-0.048, -0.152, 0.052, 0.042, self.light);
        self.sheen(&[
            (-0.072, 0.30),
            (-0.055, 0.10),
            (-0.032, 0.10),
            (-0.048, 0.30),
        ]);
    }

    fn rook(&self) {
        self.base();
        self.poly(
            &[(-0.21, 0.34), (-0.18, -0.045), (0.18, -0.045), (0.21, 0.34)],
            self.fill,
            self.stroke(),
        );
        self.ell(0.0, 0.30, 0.20, 0.040, self.light);
        self.poly(
            &[
                (-0.255, -0.14),
                (-0.255, -0.045),
                (0.255, -0.045),
                (0.255, -0.14),
            ],
            self.fill,
            self.stroke(),
        );
        for x in [-0.195, -0.065, 0.065, 0.195] {
            self.poly(
                &[
                    (x - 0.055, -0.305),
                    (x + 0.055, -0.305),
                    (x + 0.055, -0.125),
                    (x - 0.055, -0.125),
                ],
                self.fill,
                self.stroke(),
            );
        }
        self.line(-0.16, 0.12, 0.16, 0.12, self.thin_stroke(self.shade, 0.012));
        self.line(
            -0.18,
            0.235,
            0.18,
            0.235,
            self.thin_stroke(self.shade, 0.012),
        );
        self.sheen(&[
            (-0.12, 0.30),
            (-0.10, -0.01),
            (-0.06, -0.01),
            (-0.075, 0.30),
        ]);
    }

    fn knight(&self) {
        self.base();
        self.poly(
            &[(-0.165, 0.34), (-0.15, -0.10), (0.10, -0.10), (0.095, 0.34)],
            self.fill,
            Stroke::NONE,
        );
        self.poly(
            &[
                (-0.15, -0.10),
                (-0.175, -0.25),
                (-0.13, -0.35),
                (0.0, -0.22),
                (0.12, -0.10),
                (0.10, -0.04),
            ],
            self.fill,
            Stroke::NONE,
        );
        self.poly(
            &[
                (-0.175, -0.15),
                (-0.18, -0.28),
                (-0.13, -0.35),
                (-0.07, -0.385),
                (0.08, -0.355),
                (0.17, -0.265),
                (0.12, -0.14),
                (0.0, -0.10),
            ],
            self.fill,
            Stroke::NONE,
        );
        self.poly(
            &[
                (0.08, -0.30),
                (0.25, -0.285),
                (0.305, -0.23),
                (0.295, -0.155),
                (0.17, -0.13),
                (0.08, -0.18),
            ],
            self.fill,
            Stroke::NONE,
        );
        self.poly(
            &[(0.02, -0.15), (0.25, -0.115), (0.16, -0.09), (-0.01, -0.11)],
            self.fill,
            Stroke::NONE,
        );
        self.poly(
            &[(0.12, -0.14), (0.25, -0.115), (0.10, -0.06)],
            self.fill,
            Stroke::NONE,
        );
        self.poly(
            &[(-0.11, -0.29), (-0.08, -0.44), (-0.02, -0.33)],
            self.fill,
            Stroke::NONE,
        );
        self.poly(
            &[(0.01, -0.33), (0.06, -0.44), (0.10, -0.30)],
            self.fill,
            Stroke::NONE,
        );
        self.poly(
            &[(-0.18, -0.06), (-0.22, 0.02), (-0.15, 0.02)],
            self.shade,
            Stroke::NONE,
        );
        self.poly(
            &[(-0.19, 0.06), (-0.22, 0.14), (-0.15, 0.12)],
            self.shade,
            Stroke::NONE,
        );
        self.poly(
            &[(-0.18, 0.18), (-0.20, 0.26), (-0.14, 0.24)],
            self.shade,
            Stroke::NONE,
        );
        self.contour(&[
            (-0.17, 0.34),
            (-0.16, 0.10),
            (-0.16, -0.10),
            (-0.18, -0.25),
            (-0.13, -0.35),
            (-0.08, -0.39),
            (-0.06, -0.49),
            (-0.01, -0.39),
            (0.01, -0.38),
            (0.05, -0.47),
            (0.10, -0.36),
            (0.16, -0.30),
            (0.25, -0.29),
            (0.31, -0.23),
            (0.30, -0.15),
            (0.25, -0.115),
            (0.16, -0.10),
            (0.10, -0.06),
            (0.10, 0.34),
        ]);
        self.circle(0.068, -0.282, 0.018, self.outline);
        self.circle(0.271, -0.202, 0.012, self.outline);
        self.line(
            0.20,
            -0.145,
            0.29,
            -0.155,
            self.thin_stroke(self.shade, 0.010),
        );
        self.line(
            0.05,
            -0.135,
            0.16,
            -0.12,
            self.thin_stroke(self.shade, 0.010),
        );
        self.sheen(&[
            (-0.105, 0.29),
            (-0.09, 0.03),
            (-0.055, 0.02),
            (-0.065, 0.29),
        ]);
    }

    fn bishop(&self) {
        self.base();
        self.poly(
            &[(-0.14, 0.34), (-0.10, 0.025), (0.10, 0.025), (0.14, 0.34)],
            self.fill,
            self.stroke(),
        );
        self.ell(0.0, 0.025, 0.13, 0.040, self.fill);
        self.ell_stroke(0.0, 0.025, 0.13, 0.040);
        self.ell(0.0, -0.055, 0.15, 0.045, self.fill);
        self.ell_stroke(0.0, -0.055, 0.15, 0.045);
        self.poly(
            &[
                (-0.16, -0.07),
                (-0.13, -0.22),
                (0.0, -0.43),
                (0.13, -0.22),
                (0.16, -0.07),
                (0.0, 0.0),
            ],
            self.fill,
            self.stroke(),
        );
        self.circle(0.0, -0.43, 0.025, self.accent);
        self.line(
            0.0,
            -0.34,
            0.055,
            -0.15,
            self.thin_stroke(self.accent, 0.022),
        );
        self.sheen(&[
            (-0.075, 0.30),
            (-0.055, 0.055),
            (-0.028, 0.055),
            (-0.045, 0.30),
        ]);
    }

    fn queen(&self) {
        self.base();
        self.poly(
            &[(-0.18, 0.34), (-0.12, 0.025), (0.12, 0.025), (0.18, 0.34)],
            self.fill,
            self.stroke(),
        );
        self.ell(0.0, 0.015, 0.155, 0.043, self.fill);
        self.ell_stroke(0.0, 0.015, 0.155, 0.043);
        self.ell(0.0, -0.06, 0.19, 0.055, self.fill);
        self.ell_stroke(0.0, -0.06, 0.19, 0.055);

        for (x, peak, half) in [
            (-0.20, -0.30, 0.052),
            (-0.10, -0.385, 0.048),
            (0.0, -0.435, 0.044),
            (0.10, -0.385, 0.048),
            (0.20, -0.30, 0.052),
        ] {
            self.poly(
                &[(x - half, -0.12), (x + half, -0.12), (x, peak)],
                self.fill,
                self.stroke(),
            );
            self.circle(x, peak, 0.024, self.accent);
        }

        self.poly(
            &[
                (-0.235, -0.145),
                (-0.235, -0.065),
                (0.235, -0.065),
                (0.235, -0.145),
            ],
            self.fill,
            self.stroke(),
        );
        for x in [-0.12, 0.0, 0.12] {
            self.circle(x, -0.105, 0.018, self.accent);
        }
        self.sheen(&[
            (-0.105, 0.30),
            (-0.075, 0.045),
            (-0.042, 0.045),
            (-0.065, 0.30),
        ]);
    }

    fn king(&self) {
        self.base();
        self.poly(
            &[(-0.19, 0.34), (-0.13, 0.025), (0.13, 0.025), (0.19, 0.34)],
            self.fill,
            self.stroke(),
        );
        self.ell(0.0, 0.015, 0.16, 0.044, self.fill);
        self.ell_stroke(0.0, 0.015, 0.16, 0.044);
        self.ell(0.0, -0.065, 0.20, 0.058, self.fill);
        self.ell_stroke(0.0, -0.065, 0.20, 0.058);

        for (x, peak) in [(-0.17, -0.30), (0.17, -0.30)] {
            self.poly(
                &[(x - 0.055, -0.13), (x + 0.055, -0.13), (x, peak)],
                self.fill,
                self.stroke(),
            );
            self.circle(x, peak, 0.024, self.accent);
        }
        self.poly(
            &[
                (-0.105, -0.13),
                (-0.08, -0.30),
                (0.08, -0.30),
                (0.105, -0.13),
            ],
            self.fill,
            self.stroke(),
        );
        self.poly(
            &[
                (-0.235, -0.145),
                (-0.235, -0.065),
                (0.235, -0.065),
                (0.235, -0.145),
            ],
            self.fill,
            self.stroke(),
        );

        self.poly(
            &[
                (-0.038, -0.46),
                (-0.038, -0.225),
                (0.038, -0.225),
                (0.038, -0.46),
            ],
            self.fill,
            self.stroke(),
        );
        self.poly(
            &[
                (-0.115, -0.365),
                (0.115, -0.365),
                (0.115, -0.302),
                (-0.115, -0.302),
            ],
            self.fill,
            self.stroke(),
        );
        self.poly(
            &[
                (-0.018, -0.438),
                (-0.018, -0.245),
                (0.018, -0.245),
                (0.018, -0.438),
            ],
            self.accent,
            Stroke::NONE,
        );
        self.poly(
            &[
                (-0.092, -0.347),
                (0.092, -0.347),
                (0.092, -0.320),
                (-0.092, -0.320),
            ],
            self.accent,
            Stroke::NONE,
        );
        for x in [-0.13, 0.0, 0.13] {
            self.circle(x, -0.105, 0.017, self.accent);
        }
        self.sheen(&[
            (-0.11, 0.30),
            (-0.08, 0.045),
            (-0.045, 0.045),
            (-0.07, 0.30),
        ]);
    }
}

struct DeathScene {
    /// Left and right: where the fingers are and how closed.
    hands: [(Pos2, f32); 2],
    carried: Option<(u8, Pos2)>,
    board: [u8; 64],
}

/// Death's head and shoulders above the board, his hands at its sides, and
/// his words below it.
struct StageLayout {
    board: Rect,
    headroom: f32,
    dialogue: Option<Rect>,
}

impl StageLayout {
    fn new(avail: Rect, story: bool) -> Self {
        let dialogue_h = if story { 86.0 } else { 0.0 };
        let headroom = avail.height() * 0.31;
        let size = (avail.height() - headroom - dialogue_h - 30.0)
            .min(avail.width() * 0.62)
            .max(200.0);
        let board = Rect::from_min_size(
            Pos2::new(avail.center().x - size / 2.0, avail.top() + headroom),
            Vec2::splat(size),
        );
        let dialogue = story.then(|| {
            let width = (size * 1.25).min(avail.width() - 20.0);
            Rect::from_min_size(
                Pos2::new(board.center().x - width / 2.0, board.bottom() + 16.0),
                Vec2::new(width, dialogue_h),
            )
        });
        Self { board, headroom, dialogue }
    }

    fn cell(&self) -> f32 {
        self.board.width() / 8.0
    }

    fn figure(&self) -> Figure {
        Figure {
            neck: Pos2::new(self.board.center().x, self.board.top() - self.headroom * 0.33),
            unit: self.headroom * 0.74,
            half_shoulders: self.board.width() * 0.40,
            hem: self.board.bottom() - self.board.height() * 0.2,
        }
    }
}

fn screen_file(sq: u8, orientation: Color) -> usize {
    square_to_screen(sq, orientation).0
}

fn square_to_screen(sq: u8, orientation: Color) -> (usize, usize) {
    let file = (sq & 7) as usize;
    let rank = (sq >> 3) as usize;
    match orientation {
        Color::White => (file, 7 - rank),
        Color::Black => (7 - file, rank),
    }
}

fn square_rect(sq: u8, board: Rect, cell: f32, orientation: Color) -> Rect {
    let (col, row) = square_to_screen(sq, orientation);
    Rect::from_min_size(
        board.min + Vec2::new(col as f32 * cell, row as f32 * cell),
        Vec2::splat(cell),
    )
}

fn screen_to_square(pos: Pos2, board: Rect, cell: f32, orientation: Color) -> Option<u8> {
    let col = ((pos.x - board.left()) / cell).floor() as i32;
    let row = ((pos.y - board.top()) / cell).floor() as i32;
    if !(0..8).contains(&col) || !(0..8).contains(&row) {
        return None;
    }
    let (file, rank) = match orientation {
        Color::White => (col, 7 - row),
        Color::Black => (7 - col, row),
    };
    Some((rank * 8 + file) as u8)
}

fn draw_piece(painter: &egui::Painter, center: Pos2, cell: f32, code: u8) {
    let color = code_color(code);
    let kind = code_kind(code);
    let art = PieceArt::new(painter, center, cell, color);

    match kind {
        PieceType::Pawn => art.pawn(),
        PieceType::Rook => art.rook(),
        PieceType::Knight => art.knight(),
        PieceType::Bishop => art.bishop(),
        PieceType::Queen => art.queen(),
        PieceType::King => art.king(),
    }
}

fn draw_coordinates(painter: &egui::Painter, board: Rect, cell: f32, orientation: Color) {
    let font = FontId::proportional(cell * 0.16);
    let color = Color32::from_rgba_unmultiplied(40, 40, 40, 145);
    let (bottom_rank, left_file) = match orientation {
        Color::White => (0u8, 0u8),
        Color::Black => (7u8, 7u8),
    };

    for i in 0..8u8 {
        let file_sq = bottom_rank * 8 + i;
        let (col, row) = square_to_screen(file_sq, orientation);
        let file_rect = Rect::from_min_size(
            board.min + Vec2::new(col as f32 * cell, row as f32 * cell),
            Vec2::splat(cell),
        );
        let file_char = (b'a' + i) as char;
        painter.text(
            file_rect.right_bottom() - Vec2::new(cell * 0.10, cell * 0.06),
            Align2::RIGHT_BOTTOM,
            file_char,
            font.clone(),
            color,
        );

        let rank_sq = i * 8 + left_file;
        let (col_r, row_r) = square_to_screen(rank_sq, orientation);
        let rank_rect = Rect::from_min_size(
            board.min + Vec2::new(col_r as f32 * cell, row_r as f32 * cell),
            Vec2::splat(cell),
        );
        let rank_char = (b'1' + i) as char;
        painter.text(
            rank_rect.left_top() + Vec2::new(cell * 0.08, cell * 0.04),
            Align2::LEFT_TOP,
            rank_char,
            font.clone(),
            color,
        );
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn test_board() -> Rect {
        Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::splat(560.0))
    }

    #[test]
    fn coordinates_round_trip() {
        let cell = 70.0;
        for orientation in [Color::White, Color::Black] {
            for sq in 0..64u8 {
                let rect = square_rect(sq, test_board(), cell, orientation);
                let round_trip = screen_to_square(rect.center(), test_board(), cell, orientation);
                assert_eq!(
                    round_trip,
                    Some(sq),
                    "orientation {orientation:?}, square {sq}"
                );
            }
        }
    }

    #[test]
    fn square_colors_match_a_real_board() {
        let is_light = |sq: u8| (sq + (sq >> 3)) % 2 == 1;
        assert!(!is_light(0), "a1 should be dark");
        assert!(is_light(7), "h1 should be light");
        assert!(is_light(56), "a8 should be light");
        assert!(!is_light(63), "h8 should be dark");
    }

    #[test]
    fn human_can_play_e2e4() {
        let mut app = DedbotApp::fresh();
        app.on_square_click(12, 0.0); // e2
        assert_eq!(app.selected, Some(12));
        app.on_square_click(28, 0.0); // e4
        assert_eq!(app.position.side, Color::Black);
        let last = app.last_move.expect("last move");
        assert_eq!((last.from, last.to), (12, 28));
        assert!(app.selected.is_none());
        assert!(!app.legal.is_empty());
    }

    #[test]
    fn opponent_piece_cannot_be_selected() {
        let mut app = DedbotApp::fresh();
        app.on_square_click(52, 0.0); // e7, a black pawn
        assert!(app.selected.is_none());
        assert_eq!(app.position.side, Color::White);
    }

    #[test]
    fn engine_replies_when_human_is_black() {
        let mut app = DedbotApp::fresh();
        app.human_color = Color::Black;
        app.reset_game();
        app.maybe_start_engine(0.0);
        let rx = app.rx.take().expect("engine search started");
        let (generation, searcher, result) = rx
            .recv_timeout(Duration::from_secs(20))
            .expect("engine reply");
        assert_eq!(generation, app.generation);
        assert!(
            result.best_move.is_some(),
            "engine must return a legal move"
        );
        app.searcher = Some(searcher);
    }

    #[test]
    fn capture_updates_material_history_and_dialogue() {
        let mut app = DedbotApp::fresh_with_dialogue();
        for now in [0.5, 4.0, 8.0, 12.0] {
            app.dialogue.update(now, true, true, true, 38.0);
        }
        app.position =
            dedbot::board::fen::parse_fen("4k3/8/8/8/8/8/4p3/4K2R w - - 0 1").expect("valid fen");
        app.refresh();
        app.on_square_click(4, 12.0); // e1
        app.on_square_click(12, 12.0); // e2, captures the pawn
        assert_eq!(app.material.advantage(Color::White), 5);
        assert_eq!(app.material_flash, Some((5, 12.0)));
        assert_eq!(app.move_history.len(), 1);
        assert!(app.dialogue.has_pending());
    }

    #[test]
    fn app_starts_on_the_welcome_screen() {
        let app = DedbotApp::with_config(GuiConfig::default(), 0.0);
        assert_eq!(app.screen, Screen::Welcome);
    }

    #[test]
    fn free_play_has_no_opening_gate_and_story_does() {
        let mut story = DedbotApp::fresh_with_dialogue();
        story.reset_game();
        assert!(story.dialogue.opening_gate_active(0.5));
        assert!(story.story_enabled());

        let mut free = DedbotApp::fresh_with_dialogue();
        free.config.mode = GameMode::FreePlay;
        free.reset_game();
        assert!(!free.story_enabled());
        assert_eq!(free.effective_voices(), (false, false));
        assert!(!free.dialogue.opening_gate_active(0.5));
        // White to move and immediately playable.
        assert!(free.is_human_turn(0.5));
    }

    #[test]
    fn dedbot_checkmate_starts_the_finale_only_in_story() {
        // Fool's mate (1. f3 e5 2. g4 ...Qh4#): White is mated.
        let fen = "rnbqkbnr/pppp1ppp/8/4p3/6P1/5P2/PPPPP2P/RNBQKBNR b KQkq - 0 2";

        let mut story = DedbotApp::fresh_with_dialogue();
        story.position = dedbot::board::fen::parse_fen(fen).expect("fen");
        story.refresh();
        story.apply_move_common(Move::new(59, 31), 1.0); // d8 -> h4
        assert!(story.game_over);
        assert!(story.finale.is_active());
        assert_eq!(
            story.finale.phase(3.0),
            Some(crate::finale::FinalePhase::Prepare)
        );
        assert_eq!(
            story.finale.phase(2.4 + crate::finale::WHITE_AT),
            Some(crate::finale::FinalePhase::WhiteOut)
        );

        let mut free = DedbotApp::fresh();
        free.position = dedbot::board::fen::parse_fen(fen).expect("fen");
        free.refresh();
        free.apply_move_common(Move::new(59, 31), 1.0);
        assert!(free.game_over);
        assert!(!free.finale.is_active());
    }

    #[test]
    fn death_moves_by_hand_and_the_player_does_not() {
        let mut app = DedbotApp::fresh();
        app.on_square_click(12, 0.0);
        app.on_square_click(28, 0.0);
        assert!(app.hand_anim.is_none());
        let reply = app.legal[0];
        app.apply_move_common(reply, 1.0);
        assert!(app.hand_anim.is_some());
    }

    #[test]
    fn engine_thinking_is_limited_by_the_clock() {
        let mut app = DedbotApp::fresh();
        app.human_color = Color::Black;
        app.depth = 64;
        app.config.time_minutes = 1;
        app.config.increment_seconds = 0;
        app.reset_game();
        app.maybe_start_engine(0.0);
        // One minute allows about two seconds for a move.
        let (_, _, result) = app.rx.take().unwrap().recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(result.best_move.is_some());
        assert!(result.time_ms < 10_000, "{} ms", result.time_ms);
    }

    #[test]
    fn promotion_defaults_to_queen() {
        let mut app = DedbotApp::fresh();
        app.position =
            dedbot::board::fen::parse_fen("7k/P7/8/8/8/8/8/7K w - - 0 1").expect("valid fen");
        app.refresh();
        app.on_square_click(48, 0.0); // a7
        app.on_square_click(56, 0.0); // a8
        let last = app.last_move.expect("promotion");
        assert_eq!(last.promo as usize, PieceType::Queen.index());
    }
}
