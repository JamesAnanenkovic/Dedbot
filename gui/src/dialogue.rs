use std::collections::{HashMap, VecDeque};

use eframe::egui::{
    self,
    text::{LayoutJob, TextFormat},
    Color32, FontId, RichText, Sense, Vec2,
};

use crate::config::GuiConfig;
use crate::dialogue_data::{
    backteller_lines, dedbot_lines, Category, DialogueEntry, Voice, BACKSTORY, FRENCH, OPENING,
};
use crate::observer::GameEvent;

const QUEUE_LIFETIME: f32 = 14.0;
const OPENING_GATE: f32 = 8.0;
const FILLER_GLOBAL_COOLDOWN: f32 = 14.0;
const FILLER_CHANCE: f32 = 0.34;

const DEDBOT_GOLD: Color32 = Color32::from_rgb(214, 210, 202);
const DEDBOT_INK: Color32 = Color32::from_rgb(232, 228, 220);
const BACKTELLER_INK: Color32 = Color32::from_rgb(170, 170, 176);
const MUTED: Color32 = Color32::from_rgb(132, 127, 118);
const PUNISH_RED: Color32 = Color32::from_rgb(180, 60, 66);

#[derive(Clone, Debug)]
struct QueuedLine {
    entry: &'static DialogueEntry,
    usable_at: f32,
    expires_at: f32,
}

#[derive(Clone, Debug)]
struct ActiveLine {
    entry: &'static DialogueEntry,
    started_at: f32,
    reveal_at: f32,
    finish_at: f32,
    speed: f32,
}

impl ActiveLine {
    fn revealed(&self, now: f32) -> String {
        if now >= self.reveal_at {
            return self.entry.text.to_string();
        }
        let count = ((now - self.started_at) * self.speed).floor().max(0.0) as usize;
        self.entry.text.chars().take(count).collect()
    }
}

struct DisplayLine {
    text: String,
    accent: Option<&'static str>,
    active: bool,
}

impl Voice {
    fn index(self) -> usize {
        match self {
            Voice::Dedbot => 0,
            Voice::Backteller => 1,
        }
    }
}

pub struct DialogueManager {
    queue: VecDeque<QueuedLine>,
    active: Option<ActiveLine>,
    last_spoken: HashMap<&'static str, f32>,
    last_event_at: HashMap<GameEvent, f32>,
    last_category_at: HashMap<Category, f32>,
    last_line: [Option<&'static DialogueEntry>; 2],
    opening_played: bool,
    opening_gate_until: f32,
    dedbot_enabled: bool,
    backteller_enabled: bool,
    cooldown_scale: f32,
    rng: u64,
    backstory_index: usize,
    french_bag: Vec<usize>,
    french_cursor: usize,
    last_filler_at: Option<f32>,
}

impl Default for DialogueManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DialogueManager {
    pub fn new() -> Self {
        let mut dialogue = Self {
            queue: VecDeque::new(),
            active: None,
            last_spoken: HashMap::new(),
            last_event_at: HashMap::new(),
            last_category_at: HashMap::new(),
            last_line: [None, None],
            opening_played: false,
            opening_gate_until: 0.0,
            dedbot_enabled: true,
            backteller_enabled: true,
            cooldown_scale: 1.0,
            rng: 0x9e37_79b9_7f4a_7c15,
            backstory_index: 0,
            french_bag: Vec::new(),
            french_cursor: 0,
            last_filler_at: None,
        };
        dialogue.refill_french_bag();
        dialogue
    }

    pub fn set_enabled(&mut self, dedbot: bool, backteller: bool) {
        if self.dedbot_enabled && !dedbot {
            self.opening_gate_until = 0.0;
        }
        self.dedbot_enabled = dedbot;
        self.backteller_enabled = backteller;
    }

    pub fn set_cooldown(&mut self, seconds: f32) {
        self.cooldown_scale = (seconds / 4.0).clamp(0.1, 8.0);
    }

    /// Text of Death's line is still appearing.
    pub fn death_speaking(&self, now: f32) -> bool {
        self.active
            .as_ref()
            .is_some_and(|line| line.entry.voice == Voice::Dedbot && now < line.reveal_at)
    }

    pub fn is_animating(&self) -> bool {
        self.active.is_some()
    }

    pub fn has_pending(&self) -> bool {
        !self.queue.is_empty()
    }

    pub fn is_busy(&self) -> bool {
        self.active.is_some() || !self.queue.is_empty()
    }

    pub fn opening_gate_active(&self, now: f32) -> bool {
        if !self.dedbot_enabled || !self.opening_played {
            return false;
        }
        self.opening_gate_until > now
            || self
                .active
                .as_ref()
                .is_some_and(|active| active.entry.is_opening())
            || self.queue.iter().any(|line| line.entry.is_opening())
    }

    pub fn reset_game(&mut self, now: f32, dedbot_enabled: bool) {
        self.queue.clear();
        self.active = None;
        self.last_spoken.clear();
        self.last_event_at.clear();
        self.last_category_at.clear();
        self.last_line = [None, None];
        self.opening_played = false;
        self.opening_gate_until = now;
        self.dedbot_enabled = dedbot_enabled;
        if dedbot_enabled {
            self.queue_opening(now);
        }
    }

    pub fn handle_event(&mut self, event: GameEvent, now: f32) {
        self.handle_events(&[event], now);
    }

    pub fn handle_events(&mut self, events: &[GameEvent], now: f32) {
        if events.is_empty() {
            return;
        }

        let terminal = events.iter().copied().any(is_terminal);
        if terminal {
            self.queue.clear();
            self.active = None;
            self.last_category_at.clear();
        }

        if events.iter().copied().any(is_notable) {
            self.queue.retain(|line| !line.entry.is_filler());
            if self
                .active
                .as_ref()
                .is_some_and(|active| active.entry.is_filler())
            {
                self.active = None;
            }
        }

        if events.contains(&GameEvent::GameStarted) && !self.opening_played && self.dedbot_enabled {
            self.queue_opening(now);
        }

        let dedbot = self.choose_event_line(Voice::Dedbot, events, now);
        let backteller = self.choose_event_line(Voice::Backteller, events, now);

        let mut dedbot_queued = false;
        if let Some((entry, event)) = dedbot {
            if self.enqueue_entry(entry, now) {
                self.last_event_at.insert(event, now);
                dedbot_queued = true;
            }
        }

        if let Some((entry, event)) = backteller {
            let usable_at = if dedbot_queued { now + 1.6 } else { now };
            if self.enqueue_entry(entry, usable_at) {
                self.last_event_at.insert(event, now);
            }
        }
    }

    pub fn maybe_filler(&mut self, now: f32, fullmove: u32) -> bool {
        if !self.dedbot_enabled || fullmove < 2 || self.opening_gate_active(now) || self.is_busy() {
            return false;
        }

        if let Some(last) = self.last_filler_at {
            if now - last < FILLER_GLOBAL_COOLDOWN * self.cooldown_scale {
                return false;
            }
        }

        let backstory_ready = self.backstory_index < BACKSTORY.len()
            && self.filler_category_ready(Category::Backstory, now);
        let french_ready = self.filler_category_ready(Category::French, now);
        if !backstory_ready && !french_ready {
            return false;
        }

        if self.next_random_unit() >= FILLER_CHANCE {
            return false;
        }

        let pick_backstory = if backstory_ready && french_ready {
            self.next_random() & 1 == 0
        } else {
            backstory_ready
        };

        let entry = if pick_backstory {
            let entry = &BACKSTORY[self.backstory_index];
            self.backstory_index += 1;
            entry
        } else {
            let index = self.next_french_index();
            &FRENCH[index]
        };

        if self.enqueue_entry(entry, now) {
            self.last_filler_at = Some(now);
            true
        } else {
            false
        }
    }

    pub fn update(
        &mut self,
        now: f32,
        animations: bool,
        dedbot_enabled: bool,
        backteller_enabled: bool,
        speed: f32,
    ) {
        self.dedbot_enabled = dedbot_enabled;
        self.backteller_enabled = backteller_enabled;

        if let Some(active) = self.active.as_ref() {
            let enabled = self.voice_enabled(active.entry.voice);
            if !enabled || now >= active.finish_at {
                if enabled {
                    self.last_line[active.entry.voice.index()] = Some(active.entry);
                }
                self.active = None;
            }
        }

        let dedbot_enabled = self.dedbot_enabled;
        let backteller_enabled = self.backteller_enabled;
        self.queue.retain(|line| {
            line.expires_at > now
                && match line.entry.voice {
                    Voice::Dedbot => dedbot_enabled,
                    Voice::Backteller => backteller_enabled,
                }
        });

        if self.active.is_some() {
            return;
        }

        let mut best: Option<usize> = None;
        for (index, line) in self.queue.iter().enumerate() {
            if line.usable_at > now {
                continue;
            }
            match best {
                Some(current) if self.queue[current].entry.priority >= line.entry.priority => {}
                _ => best = Some(index),
            }
        }

        if let Some(index) = best {
            let line = self.queue.remove(index).expect("queued line");
            self.last_spoken.insert(line.entry.text, now);
            self.last_category_at.insert(line.entry.category, now);
            let chars = line.entry.text.chars().count().max(1) as f32;
            let speed = speed.clamp(8.0, 120.0);
            let reveal = if animations { chars / speed } else { 0.0 };
            let hold = if animations {
                (1.1 + chars * 0.018).clamp(1.4, 4.5)
            } else {
                2.4
            };
            self.active = Some(ActiveLine {
                entry: line.entry,
                started_at: now,
                reveal_at: now + reveal,
                finish_at: now + reveal + hold,
                speed,
            });
        }
    }

    pub fn draw_dedbot(&self, ui: &mut egui::Ui, config: &GuiConfig, now: f32) {
        let line = self.display_line(Voice::Dedbot, now, config.dedbot_dialogue);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("DEATH")
                    .family(crate::fonts::death())
                    .strong()
                    .size(12.0)
                    .color(DEDBOT_GOLD),
            );
            if self.active_voice() == Some(Voice::Dedbot) {
                ui.label(RichText::new("speaking").small().color(MUTED));
            }
        });
        draw_dedbot_line(ui, &line, now);
    }

    pub fn draw_backteller(&self, ui: &mut egui::Ui, config: &GuiConfig, now: f32) {
        let line = self.display_line(Voice::Backteller, now, config.backteller);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("BACKTELLER")
                    .strong()
                    .size(11.0)
                    .color(BACKTELLER_INK),
            );
            if self.active_voice() == Some(Voice::Backteller) {
                ui.label(RichText::new("speaking").small().color(MUTED));
            }
        });
        ui.add(
            egui::Label::new(
                RichText::new(line.text)
                    .italics()
                    .size(13.0)
                    .color(BACKTELLER_INK),
            )
            .wrap(),
        );
    }

    fn display_line(&self, voice: Voice, now: f32, enabled: bool) -> DisplayLine {
        if !enabled {
            return DisplayLine {
                text: "off".to_string(),
                accent: None,
                active: false,
            };
        }

        if let Some(active) = self.active.as_ref() {
            if active.entry.voice == voice {
                let text = active.revealed(now);
                let accent = active.entry.accent.filter(|accent| text.contains(*accent));
                return DisplayLine {
                    text,
                    accent,
                    active: true,
                };
            }
        }

        match self.last_line[voice.index()] {
            Some(entry) => DisplayLine {
                text: entry.text.to_string(),
                accent: entry.accent,
                active: false,
            },
            None => DisplayLine {
                text: match voice {
                    Voice::Dedbot => "...".to_string(),
                    Voice::Backteller => "The board is listening.".to_string(),
                },
                accent: None,
                active: false,
            },
        }
    }

    fn queue_opening(&mut self, now: f32) {
        if self.opening_played {
            return;
        }
        self.opening_played = true;
        self.opening_gate_until = now + OPENING_GATE;
        for (index, entry) in OPENING.iter().enumerate() {
            let usable_at = now + [0.4, 3.0, 6.0][index];
            let _ = self.enqueue_entry(entry, usable_at);
        }
    }

    fn choose_event_line(
        &mut self,
        voice: Voice,
        events: &[GameEvent],
        now: f32,
    ) -> Option<(&'static DialogueEntry, GameEvent)> {
        let mut best: Option<(&'static DialogueEntry, GameEvent)> = None;

        for event in events.iter().copied() {
            if let Some(last) = self.last_event_at.get(&event).copied() {
                if now - last < event_cooldown(event) * self.cooldown_scale {
                    continue;
                }
            }

            let entries = match voice {
                Voice::Dedbot => dedbot_lines(event),
                Voice::Backteller => backteller_lines(event),
            };
            if entries.is_empty() {
                continue;
            }

            let start = (self.next_random() as usize) % entries.len();
            for offset in 0..entries.len() {
                let entry = &entries[(start + offset) % entries.len()];
                if entry.voice != voice {
                    continue;
                }
                if !self.can_speak_entry(
                    entry,
                    now,
                    line_cooldown(entry.category) * self.cooldown_scale,
                ) {
                    continue;
                }
                if best.is_none_or(|(current, _)| entry.priority > current.priority) {
                    best = Some((entry, event));
                }
                break;
            }
        }

        best
    }

    fn can_speak_entry(&self, entry: &'static DialogueEntry, now: f32, min_gap: f32) -> bool {
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.entry.text == entry.text)
        {
            return false;
        }
        if self.queue.iter().any(|line| line.entry.text == entry.text) {
            return false;
        }
        if let Some(last) = self.last_spoken.get(entry.text) {
            if now - last < min_gap {
                return false;
            }
        }
        if let Some(last) = self.last_category_at.get(&entry.category) {
            if now - last < category_cooldown(entry.category) * self.cooldown_scale {
                return false;
            }
        }
        true
    }

    fn enqueue_entry(&mut self, entry: &'static DialogueEntry, usable_at: f32) -> bool {
        if !self.can_speak_entry(
            entry,
            usable_at,
            line_cooldown(entry.category) * self.cooldown_scale,
        ) {
            return false;
        }
        let interrupt = self.active.as_ref().is_some_and(|active| {
            active.entry.voice == entry.voice && active.entry.priority < entry.priority
        });
        if interrupt {
            self.active = None;
        }
        self.queue.push_back(QueuedLine {
            entry,
            usable_at,
            expires_at: usable_at + QUEUE_LIFETIME,
        });
        true
    }

    fn filler_category_ready(&self, category: Category, now: f32) -> bool {
        match self.last_category_at.get(&category) {
            Some(last) => now - last >= category_cooldown(category) * self.cooldown_scale,
            None => true,
        }
    }

    fn voice_enabled(&self, voice: Voice) -> bool {
        match voice {
            Voice::Dedbot => self.dedbot_enabled,
            Voice::Backteller => self.backteller_enabled,
        }
    }

    fn active_voice(&self) -> Option<Voice> {
        self.active.as_ref().map(|active| active.entry.voice)
    }

    fn next_random(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn next_random_unit(&mut self) -> f32 {
        (self.next_random() % 10_000) as f32 / 10_000.0
    }

    fn refill_french_bag(&mut self) {
        self.french_bag = (0..FRENCH.len()).collect();
        for index in (1..self.french_bag.len()).rev() {
            let swap = (self.next_random() as usize) % (index + 1);
            self.french_bag.swap(index, swap);
        }
        self.french_cursor = 0;
    }

    fn next_french_index(&mut self) -> usize {
        if self.french_cursor >= self.french_bag.len() {
            self.refill_french_bag();
        }
        let index = self.french_bag[self.french_cursor];
        self.french_cursor += 1;
        index
    }

    #[cfg(test)]
    fn active_text(&self) -> Option<&'static str> {
        self.active.as_ref().map(|active| active.entry.text)
    }

    #[cfg(test)]
    fn active_revealed(&self, now: f32) -> Option<String> {
        self.active.as_ref().map(|active| active.revealed(now))
    }

    #[cfg(test)]
    fn queued_texts(&self) -> Vec<&'static str> {
        self.queue.iter().map(|line| line.entry.text).collect()
    }
}

fn draw_dedbot_line(ui: &mut egui::Ui, line: &DisplayLine, now: f32) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = ui.available_width().max(1.0);
    job.wrap.max_rows = 2;

    let normal = TextFormat {
        font_id: FontId::new(19.0, crate::fonts::death()),
        color: DEDBOT_INK,
        ..Default::default()
    };
    let accent_format = TextFormat {
        font_id: FontId::new(19.0, crate::fonts::death()),
        color: PUNISH_RED,
        ..Default::default()
    };

    if let Some(mark) = line.accent {
        if let Some(position) = line.text.find(mark) {
            job.append(&line.text[..position], 0.0, normal.clone());
            job.append(mark, 0.0, accent_format);
            job.append(&line.text[position + mark.len()..], 0.0, normal);
        } else {
            job.append(&line.text, 0.0, normal);
        }
    } else {
        job.append(&line.text, 0.0, normal);
    }

    let galley = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().max(1.0), galley.size().y.max(18.0)),
        Sense::hover(),
    );
    let shake = if line.active && line.accent.is_some() {
        ((now * 42.0).sin() * 1.6).round()
    } else {
        0.0
    };
    ui.painter()
        .galley(rect.min + Vec2::new(shake, 0.0), galley, DEDBOT_INK);
}
fn is_notable(event: GameEvent) -> bool {
    !matches!(
        event,
        GameEvent::GameStarted | GameEvent::FirstCaptureBefore | GameEvent::FirstCaptureAfter
    )
}

fn is_terminal(event: GameEvent) -> bool {
    matches!(
        event,
        GameEvent::CheckmateDedbotWins
            | GameEvent::FastCheckmateDedbotWins
            | GameEvent::CheckmateHumanWins
            | GameEvent::TimeoutDedbotWins
            | GameEvent::TimeoutHumanWins
            | GameEvent::Stalemate
    )
}
fn event_cooldown(event: GameEvent) -> f32 {
    match event {
        GameEvent::CheckmateDedbotWins
        | GameEvent::FastCheckmateDedbotWins
        | GameEvent::CheckmateHumanWins
        | GameEvent::TimeoutDedbotWins
        | GameEvent::TimeoutHumanWins
        | GameEvent::Stalemate => 999.0,
        GameEvent::HumanInCheck | GameEvent::DedbotInCheck => 6.0,
        GameEvent::HumanPieceCaptured(_) | GameEvent::DedbotPieceCaptured(_) => 4.0,
        GameEvent::HumanBlunder | GameEvent::DedbotBlunder => 8.0,
        GameEvent::Promotion => 5.0,
        GameEvent::MajorMaterialLoss => 6.0,
        _ => 3.0,
    }
}

fn category_cooldown(category: Category) -> f32 {
    match category {
        Category::Opening => 0.0,
        Category::Checkmate | Category::Timeout | Category::Stalemate => 999.0,
        Category::Check | Category::DedbotInCheck => 6.0,
        Category::Capture | Category::DedbotLosesPiece => 4.0,
        Category::HumanBlunder | Category::DedbotBlunder => 8.0,
        Category::Promotion => 5.0,
        Category::Material => 6.0,
        Category::Backstory => 38.0,
        Category::French => 26.0,
        Category::Backteller => 6.0,
    }
}

fn line_cooldown(category: Category) -> f32 {
    match category {
        Category::Opening => 0.0,
        Category::Checkmate | Category::Timeout | Category::Stalemate => 999.0,
        Category::Capture | Category::DedbotLosesPiece => 4.0,
        Category::Check | Category::DedbotInCheck => 6.0,
        Category::HumanBlunder | Category::DedbotBlunder => 8.0,
        Category::Promotion => 5.0,
        Category::Material => 6.0,
        Category::Backstory => 38.0,
        Category::French => 26.0,
        Category::Backteller => 6.0,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use dedbot::board::PieceType;

    use super::*;
    use crate::dialogue_data;

    fn finished_opening() -> (DialogueManager, f32) {
        let mut dialogue = DialogueManager::new();
        dialogue.reset_game(0.0, true);
        dialogue.update(0.5, true, true, true, 38.0);
        assert_eq!(dialogue.active_text(), Some(OPENING[0].text));
        dialogue.update(12.0, true, true, true, 38.0);
        assert_eq!(dialogue.active_text(), None);
        (dialogue, 12.0)
    }

    #[test]
    fn opening_sequence_plays_in_order_and_resets_per_game() {
        let (mut dialogue, now) = finished_opening();
        dialogue.reset_game(now + 1.0, true);
        dialogue.update(now + 1.5, true, true, true, 38.0);
        assert_eq!(dialogue.active_text(), Some(OPENING[0].text));
    }

    #[test]
    fn opening_gate_survives_until_the_third_line_finishes() {
        let mut dialogue = DialogueManager::new();
        dialogue.reset_game(0.0, true);
        assert!(dialogue.opening_gate_active(0.5));
        dialogue.update(0.5, true, true, true, 38.0);
        assert!(dialogue.opening_gate_active(0.5));
        dialogue.update(4.0, true, true, true, 38.0);
        dialogue.update(8.0, true, true, true, 38.0);
        dialogue.update(12.0, true, true, true, 38.0);
        assert!(!dialogue.opening_gate_active(12.0));
    }

    #[test]
    fn disabling_dedbot_releases_the_opening_gate() {
        let mut dialogue = DialogueManager::new();
        dialogue.reset_game(0.0, true);
        assert!(dialogue.opening_gate_active(0.5));
        dialogue.set_enabled(false, true);
        assert!(!dialogue.opening_gate_active(0.5));
    }

    #[test]
    fn capture_events_choose_the_piece_line() {
        let (mut dialogue, now) = finished_opening();
        dialogue.handle_event(GameEvent::HumanPieceCaptured(PieceType::Queen), now + 1.0);
        dialogue.update(now + 1.1, true, true, true, 38.0);
        assert!(matches!(dialogue.active_text(), Some("A costly sacrifice." | "The queen falls silent.")));
    }

    #[test]
    fn check_queues_both_voices_without_overlap() {
        let (mut dialogue, now) = finished_opening();
        dialogue.handle_event(GameEvent::HumanInCheck, now + 1.0);
        dialogue.update(now + 1.1, true, true, true, 38.0);
        assert!(matches!(dialogue.active_text(), Some("I see your king." | "Nowhere to hide." | "The king trembles.")));
        assert!(dialogue.queued_texts().iter().any(|text| matches!(*text, "The king finds no safe square." | "A shadow falls across the king.")));
    }

    #[test]
    fn repeated_events_respect_cooldowns_and_duplicate_lines() {
        let (mut dialogue, now) = finished_opening();
        dialogue.handle_event(GameEvent::HumanInCheck, now + 1.0);
        dialogue.handle_event(GameEvent::HumanInCheck, now + 2.0);
        assert_eq!(dialogue.queue.len(), 2);
    }

    #[test]
    fn disabled_voices_are_silent() {
        let mut dialogue = DialogueManager::new();
        dialogue.set_enabled(false, false);
        dialogue.reset_game(0.0, false);
        dialogue.handle_event(GameEvent::HumanInCheck, 1.0);
        dialogue.update(1.1, true, false, false, 38.0);
        assert_eq!(dialogue.active_text(), None);
        assert!(dialogue.queue.is_empty());
    }

    #[test]
    fn typewriter_reveals_text_without_blocking() {
        let mut dialogue = DialogueManager::new();
        dialogue.reset_game(0.0, true);
        dialogue.update(0.5, true, true, true, 38.0);
        let revealed = dialogue.active_revealed(0.5).unwrap();
        assert!(revealed.len() < OPENING[0].text.len());
        let full = dialogue.active_revealed(10.0).unwrap();
        assert_eq!(full, OPENING[0].text);
    }

    #[test]
    fn checkmate_outranks_capture_dialogue() {
        let (mut dialogue, now) = finished_opening();
        dialogue.handle_events(
            &[
                GameEvent::HumanPieceCaptured(PieceType::Queen),
                GameEvent::CheckmateDedbotWins,
            ],
            now + 1.0,
        );
        dialogue.update(now + 1.1, true, true, true, 38.0);
        assert!(matches!(
            dialogue.active_text(),
            Some("I have been at your side for a long time." | "Our game is over.")
        ));
    }

    #[test]
    fn checkmate_interrupts_a_lower_priority_line() {
        let (mut dialogue, now) = finished_opening();
        dialogue.handle_event(GameEvent::HumanPieceCaptured(PieceType::Queen), now + 1.0);
        dialogue.update(now + 1.1, true, true, true, 38.0);
        assert!(matches!(dialogue.active_text(), Some("A costly sacrifice." | "The queen falls silent.")));
        dialogue.handle_event(GameEvent::CheckmateDedbotWins, now + 1.2);
        dialogue.update(now + 1.3, true, true, true, 38.0);
        assert!(matches!(
            dialogue.active_text(),
            Some("I have been at your side for a long time." | "Our game is over.")
        ));
    }

    #[test]
    fn one_line_per_voice_per_move() {
        let (mut dialogue, now) = finished_opening();
        dialogue.handle_events(&[GameEvent::HumanPieceCaptured(PieceType::Queen), GameEvent::HumanInCheck], now + 1.0);
        let dedbot_count = dialogue.queued_texts().iter().filter(|text| matches!(**text, "A costly sacrifice." | "The queen falls silent." | "I see your king." | "Nowhere to hide." | "The king trembles.")).count();
        let backteller_count = dialogue.queued_texts().iter().filter(|text| matches!(**text, "The queen is taken from the board." | "A great piece is lost to silence." | "The king finds no safe square." | "A shadow falls across the king.")).count();
        assert!(dedbot_count <= 1);
        assert!(backteller_count <= 1);
    }

    #[test]
    fn notable_events_cut_off_active_filler() {
        let (mut dialogue, now) = finished_opening();
        dialogue.rng = 0;
        assert!(dialogue.maybe_filler(now + 1.0, 10));
        dialogue.update(now + 1.1, true, true, true, 38.0);
        assert_eq!(dialogue.active_text(), Some(BACKSTORY[0].text));
        dialogue.handle_event(GameEvent::HumanPieceCaptured(PieceType::Pawn), now + 2.0);
        dialogue.update(now + 2.1, true, true, true, 38.0);
        assert!(matches!(
            dialogue.active_text(),
            Some("One less." | "Small lives, small endings." | "A step into dust.")
        ));
    }

    #[test]
    fn filler_waits_for_the_opening_gate() {
        let mut dialogue = DialogueManager::new();
        dialogue.reset_game(0.0, true);
        assert!(!dialogue.maybe_filler(1.0, 10));
    }

    #[test]
    fn backstory_plays_in_order_and_does_not_reset_between_games() {
        let (mut dialogue, now) = finished_opening();
        dialogue.rng = 0;
        assert!(dialogue.maybe_filler(now + 1.0, 10));
        dialogue.update(now + 1.1, true, true, true, 38.0);
        assert_eq!(dialogue.active_text(), Some(BACKSTORY[0].text));
        assert_eq!(dialogue.backstory_index, 1);
        dialogue.reset_game(now + 2.0, true);
        assert_eq!(dialogue.backstory_index, 1);
    }

    #[test]
    fn french_bag_cycles_without_repeats() {
        let mut dialogue = DialogueManager::new();
        let mut seen = HashSet::new();
        for _ in 0..FRENCH.len() {
            seen.insert(dialogue.next_french_index());
        }
        assert_eq!(seen.len(), FRENCH.len());
    }

    #[test]
    fn required_lines_are_loaded_from_the_data_table() {
        assert_eq!(dialogue_data::OPENING[0].text, "Shall we play?");
        assert!(dialogue_data::CAPTURE_QUEEN.iter().any(|line| line.text == "A costly sacrifice."));
        assert!(dialogue_data::BACKSTORY.iter().any(|line| line.text == "I have played kings before."));
    }
}
