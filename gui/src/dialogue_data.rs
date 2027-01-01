use dedbot::board::PieceType;

use crate::observer::GameEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Voice {
    Dedbot,
    Backteller,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Opening,
    Capture,
    DedbotLosesPiece,
    Check,
    Checkmate,
    DedbotInCheck,
    HumanBlunder,
    DedbotBlunder,
    Promotion,
    Timeout,
    Stalemate,
    Material,
    Backstory,
    French,
    Backteller,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialogueEntry {
    pub text: &'static str,
    pub voice: Voice,
    pub category: Category,
    pub priority: u8,
    pub accent: Option<&'static str>,
}

impl DialogueEntry {
    pub fn is_filler(&self) -> bool {
        matches!(self.category, Category::Backstory | Category::French)
    }

    pub fn is_opening(&self) -> bool {
        self.category == Category::Opening
    }
}

pub const PRIORITY_OPENING: u8 = 240;
pub const PRIORITY_CHECKMATE: u8 = 250;
pub const PRIORITY_TIMEOUT: u8 = 245;
pub const PRIORITY_CHECK: u8 = 210;
pub const PRIORITY_STALEMATE: u8 = 200;
pub const PRIORITY_CAPTURE: u8 = 190;
pub const PRIORITY_PROMOTION: u8 = 170;
pub const PRIORITY_BLUNDER: u8 = 160;
pub const PRIORITY_BACKTELLER: u8 = 40;
pub const PRIORITY_FILLER: u8 = 10;

const fn entry(
    text: &'static str,
    voice: Voice,
    category: Category,
    priority: u8,
    accent: Option<&'static str>,
) -> DialogueEntry {
    DialogueEntry { text, voice, category, priority, accent }
}

const fn death(text: &'static str, category: Category, priority: u8) -> DialogueEntry {
    entry(text, Voice::Dedbot, category, priority, None)
}

const fn backteller(text: &'static str) -> DialogueEntry {
    entry(text, Voice::Backteller, Category::Backteller, PRIORITY_BACKTELLER, None)
}

pub static OPENING: [DialogueEntry; 1] = [
    death("Shall we play?", Category::Opening, PRIORITY_OPENING),
];

pub static CAPTURE_QUEEN: [DialogueEntry; 2] = [
    death("A costly sacrifice.", Category::Capture, PRIORITY_CAPTURE),
    death("The queen falls silent.", Category::Capture, PRIORITY_CAPTURE),
];
pub static CAPTURE_BISHOP: [DialogueEntry; 2] = [
    death("Faith offers no shelter.", Category::Capture, PRIORITY_CAPTURE),
    death("One less prayer.", Category::Capture, PRIORITY_CAPTURE),
];
pub static CAPTURE_ROOK: [DialogueEntry; 2] = [
    death("Your walls crumble.", Category::Capture, PRIORITY_CAPTURE),
    death("Stone remembers nothing.", Category::Capture, PRIORITY_CAPTURE),
];
pub static CAPTURE_KNIGHT: [DialogueEntry; 2] = [
    death("The horse rests.", Category::Capture, PRIORITY_CAPTURE),
    death("No more leaps.", Category::Capture, PRIORITY_CAPTURE),
];
pub static CAPTURE_PAWN: [DialogueEntry; 3] = [
    death("One less.", Category::Capture, PRIORITY_CAPTURE),
    death("Small lives, small endings.", Category::Capture, PRIORITY_CAPTURE),
    death("A step into dust.", Category::Capture, PRIORITY_CAPTURE),
];
pub static CAPTURE_DEDBOT_LOSES: [DialogueEntry; 3] = [
    death("A minor loss.", Category::DedbotLosesPiece, PRIORITY_CAPTURE),
    death("So be it.", Category::DedbotLosesPiece, PRIORITY_CAPTURE),
    death("Interesting.", Category::DedbotLosesPiece, PRIORITY_CAPTURE),
];
pub static CHECK: [DialogueEntry; 2] = [
    death("I am Death.", Category::Check, PRIORITY_CHECK),
    death("I see your king.", Category::Check, PRIORITY_CHECK),
];
pub static CHECKMATE_DEDBOT_WINS: [DialogueEntry; 2] = [
    death("I have been at your side for a long time.", Category::Checkmate, PRIORITY_CHECKMATE),
    death("Our game is over.", Category::Checkmate, PRIORITY_CHECKMATE),
];
pub static CHECKMATE_FAST_DEDBOT_WINS: [DialogueEntry; 1] = [
    death("That was brief.", Category::Checkmate, PRIORITY_CHECKMATE),
];
pub static CHECKMATE_HUMAN_WINS: [DialogueEntry; 2] = [
    death("How unexpected.", Category::Checkmate, PRIORITY_CHECKMATE),
    death("You delay me. For now.", Category::Checkmate, PRIORITY_CHECKMATE),
];
pub static DEDBOT_IN_CHECK: [DialogueEntry; 3] = [
    death("A nuisance.", Category::DedbotInCheck, PRIORITY_CHECK),
    death("You reach too far.", Category::DedbotInCheck, PRIORITY_CHECK),
    death("Careful.", Category::DedbotInCheck, PRIORITY_CHECK),
];
pub static HUMAN_BLUNDER: [DialogueEntry; 3] = [
    death("Is that all?", Category::HumanBlunder, PRIORITY_BLUNDER),
    death("A generous mistake.", Category::HumanBlunder, PRIORITY_BLUNDER),
    death("You give too easily.", Category::HumanBlunder, PRIORITY_BLUNDER),
];
pub static DEDBOT_BLUNDER: [DialogueEntry; 2] = [
    death("A rare misstep.", Category::DedbotBlunder, PRIORITY_BLUNDER),
    death("Even I may err.", Category::DedbotBlunder, PRIORITY_BLUNDER),
];
pub static PROMOTION: [DialogueEntry; 2] = [
    death("A small thing rises.", Category::Promotion, PRIORITY_PROMOTION),
    death("Ambition, at last.", Category::Promotion, PRIORITY_PROMOTION),
];
pub static STALEMATE: [DialogueEntry; 2] = [
    death("No victory. No escape.", Category::Stalemate, PRIORITY_STALEMATE),
    death("A draw. How dull.", Category::Stalemate, PRIORITY_STALEMATE),
];
pub static TIMEOUT: [DialogueEntry; 2] = [
    death("Nothing escapes me. No one escapes me.", Category::Timeout, PRIORITY_TIMEOUT),
    death("Your time is gone.", Category::Timeout, PRIORITY_TIMEOUT),
];
pub static MATERIAL: [DialogueEntry; 2] = [
    death("The balance shifts.", Category::Material, PRIORITY_BLUNDER),
    death("Less remains.", Category::Material, PRIORITY_BLUNDER),
];
pub static BACKSTORY: [DialogueEntry; 5] = [
    death("I have played kings before.", Category::Backstory, PRIORITY_FILLER),
    death("Every move is a small confession.", Category::Backstory, PRIORITY_FILLER),
    death("The shore is quiet tonight.", Category::Backstory, PRIORITY_FILLER),
    death("I do not hurry. I arrive.", Category::Backstory, PRIORITY_FILLER),
    death("All games end the same way.", Category::Backstory, PRIORITY_FILLER),
];
pub static FRENCH: [DialogueEntry; 1] = [
    death("Take your time.", Category::French, PRIORITY_FILLER),
];

pub static BACKTELLER_CHECK: [DialogueEntry; 2] = [
    backteller("The king finds no safe square."),
    backteller("A shadow falls across the king."),
];
pub static BACKTELLER_QUEEN: [DialogueEntry; 2] = [
    backteller("The queen is taken from the board."),
    backteller("A great piece is lost to silence."),
];
pub static BACKTELLER_MATERIAL: [DialogueEntry; 2] = [
    backteller("The balance of the game shifts."),
    backteller("Something valuable is gone."),
];
pub static BACKTELLER_PROMOTION: [DialogueEntry; 1] = [
    backteller("A pawn becomes something more."),
];
pub static BACKTELLER_CHECKMATE: [DialogueEntry; 1] = [backteller("The game is over.")];
pub static BACKTELLER_STALEMATE: [DialogueEntry; 1] = [backteller("No moves remain. No winner.")];
pub static BACKTELLER_TIMEOUT: [DialogueEntry; 2] = [
    backteller("Time runs out."),
    backteller("The clock gives its verdict."),
];

pub fn capture_lines(piece: PieceType) -> &'static [DialogueEntry] {
    match piece {
        PieceType::Queen => &CAPTURE_QUEEN,
        PieceType::Bishop => &CAPTURE_BISHOP,
        PieceType::Rook => &CAPTURE_ROOK,
        PieceType::Knight => &CAPTURE_KNIGHT,
        PieceType::Pawn => &CAPTURE_PAWN,
        PieceType::King => &CAPTURE_DEDBOT_LOSES,
    }
}

pub fn dedbot_lines(event: GameEvent) -> &'static [DialogueEntry] {
    match event {
        GameEvent::GameStarted
        | GameEvent::FirstCaptureBefore
        | GameEvent::FirstCaptureAfter
        | GameEvent::HumanLosesQueen
        | GameEvent::DedbotLosesQueen => &[],
        GameEvent::HumanInCheck => &CHECK,
        GameEvent::DedbotInCheck => &DEDBOT_IN_CHECK,
        GameEvent::HumanPieceCaptured(piece) => capture_lines(piece),
        GameEvent::DedbotPieceCaptured(_) => &CAPTURE_DEDBOT_LOSES,
        GameEvent::HumanBlunder => &HUMAN_BLUNDER,
        GameEvent::DedbotBlunder => &DEDBOT_BLUNDER,
        GameEvent::Promotion => &PROMOTION,
        GameEvent::CheckmateDedbotWins => &CHECKMATE_DEDBOT_WINS,
        GameEvent::FastCheckmateDedbotWins => &CHECKMATE_FAST_DEDBOT_WINS,
        GameEvent::CheckmateHumanWins => &CHECKMATE_HUMAN_WINS,
        GameEvent::Stalemate => &STALEMATE,
        GameEvent::TimeoutDedbotWins | GameEvent::TimeoutHumanWins => &TIMEOUT,
        GameEvent::MajorMaterialLoss => &MATERIAL,
    }
}

pub fn backteller_lines(event: GameEvent) -> &'static [DialogueEntry] {
    match event {
        GameEvent::HumanInCheck | GameEvent::DedbotInCheck => &BACKTELLER_CHECK,
        GameEvent::HumanPieceCaptured(PieceType::Queen)
        | GameEvent::DedbotPieceCaptured(PieceType::Queen) => &BACKTELLER_QUEEN,
        GameEvent::MajorMaterialLoss => &BACKTELLER_MATERIAL,
        GameEvent::Promotion => &BACKTELLER_PROMOTION,
        GameEvent::CheckmateDedbotWins
        | GameEvent::FastCheckmateDedbotWins
        | GameEvent::CheckmateHumanWins => &BACKTELLER_CHECKMATE,
        GameEvent::Stalemate => &BACKTELLER_STALEMATE,
        GameEvent::TimeoutDedbotWins | GameEvent::TimeoutHumanWins => &BACKTELLER_TIMEOUT,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_capture_piece_has_a_line() {
        for piece in [PieceType::Pawn, PieceType::Knight, PieceType::Bishop, PieceType::Rook, PieceType::Queen] {
            assert!(!capture_lines(piece).is_empty());
        }
    }

    #[test]
    fn the_required_opening_is_exact() {
        assert_eq!(OPENING.len(), 1);
        assert_eq!(OPENING[0].text, "Shall we play?");
    }

    #[test]
    fn filler_pools_exist() {
        assert!(!BACKSTORY.is_empty());
        assert!(!FRENCH.is_empty());
    }

    #[test]
    fn fast_checkmate_line_exists() {
        let lines = dedbot_lines(GameEvent::FastCheckmateDedbotWins);
        assert_eq!(lines[0].text, "That was brief.");
    }

    #[test]
    fn queen_capture_has_the_required_line() {
        assert!(CAPTURE_QUEEN.iter().any(|l| l.text == "A costly sacrifice."));
    }
}
