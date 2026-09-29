use crate::anim::{build, Anim};
use crate::quant::Quant;
use crate::raster::{draw, Img, Plot, BG};
use crate::trace::Region;
use crate::{Pt, Rgb};
use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::style::{Color, Print, ResetColor, SetBackgroundColor, SetForegroundColor};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use crossterm::{execute, queue};
use std::io::{self, Write};
use std::time::{Duration, Instant};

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
    pub fn new(cw: usize, ch: usize, ox: f64, oy: f64) -> Canvas {
        Canvas { cw, ch, ox, oy, dots: vec![0; cw * ch], fg: vec![[255; 3]; cw * ch], bg: Img::new(cw, ch, BG) }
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
        let ls: Vec<Vec<Pt>> = loops.iter().map(|l| l.iter().map(|p| ((p.0 + self.ox) / 2.0, (p.1 + self.oy) / 4.0)).collect()).collect();
        self.bg.fill(&ls, c);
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
    let mut cv = Canvas::new(cw, ch, ox, oy);
    draw(a, t, s, &mut cv);
    let (mut lf, mut lb) = (None, None);
    for y in 0..ch {
        queue!(o, MoveTo(0, y as u16))?;
        for x in 0..cw {
            let i = y * cw + x;
            if lb != Some(cv.bg.px[i]) {
                queue!(o, SetBackgroundColor(col(cv.bg.px[i], tc)))?;
                lb = Some(cv.bg.px[i]);
            }
            if cv.dots[i] != 0 && lf != Some(cv.fg[i]) {
                queue!(o, SetForegroundColor(col(cv.fg[i], tc)))?;
                lf = Some(cv.fg[i]);
            }
            let g = if cv.dots[i] == 0 { ' ' } else { char::from_u32(0x2800 + cv.dots[i] as u32).unwrap() };
            queue!(o, Print(g))?;
        }
    }
    Ok(())
}

pub fn run(q: &Quant, regs: &[Region], k: usize, par: usize, sec: f64) -> io::Result<()> {
    let mut o = io::stdout();
    terminal::enable_raw_mode()?;
    execute!(o, EnterAlternateScreen, Hide)?;
    let r = play(&mut o, q, regs, k, par, sec);
    execute!(o, ResetColor, Show, LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;
    r
}

fn play(o: &mut impl Write, q: &Quant, regs: &[Region], mut k: usize, par: usize, sec: f64) -> io::Result<()> {
    // apple terminal has no truecolor
    let tc = std::env::var("TERM_PROGRAM").as_deref() != Ok("Apple_Terminal");
    let mut a = build(q, regs, k, par);
    let (mut t, mut speed, mut pause, mut last) = (0.0_f64, 1.0_f64, false, Instant::now());
    loop {
        while event::poll(Duration::ZERO)? {
            let Event::Key(e) = event::read()? else { continue };
            if e.kind != KeyEventKind::Press {
                continue;
            }
            match e.code {
                KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                KeyCode::Char('c') if e.modifiers.contains(KeyModifiers::CONTROL) => return Ok(()),
                KeyCode::Char(' ') => pause = !pause,
                KeyCode::Char('+') | KeyCode::Char('=') => speed *= 1.5,
                KeyCode::Char('-') => speed /= 1.5,
                KeyCode::Char('n') => t = (t.floor() + 1.0).min(a.len as f64),
                KeyCode::Char(']') => {
                    k = (k * 2).min(1024);
                    a = build(q, regs, k, par);
                }
                KeyCode::Char('[') => {
                    k = (k / 2).max(2);
                    a = build(q, regs, k, par);
                }
                _ => {}
            }
        }
        let dt = last.elapsed().as_secs_f64();
        last = Instant::now();
        if !pause {
            t = (t + dt * speed / sec).min(a.len as f64);
        }
        let (cw, ch) = terminal::size()?;
        let (cw, ch) = (cw as usize, (ch as usize).saturating_sub(1));
        if cw >= 4 && ch >= 2 {
            show(o, &a, t, cw, ch, tc)?;
        }
        let st = format!(
            " {:.1}/{}  circles {}  speed {:.2}x{}  [space] pause  [+-] speed  [ ] circles  [n] next  [q] quit",
            t, a.len, a.tr.first().map_or(k, |t| t.terms.len()), speed, if pause { " (paused)" } else { "" }
        );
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
        let mut c = Canvas::new(4, 2, 0.0, 0.0);
        c.dot(3.0, 5.0, [1; 3]);
        assert_eq!(c.dots[4 + 1], 0x10);
        assert_eq!(c.fg[5], [1; 3]);
        c.dot(-1.0, 0.0, [1; 3]);
        c.dot(8.0, 0.0, [1; 3]);
        assert_eq!(c.dots.iter().filter(|&&d| d != 0).count(), 1);
    }

    #[test]
    fn fill_uses_cells() {
        let mut c = Canvas::new(4, 2, 0.0, 0.0);
        c.fill(&[vec![(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)]], [7; 3]);
        assert!(c.bg.px.iter().all(|&p| p == [7; 3]));
    }

    #[test]
    fn colors_256() {
        assert_eq!(col([255, 0, 0], false), Color::AnsiValue(196));
        assert_eq!(col([0, 0, 0], false), Color::AnsiValue(16));
    }
}
