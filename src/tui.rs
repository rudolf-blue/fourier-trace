use crate::anim::Anim;
use crate::play::{Player, KEYS};
use crate::raster::{draw, Img, Plot};
use crate::{Pt, Rgb};
use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::style::{Color, Print, ResetColor, SetBackgroundColor, SetForegroundColor};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{execute, queue};
use std::io::{self, Write};
use std::time::Duration;

const BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

pub struct Canvas {
    pub cw: usize,
    pub ch: usize,
    pub ox: f64,
    pub oy: f64,
    pub dots: Vec<u8>,
    pub fg: Vec<Rgb>,
    pub bg: Img,
}

impl Canvas {
    pub fn new(cw: usize, ch: usize, ox: f64, oy: f64, bg: Rgb) -> Canvas {
        Canvas { cw, ch, ox, oy, dots: vec![0; cw * ch], fg: vec![[255; 3]; cw * ch], bg: Img::new(cw * 2, ch * 4, bg) }
    }

    pub fn cell(&self, i: usize) -> (Rgb, Rgb, u8) {
        let (x, y) = (i % self.cw * 2, i / self.cw * 4);
        let px: Vec<Rgb> = (0..8).map(|k| self.bg.px[(y + k / 2) * self.bg.w + x + k % 2]).collect();
        let count = |c: &Rgb| px.iter().filter(|p| *p == c).count();
        let m1 = *px.iter().max_by_key(|c| count(c)).unwrap();
        if self.dots[i] != 0 {
            return (m1, self.fg[i], self.dots[i]);
        }
        let Some(&m2) = px.iter().filter(|&&c| c != m1).max_by_key(|c| count(c)) else { return (m1, m1, 0) };
        let d = |a: Rgb, b: Rgb| (0..3).map(|j| (a[j] as i32 - b[j] as i32).pow(2)).sum::<i32>();
        let bits = (0..8).filter(|&k| d(px[k], m2) < d(px[k], m1)).fold(0, |b, k| b | BITS[k / 2][k % 2]);
        (m1, m2, bits)
    }
}

impl Plot for Canvas {
    fn dot(&mut self, x: f64, y: f64, c: Rgb) {
        let (x, y) = (x + self.ox, y + self.oy);
        if x < 0.0 || y < 0.0 {
            return;
        }
        let (x, y) = (x as usize, y as usize);
        if x >= self.cw * 2 || y >= self.ch * 4 {
            return;
        }
        let i = y / 4 * self.cw + x / 2;
        self.dots[i] |= BITS[y % 4][x % 2];
        self.fg[i] = c;
    }

    fn fill(&mut self, loops: &[Vec<Pt>], c: Rgb) {
        let ls: Vec<Vec<Pt>> = loops.iter().map(|l| l.iter().map(|p| (p.0 + self.ox, p.1 + self.oy)).collect()).collect();
        self.bg.scan(&ls, c);
    }
}

fn col(c: Rgb, tc: bool) -> Color {
    if tc {
        return Color::Rgb { r: c[0], g: c[1], b: c[2] };
    }
    let q = |v: u8| (v as u16 * 5 + 127) / 255;
    Color::AnsiValue((16 + 36 * q(c[0]) + 6 * q(c[1]) + q(c[2])) as u8)
}

fn show(o: &mut impl Write, a: &Anim, t: f64, cw: usize, ch: usize, tc: bool) -> io::Result<()> {
    let s = (cw as f64 * 2.0 / a.w as f64).min(ch as f64 * 4.0 / a.h as f64);
    let (ox, oy) = ((cw as f64 * 2.0 - a.w as f64 * s) / 2.0, (ch as f64 * 4.0 - a.h as f64 * s) / 2.0);
    let mut cv = Canvas::new(cw, ch, ox, oy, a.th.bg);
    draw(a, t, [s, 0.0, 0.0], &mut cv);
    let (mut lf, mut lb) = (None, None);
    for y in 0..ch {
        queue!(o, MoveTo(0, y as u16))?;
        for x in 0..cw {
            let (b, f, bits) = cv.cell(y * cw + x);
            if lb != Some(b) {
                queue!(o, SetBackgroundColor(col(b, tc)))?;
                lb = Some(b);
            }
            if bits != 0 && lf != Some(f) {
                queue!(o, SetForegroundColor(col(f, tc)))?;
                lf = Some(f);
            }
            let g = if bits == 0 { ' ' } else { char::from_u32(0x2800 + bits as u32).unwrap() };
            queue!(o, Print(g))?;
        }
    }
    Ok(())
}

pub fn run(mk: &dyn Fn(usize) -> Anim, k: usize, sec: f64) -> io::Result<()> {
    let mut o = io::stdout();
    terminal::enable_raw_mode()?;
    execute!(o, EnterAlternateScreen, Hide)?;
    let r = play(&mut o, mk, k, sec);
    execute!(o, ResetColor, Show, LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;
    r
}

fn play(o: &mut impl Write, mk: &dyn Fn(usize) -> Anim, k: usize, sec: f64) -> io::Result<()> {
    // apple terminal has no truecolor
    let tc = std::env::var("TERM_PROGRAM").as_deref() != Ok("Apple_Terminal");
    let mut a = mk(k);
    let mut p = Player::new(k);
    loop {
        while event::poll(Duration::ZERO)? {
            let Event::Key(e) = event::read()? else { continue };
            if e.kind != KeyEventKind::Press {
                continue;
            }
            let c = match e.code {
                KeyCode::Char('c') if e.modifiers.contains(KeyModifiers::CONTROL) => 'q',
                KeyCode::Esc => 'q',
                KeyCode::Right => 'n',
                KeyCode::Left => 'p',
                KeyCode::Char(c) => c,
                _ => continue,
            };
            if !p.key(c, &mut a, mk) {
                return Ok(());
            }
        }
        p.tick(&a, sec);
        let (cw, ch) = terminal::size()?;
        let (cw, ch) = (cw as usize, (ch as usize).saturating_sub(1));
        if cw >= 4 && ch >= 2 {
            show(o, &a, p.t, cw, ch, tc)?;
        }
        let st = format!(" {}  {KEYS}", p.status(&a));
        queue!(o, MoveTo(0, ch as u16), ResetColor, Print(format!("{:w$.w$}", st, w = cw)))?;
        o.flush()?;
        std::thread::sleep(Duration::from_millis(33));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_bits() {
        let mut c = Canvas::new(4, 2, 0.0, 0.0, [0; 3]);
        c.dot(3.0, 5.0, [1; 3]);
        assert_eq!(c.dots[4 + 1], 0x10);
        assert_eq!(c.fg[5], [1; 3]);
        c.dot(-1.0, 0.0, [1; 3]);
        c.dot(8.0, 0.0, [1; 3]);
        assert_eq!(c.dots.iter().filter(|&&d| d != 0).count(), 1);
    }

    #[test]
    fn solid_inside_dots_on_edges() {
        let mut c = Canvas::new(4, 2, 0.0, 0.0, [0; 3]);
        c.fill(&[vec![(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)]], [7; 3]);
        assert!((0..8).all(|i| c.cell(i) == ([7; 3], [7; 3], 0)));
        let mut c = Canvas::new(4, 2, 0.0, 0.0, [0; 3]);
        c.fill(&[vec![(0.0, 0.0), (2.0, 0.0), (2.0, 1.0), (1.0, 1.0), (1.0, 4.0), (0.0, 4.0)]], [9; 3]);
        let (b, f, bits) = c.cell(0);
        assert_eq!((b, f), ([9; 3], [0; 3]));
        assert_eq!(bits, 0x10 | 0x20 | 0x80);
    }

    #[test]
    fn colors_256() {
        assert_eq!(col([255, 0, 0], false), Color::AnsiValue(196));
        assert_eq!(col([0, 0, 0], false), Color::AnsiValue(16));
    }
}
