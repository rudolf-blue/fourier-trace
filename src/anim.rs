use crate::fft::{chain, terms, Term};
use crate::quant::Quant;
use crate::trace::Region;
use crate::{Pt, Rgb};

pub struct Trace {
    pub reg: usize,
    pub slot: usize,
    pub terms: Vec<Term>,
    pub pts: Vec<Pt>,
}

pub struct Anim {
    pub w: usize,
    pub h: usize,
    pub col: Vec<Rgb>,
    pub done: Vec<usize>,
    pub tr: Vec<Trace>,
    pub len: usize,
}

#[derive(Default)]
pub struct Frame {
    pub fills: Vec<usize>,
    pub outlines: Vec<usize>,
    pub active: Vec<(usize, f64)>,
}

pub fn build(q: &Quant, regs: &[Region], k: usize, par: usize) -> Anim {
    let mut a = Anim { w: q.w, h: q.h, col: vec![], done: vec![], tr: vec![], len: 0 };
    for (r, reg) in regs.iter().enumerate() {
        for l in &reg.loops {
            let terms = terms(l, k);
            let n = l.len();
            let pts = (0..n).map(|i| *chain(&terms, i as f64 / n as f64).last().unwrap()).collect();
            a.tr.push(Trace { reg: r, slot: a.tr.len() / par, terms, pts });
        }
        a.col.push(q.pal[reg.color as usize]);
        a.done.push(a.tr.last().map_or(0, |t| t.slot));
    }
    a.len = a.tr.last().map_or(0, |t| t.slot + 1);
    a
}

impl Anim {
    pub fn frame(&self, t: f64) -> Frame {
        let (b, ph) = (t.floor() as usize, t - t.floor());
        let mut f = Frame { fills: (0..self.done.len()).filter(|&r| self.done[r] < b).collect(), ..Default::default() };
        for (i, tr) in self.tr.iter().enumerate() {
            if tr.slot == b {
                f.active.push((i, ph));
            } else if tr.slot < b && self.done[tr.reg] >= b {
                f.outlines.push(i);
            }
        }
        f
    }

    pub fn loops(&self, r: usize) -> Vec<&[Pt]> {
        self.tr.iter().filter(|x| x.reg == r).map(|x| x.pts.as_slice()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(n: usize, r: f64) -> Vec<Pt> {
        (0..n)
            .map(|i| {
                let a = i as f64 / n as f64 * std::f64::consts::TAU;
                (r * a.cos() + 50.0, r * a.sin() + 50.0)
            })
            .collect()
    }

    fn reg(c: u8, n: usize) -> Region {
        Region { color: c, area: 0, loops: (0..n).map(|i| circle(64, 10.0 + i as f64)).collect() }
    }

    fn q() -> Quant {
        Quant { w: 100, h: 100, pal: vec![[1; 3], [2; 3], [3; 3]], lab: vec![] }
    }

    #[test]
    fn batches() {
        let a = build(&q(), &[reg(0, 1), reg(1, 1), reg(2, 1)], 16, 2);
        assert_eq!(a.len, 2);
        assert_eq!(a.col, vec![[1; 3], [2; 3], [3; 3]]);
        let f = a.frame(0.5);
        assert_eq!((f.fills.len(), f.active.len()), (0, 2));
        let f = a.frame(1.5);
        assert_eq!(f.fills, vec![0, 1]);
        assert_eq!(f.active, vec![(2, 0.5)]);
        assert_eq!(a.frame(2.0).fills.len(), 3);
    }

    #[test]
    fn region_split_over_batches() {
        let a = build(&q(), &[reg(0, 3)], 16, 2);
        let f = a.frame(1.25);
        assert_eq!(f.outlines, vec![0, 1]);
        assert!(f.fills.is_empty());
        assert_eq!(a.loops(0).len(), 3);
    }

    #[test]
    fn empty() {
        let a = build(&q(), &[], 16, 8);
        assert_eq!(a.len, 0);
        let f = a.frame(0.0);
        assert!(f.fills.is_empty() && f.active.is_empty());
    }

    #[test]
    fn pts_follow_loop() {
        let a = build(&q(), &[reg(0, 1)], 64, 1);
        for (p, c) in a.tr[0].pts.iter().zip(circle(64, 10.0)) {
            assert!((p.0 - c.0).abs() < 1e-6 && (p.1 - c.1).abs() < 1e-6);
        }
    }
}
