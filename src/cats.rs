//! The cats visualizer: a row of ASCII cats that do whatever suits what's
//! playing. They dance to songs (harder when the beat is fast and loud),
//! sway to quiet music, nod along to podcasts, read along with audiobooks
//! and sleep when nothing plays.

use ratatui::{buffer::Buffer, layout::Rect, style::Color, widgets::Widget};

/// What the cats are doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    /// Fast, loud beats: big moves and jumps.
    Party,
    /// A beat to follow.
    Groove,
    /// Music without a clear beat.
    Sway,
    /// Someone is talking: a podcast.
    Listen,
    /// An audiobook.
    Read,
    /// Paused or nothing playing.
    Sleep,
}

impl Mood {
    pub fn label(self) -> &'static str {
        match self {
            Mood::Party => "party",
            Mood::Groove => "dancing",
            Mood::Sway => "swaying",
            Mood::Listen => "listening",
            Mood::Read => "reading",
            Mood::Sleep => "asleep",
        }
    }
}

type Pose = [&'static str; 5];

const UP: Pose = [
    r" \ /\_/\ /",
    r"  ( ^w^ ) ",
    r"   |   |  ",
    r"   |___|  ",
    r"   /   \  ",
];
const LEFT: Pose = [
    r" \ /\_/\  ",
    r"  ( ^w^ )_",
    r"   |   |  ",
    r"   |___|  ",
    r"  _/   \  ",
];
const RIGHT: Pose = [
    r"   /\_/\ /",
    r" _( ^w^ ) ",
    r"   |   |  ",
    r"   |___|  ",
    r"   /   \_ ",
];
const SQUAT: Pose = [
    r"          ",
    r"   /\_/\  ",
    r" _( >w< )_",
    r"   |___|  ",
    r"  _/   \_ ",
];
const SWAY_L: Pose = [
    r"  /\_/\   ",
    r" ( -w- )  ",
    r"  /   \   ",
    r" (  |  )  ",
    r"  \_|_/~  ",
];
const SWAY_R: Pose = [
    r"   /\_/\  ",
    r"   ( -w- )",
    r"   /   \  ",
    r"  (  |  ) ",
    r" ~\_|_/   ",
];
const LISTEN: Pose = [
    r"  _/\_/\_ ",
    r" |( o.o )|",
    r"   > ^ <  ",
    r"  /     \ ",
    r" (_______)~",
];
const NOD: Pose = [
    r"          ",
    r"  _/\_/\_ ",
    r" |( u.u )|",
    r"  /     \ ",
    r" (_______)_",
];
const READ: Pose = [
    r"   /\_/\  ",
    r"  ( o.o ) ",
    r" _|''|''|_",
    r"  |__|__| ",
    r"  (_____)~",
];
const BLINK: Pose = [
    r"   /\_/\  ",
    r"  ( -.- ) ",
    r" _|''|''|_",
    r"  |__|__| ",
    r"  (_____)~",
];
const SLEEP: Pose = [
    r"          ",
    r"          ",
    r"   /\_/\  ",
    r"  ( -.- ) ",
    r#" (")_(")~"#,
];

/// Room for each cat, in columns.
const CAT_W: u16 = 12;

/// The pose for cat `i`. `step` counts beats when there's a beat to follow,
/// otherwise time.
fn pose(mood: Mood, step: u64, i: u64) -> Pose {
    let n = step + i;
    match mood {
        Mood::Party => [UP, LEFT, SQUAT, RIGHT][(n % 4) as usize],
        Mood::Groove => [LEFT, UP, RIGHT, UP][(n % 4) as usize],
        Mood::Sway => [SWAY_L, SWAY_R][(n % 2) as usize],
        Mood::Listen => [LISTEN, NOD][(step + i * 3).is_multiple_of(7) as usize],
        Mood::Read => [READ, BLINK][(step + i * 5).is_multiple_of(9) as usize],
        Mood::Sleep => SLEEP,
    }
}

/// One line cats, for short areas.
fn tiny(mood: Mood, step: u64, i: u64) -> &'static str {
    let n = ((step + i) % 3) as usize;
    match mood {
        Mood::Party | Mood::Groove => ["\\=^w^=/", " =^w^=/", "\\=^w^= "][n],
        Mood::Sway => [" =-w-=~", "~=-w-= "][n % 2],
        Mood::Listen | Mood::Read => " =o.o= ",
        Mood::Sleep => " =-.-= ",
    }
}

pub struct Cats<'a> {
    pub mood: Mood,
    pub step: u64,
    /// Lifts the dancers on a strong beat.
    pub jump: bool,
    /// Seconds, for the sleepers' z's.
    pub clock: u64,
    pub colors: &'a [Color],
    pub bg: Color,
}

impl Widget for Cats<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        buf.set_style(area, ratatui::style::Style::new().bg(self.bg));
        if area.width < 8 || area.height == 0 {
            return;
        }
        let count = (area.width / CAT_W).clamp(1, 5);
        let left = area.x + area.width.saturating_sub(count * CAT_W) / 2;
        // Never draw past the area, into whatever is next to it.
        let put = |buf: &mut Buffer, x: u16, y: u16, s: &str, st| {
            if x < area.right() && y >= area.y && y < area.bottom() {
                buf.set_stringn(x, y, s, (area.right() - x) as usize, st);
            }
        };
        let color = |i: u16| self.colors[i as usize % self.colors.len().max(1)];
        let style = |i: u16| ratatui::style::Style::new().fg(color(i)).bg(self.bg);
        if area.height < 6 {
            let y = area.y + area.height / 2;
            for i in 0..count {
                let s = tiny(self.mood, self.step, i as u64);
                put(buf, left + i * CAT_W + 2, y, s, style(i));
            }
            return;
        }
        let jump = self.jump && matches!(self.mood, Mood::Party) && area.height >= 7;
        // A little below the middle, with room above to jump and for z's.
        let floor = area.y + (area.height / 2 + 4).min(area.height - 1);
        for i in 0..count {
            let p = pose(self.mood, self.step, i as u64);
            // Only the middle cat jumps, so the row doesn't look like one block.
            let lift = (jump && i == count / 2) as u16;
            let x = left + i * CAT_W + 1;
            for (row, line) in p.iter().enumerate() {
                let y = (floor + row as u16).saturating_sub(4 + lift);
                put(buf, x, y, line, style(i));
            }
            if self.mood == Mood::Sleep {
                // z's drift up, one cat after another.
                let t = (self.clock + i as u64 * 2) % 4;
                let zs = ["z", "z", "Z", ""];
                for (k, z) in zs.iter().enumerate().take(t as usize + 1) {
                    let y = floor.saturating_sub(3 + k as u16);
                    put(buf, x + 8 + k as u16, y, z, style(i));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poses_line_up() {
        for p in [
            UP, LEFT, RIGHT, SQUAT, SWAY_L, SWAY_R, LISTEN, NOD, READ, BLINK, SLEEP,
        ] {
            for line in p {
                assert!(line.chars().count() < CAT_W as usize, "{line}");
                assert!(line.is_ascii(), "{line}");
            }
        }
    }

    #[test]
    fn draws_at_any_size() {
        for mood in [
            Mood::Party,
            Mood::Groove,
            Mood::Sway,
            Mood::Listen,
            Mood::Read,
            Mood::Sleep,
        ] {
            for (w, h) in [(120, 30), (40, 8), (13, 6), (9, 3), (7, 1), (0, 0)] {
                let area = Rect::new(0, 0, w, h);
                let mut buf = Buffer::empty(area);
                for step in 0..8 {
                    Cats {
                        mood,
                        step,
                        jump: step % 2 == 0,
                        clock: step,
                        colors: &[Color::Red, Color::Green],
                        bg: Color::Black,
                    }
                    .render(area, &mut buf);
                }
            }
        }
    }

    /// `cargo test show_cats -- --ignored --nocapture` prints every mood.
    #[test]
    #[ignore]
    fn show_cats() {
        for mood in [
            Mood::Party,
            Mood::Groove,
            Mood::Sway,
            Mood::Listen,
            Mood::Read,
            Mood::Sleep,
        ] {
            for step in 0..4 {
                let area = Rect::new(0, 0, 50, 7);
                let mut buf = Buffer::empty(area);
                Cats {
                    mood,
                    step,
                    jump: step == 2,
                    clock: step,
                    colors: &[Color::Reset],
                    bg: Color::Reset,
                }
                .render(area, &mut buf);
                println!("{} {step}", mood.label());
                for y in 0..7 {
                    let row: String = (0..50).map(|x| buf[(x, y)].symbol().to_string()).collect();
                    println!("|{row}|");
                }
            }
        }
    }
}
