use crate::anim::Anim;
use std::time::Instant;

pub const KEYS: &str = "[space] pause  [+-] speed  [ ] circles  [n p] next/prev  [r] restart  [q] quit";

pub struct Player {
    pub t: f64,
    pub speed: f64,
    pub pause: bool,
    pub k: usize,
    last: Instant,
}

impl Player {
    pub fn new(k: usize) -> Player {
        Player { t: 0.0, speed: 1.0, pause: false, k, last: Instant::now() }
    }

    pub fn key(&mut self, c: char, a: &mut Anim, mk: &dyn Fn(usize) -> Anim) -> bool {
        let end = a.len;
        match c {
            'q' => return false,
            ' ' => self.pause = !self.pause,
            '+' | '=' => self.speed *= 1.5,
            '-' => self.speed /= 1.5,
            'n' => self.t = (self.t.floor() + 1.0).min(end),
            'p' => self.t = if self.t - self.t.floor() > 0.1 { self.t.floor() } else { (self.t.floor() - 1.0).max(0.0) },
            'r' => self.t = 0.0,
            ']' | '[' => {
                self.k = if c == ']' { (self.k * 2).min(4096) } else { (self.k / 2).max(2) };
                *a = mk(self.k);
            }
            _ => {}
        }
        true
    }

    pub fn tick(&mut self, a: &Anim, sec: f64) {
        let dt = self.last.elapsed().as_secs_f64();
        self.last = Instant::now();
        if !self.pause {
            self.t = (self.t + dt * self.speed / sec).min(a.len);
        }
    }

    pub fn status(&self, a: &Anim) -> String {
        format!(
            "{:.1}/{:.1}  circles {}  speed {:.2}x{}",
            self.t,
            a.len,
            a.tr.first().map_or(self.k, |t| t.terms.len()),
            self.speed,
            if self.pause { " (paused)" } else { "" }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::build;
    use crate::quant::Quant;
    use crate::trace::Region;

    fn mk(k: usize) -> Anim {
        let l = (0..64)
            .map(|i| {
                let a = i as f64 / 64.0 * std::f64::consts::TAU;
                (50.0 + 20.0 * a.cos(), 50.0 + 20.0 * a.sin())
            })
            .collect::<Vec<_>>();
        let q = Quant { w: 100, h: 100, pal: vec![[0; 3]], lab: vec![] };
        let regs: Vec<_> = (0..3).map(|_| Region { shapes: vec![], color: 0, area: 1, loops: vec![l.clone()] }).collect();
        build(&q, &regs, k, 1)
    }

    #[test]
    fn keys() {
        let mut a = mk(16);
        let mut p = Player::new(16);
        assert!(p.key('n', &mut a, &mk) && p.t == 1.0);
        p.key('n', &mut a, &mk);
        p.key('p', &mut a, &mk);
        assert_eq!(p.t, 1.0);
        p.t = 2.5;
        p.key('p', &mut a, &mk);
        assert_eq!(p.t, 2.0);
        for _ in 0..5 {
            p.key('n', &mut a, &mk);
        }
        assert_eq!(p.t, a.len);
        p.key('r', &mut a, &mk);
        assert_eq!(p.t, 0.0);
        p.key('[', &mut a, &mk);
        assert_eq!((p.k, a.tr[0].terms.len()), (8, 8));
        assert!(!p.key('q', &mut a, &mk));
    }
}
