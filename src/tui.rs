use crate::anim::Anim;
use crate::play::{Player, KEYS};
use crate::raster::{Cache, Img, Layer, Plot};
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
    base: Rgb,
}

impl Canvas {
    pub fn new(cw: usize, ch: usize, ox: f64, oy: f64, bg: Rgb) -> Canvas {
        Canvas { cw, ch, ox, oy, dots: vec![0; cw * ch], fg: vec![[255; 3]; cw * ch], bg: Img::new(cw * 2, ch * 4, bg), base: bg }
    }

    pub fn cell(&self, i: usize) -> (Rgb, Rgb, u8) {
        if self.dots[i] != 0 {
            return (self.base, self.fg[i], self.dots[i]);
        }
        let (x, y) = (i % self.cw * 2, i / self.cw * 4);
        let px: [Rgb; 8] = std::array::from_fn(|k| self.bg.px[(y + k / 2) * self.bg.w + x + k % 2]);
        let n = |c: Rgb| px.iter().filter(|&&p| p == c).count();
        let Some(m) = px.iter().copied().filter(|&p| p != self.base).max_by_key(|&c| n(c)) else { return (self.base, self.base, 0) };
        (self.base, m, (0..8).filter(|&k| px[k] == m).fold(0, |b, k| b | BITS[k / 2][k % 2]))
    }
}

impl Layer for Canvas {
    fn clear(&mut self, bg: Rgb) {
        self.dots.fill(0);
        self.bg.px.fill(bg);
    }
    fn copy(&mut self, from: &Self) {
        self.dots.copy_from_slice(&from.dots);
        self.fg.copy_from_slice(&from.fg);
        self.bg.px.copy_from_slice(&from.bg.px);
    }
}

impl Plot for Canvas {
    fn area(&self) -> [f64; 4] {
        [-self.ox, -self.oy, (self.cw * 2) as f64 - self.ox, (self.ch * 4) as f64 - self.oy]
    }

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

    fn fill(&mut self, loops: &[Vec<Pt>], c: Rgb, nz: bool) {
        let ls: Vec<Vec<Pt>> = loops.iter().map(|l| l.iter().map(|p| (p.0 + self.ox, p.1 + self.oy)).collect()).collect();
        self.bg.scan(&ls, c, nz);
    }
}

fn col(c: Rgb, tc: bool) -> Color {
    if tc {
        return Color::Rgb { r: c[0], g: c[1], b: c[2] };
    }
    let q = |v: u8| (v as u16 * 5 + 127) / 255;
    Color::AnsiValue((16 + 36 * q(c[0]) + 6 * q(c[1]) + q(c[2])) as u8)
}

struct Screen {
    cw: usize,
    k: usize,
    s: f64,
    cache: Cache<Canvas>,
    cv: Canvas,
    prev: Vec<Option<(Rgb, Rgb, u8)>>,
}

impl Screen {
    fn new(a: &Anim, cw: usize, ch: usize, k: usize) -> Screen {
        let s = (cw as f64 * 2.0 / a.w as f64).min(ch as f64 * 4.0 / a.h as f64);
        let (ox, oy) = ((cw as f64 * 2.0 - a.w as f64 * s) / 2.0, (ch as f64 * 4.0 - a.h as f64 * s) / 2.0);
        let cv = || Canvas::new(cw, ch, ox, oy, a.th.bg);
        Screen { cw, k, s, cache: Cache::new(cv()), cv: cv(), prev: vec![None; cw * ch] }
    }

    fn show(&mut self, o: &mut impl Write, a: &Anim, t: f64, tc: bool) -> io::Result<()> {
        self.cache.render(a, t, [self.s, 0.0, 0.0], &mut self.cv);
        let (mut lf, mut lb, mut at) = (None, None, usize::MAX);
        for i in 0..self.prev.len() {
            let c = self.cv.cell(i);
            if self.prev[i] == Some(c) {
                continue;
            }
            self.prev[i] = Some(c);
            let (b, f, bits) = c;
            if at != i {
                queue!(o, MoveTo((i % self.cw) as u16, (i / self.cw) as u16))?;
            }
            if lb != Some(b) {
                queue!(o, SetBackgroundColor(col(b, tc)))?;
                lb = Some(b);
            }
            if bits != 0 && lf != Some(f) {
                queue!(o, SetForegroundColor(col(f, tc)))?;
                lf = Some(f);
            }
            queue!(o, Print(if bits == 0 { ' ' } else { char::from_u32(0x2800 + bits as u32).unwrap() }))?;
            at = i + 1;
        }
        Ok(())
    }
}

pub fn run(mk: &dyn Fn(usize) -> Anim, k: usize, sec: f64) -> io::Result<()> {
    let mut o = io::stdout();
    terminal::enable_raw_mode()?;
    let r = execute!(o, EnterAlternateScreen, Hide).and_then(|_| play(&mut o, mk, k, sec));
    let back = execute!(o, ResetColor, Show, LeaveAlternateScreen);
    let raw = terminal::disable_raw_mode();
    r.and(back).and(raw)
}

fn play(o: &mut impl Write, mk: &dyn Fn(usize) -> Anim, k: usize, sec: f64) -> io::Result<()> {
    // apple terminal has no truecolor
    let tc = std::env::var("TERM_PROGRAM").as_deref() != Ok("Apple_Terminal");
    let mut a = mk(k);
    let mut p = Player::new(k);
    let mut scr: Option<Screen> = None;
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
            // a new size or circle count starts over
            if scr.as_ref().is_none_or(|x| x.cw != cw || x.prev.len() != cw * ch || x.k != p.k) {
                scr = Some(Screen::new(&a, cw, ch, p.k));
            }
            scr.as_mut().unwrap().show(o, &a, p.t, tc)?;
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
    use crate::anim::build;
    use crate::trace::Shape;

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
    fn fills_are_dots() {
        let mut c = Canvas::new(4, 2, 0.0, 0.0, [0; 3]);
        c.fill(&[vec![(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)]], [7; 3], false);
        assert!((0..8).all(|i| c.cell(i) == ([0; 3], [7; 3], 0xff)));
        let mut c = Canvas::new(4, 2, 0.0, 0.0, [0; 3]);
        c.fill(&[vec![(0.0, 0.0), (2.0, 0.0), (2.0, 1.0), (1.0, 1.0), (1.0, 4.0), (0.0, 4.0)]], [9; 3], false);
        assert_eq!(c.cell(0), ([0; 3], [9; 3], 0x01 | 0x02 | 0x04 | 0x40 | 0x08));
        c.fill(&[vec![(1.0, 1.0), (2.0, 1.0), (2.0, 4.0), (1.0, 4.0)]], [5; 3], false);
        assert_eq!(c.cell(0), ([0; 3], [9; 3], 0x01 | 0x02 | 0x04 | 0x40 | 0x08));
    }

    #[test]
    fn cache_matches_full_draw() {
        let l: Vec<Pt> = (0..64).map(|i| (i as f64 / 64.0 * std::f64::consts::TAU).sin_cos()).map(|(s, c)| (20.0 + 15.0 * c, 20.0 + 15.0 * s)).collect();
        let sh: Vec<Shape> = (0..3).map(|i| Shape { nz: false, col: [9 * i + 1; 3], fill: true, paths: vec![(l.iter().map(|p| (p.0 + i as f64 * 3.0, p.1)).collect(), true)] }).collect();
        let a = build(40, 40, &sh, 16, 1, 64);
        let mut c = Cache::new(Canvas::new(20, 10, 0.0, 0.0, a.th.bg));
        let mut out = Canvas::new(20, 10, 0.0, 0.0, a.th.bg);
        for t in [0.3, 1.2, 2.5, a.len] {
            c.render(&a, t, [1.0, 0.0, 0.0], &mut out);
        }
        let mut full = Canvas::new(20, 10, 0.0, 0.0, a.th.bg);
        crate::raster::draw(&a, a.len, [1.0, 0.0, 0.0], &mut full);
        assert!((0..200).all(|i| out.cell(i) == full.cell(i)));
    }

    #[test]
    fn colors_256() {
        assert_eq!(col([255, 0, 0], false), Color::AnsiValue(196));
        assert_eq!(col([0, 0, 0], false), Color::AnsiValue(16));
    }
}
