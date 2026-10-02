use crate::fft::{curve, terms, Term};
use crate::raster::{Theme, DARK};
use crate::trace::{perim, resample, Shape};
use crate::{Pt, Rgb};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub struct Trace {
    pub reg: usize,
    pub start: f64,
    pub dur: f64,
    pub span: f64,
    pub terms: Vec<Term>,
    pub pts: Vec<Pt>,
}

impl Trace {
    pub fn end(&self) -> f64 {
        self.start + self.dur
    }
}

pub struct Anim {
    pub w: usize,
    pub h: usize,
    pub col: Vec<Rgb>,
    pub done: Vec<f64>,
    pub tr: Vec<Trace>,
    pub len: f64,
    pub th: Theme,
    pub keep: bool,
    pub src: Vec<Shape>,
    pub order: bool,
}

#[derive(Default)]
pub struct Frame {
    pub outlines: Vec<usize>,
    pub active: Vec<(usize, f64)>,
}

pub fn build(w: usize, h: usize, shapes: &[Shape], k: usize, par: usize, m: usize) -> Anim {
    let mut items = vec![];
    for (r, sh) in shapes.iter().enumerate() {
        for (l, closed) in &sh.paths {
            let mut l = l.clone();
            if !closed {
                let back: Vec<Pt> = l[1..l.len().saturating_sub(1)].iter().rev().copied().collect();
                l.extend(back);
            }
            let n = ((perim(&l) / 2.0) as usize).next_power_of_two().clamp(32, m.max(32).next_power_of_two());
            items.push((r, resample(&l, n), if *closed { 1.0 } else { 0.5 }));
        }
    }
    let keep = !shapes.is_empty() && shapes.iter().all(|s| !s.fill);
    let len: Vec<f64> = items.iter().map(|x| perim(&x.1) * x.2).collect();
    let mut ps = len.clone();
    ps.sort_by(f64::total_cmp);
    let mid = ps.get(ps.len() / 2).copied().unwrap_or(1.0).max(1e-9);
    let mut a = Anim { w, h, done: vec![0.0; shapes.len()], col: shapes.iter().map(|s| s.col).collect(), tr: vec![], len: 0.0, th: DARK, keep, src: shapes.to_vec(), order: false };
    let par = par.clamp(1, items.len().max(1));
    let mut free: BinaryHeap<Reverse<(u64, usize)>> = (0..par).map(|l| Reverse((0, l))).collect();
    for (i, (r, l, span)) in items.into_iter().enumerate() {
        let terms = terms(&l, k);
        let mut pts = curve(&terms, l.len());
        pts.truncate((l.len() as f64 * span) as usize + 1);
        let d = (len[i] / mid).sqrt().clamp(0.5, 2.5) * jitter(i);
        let Reverse((t, lane)) = free.pop().unwrap();
        let start = f64::from_bits(t);
        free.push(Reverse(((start + d).to_bits(), lane)));
        a.done[r] = a.done[r].max(start + d);
        a.tr.push(Trace { reg: r, start, dur: d, span, terms, pts });
    }
    a.len = a.done.iter().copied().fold(0.0, f64::max);
    a
}

// deterministic 0.8..1.2 from the loop index
fn jitter(i: usize) -> f64 {
    let h = (i as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15) >> 40;
    0.8 + 0.4 * h as f64 / (1u64 << 24) as f64
}

impl Anim {
    pub fn frame(&self, t: f64) -> Frame {
        let mut f = Frame::default();
        for (i, tr) in self.tr.iter().enumerate() {
            if tr.start <= t && t < tr.end() {
                f.active.push((i, (t - tr.start) / tr.dur));
            } else if tr.end() <= t && self.fixed(i) > t {
                f.outlines.push(i);
            }
        }
        f.outlines.sort_by(|&i, &j| self.tr[i].end().total_cmp(&self.tr[j].end()));
        f
    }

    pub fn fixed(&self, i: usize) -> f64 {
        let r = self.tr[i].reg;
        match (self.stroke(r), self.order && r > 0) {
            (false, _) => self.done[r],
            (true, true) => self.tr[i].end().max(self.done[r - 1]),
            (true, false) => self.tr[i].end(),
        }
    }

    pub fn stroke(&self, r: usize) -> bool {
        self.keep || self.src.get(r).is_some_and(|s| !s.fill)
    }

    // color of trace i's outline
    pub fn ink(&self, i: usize) -> Rgb {
        if self.stroke(self.tr[i].reg) { self.col[self.tr[i].reg] } else { self.th.pen }
    }

    pub fn in_order(&mut self) {
        self.order = true;
        for r in 1..self.done.len() {
            self.done[r] = self.done[r].max(self.done[r - 1]);
        }
    }

    pub fn loops(&self, r: usize) -> Vec<&[Pt]> {
        self.src.get(r).map_or(vec![], |s| s.paths.iter().map(|l| l.0.as_slice()).collect())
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

    fn reg(c: u8, n: usize) -> Shape {
        Shape { nz: false, col: [c + 1; 3], fill: true, paths: (0..n).map(|i| (circle(64, 10.0 + i as f64), true)).collect() }
    }

    fn build(s: &[Shape], k: usize, par: usize) -> Anim {
        super::build(100, 100, s, k, par, 256)
    }

    fn fills(a: &Anim, t: f64) -> Vec<usize> {
        crate::raster::events(a).into_iter().filter(|e| !e.2 && e.0 <= t).map(|e| e.1).collect()
    }

    #[test]
    fn lanes_stay_full() {
        let regs: Vec<Shape> = (0..40).map(|i| reg(i as u8 % 3, 1)).collect();
        let a = build(&regs, 16, 4);
        let last_start = a.tr.iter().map(|t| t.start).fold(0.0, f64::max);
        let mut t = 0.0;
        while t < last_start {
            assert_eq!(a.frame(t).active.len(), 4, "at {t}");
            t += 0.01;
        }
        // ends spread out
        let mut ends: Vec<f64> = a.tr.iter().map(|t| t.end()).collect();
        ends.sort_by(f64::total_cmp);
        assert!(ends.windows(2).all(|w| w[1] - w[0] > 1e-6));
    }

    #[test]
    fn fills_when_done() {
        let a = build(&[reg(0, 1), reg(1, 1), reg(2, 1)], 16, 2);
        assert_eq!(a.col, vec![[1; 3], [2; 3], [3; 3]]);
        let (e0, e1) = (a.tr[0].end(), a.tr[1].end());
        let t = e0.min(e1) - 1e-6;
        assert_eq!((fills(&a, t).len(), a.frame(t).active.len()), (0, 2));
        assert!(fills(&a, e0).contains(&0));
        assert_eq!(fills(&a, a.len).len(), 3);
        assert!(a.frame(a.len).active.is_empty());
    }

    #[test]
    fn longer_loops_take_longer() {
        let big = Shape { nz: false, col: [1; 3], fill: true, paths: vec![(circle(64, 40.0), true)] };
        let a = build(&[big, reg(1, 1), reg(2, 1)], 16, 1);
        assert!(a.tr[0].dur > a.tr[1].dur);
        assert_eq!(a.tr[1].start, a.tr[0].end());
    }

    #[test]
    fn region_waits_for_all_loops() {
        let a = build(&[reg(0, 3)], 16, 1);
        let f = a.frame(a.tr[2].start + 0.01);
        assert_eq!(f.outlines, vec![0, 1]);
        assert!(fills(&a, a.tr[2].start + 0.01).is_empty());
        assert_eq!(a.loops(0).len(), 3);
    }

    #[test]
    fn in_order_fills() {
        let big = Shape { nz: false, col: [1; 3], fill: true, paths: vec![(circle(64, 40.0), true)] };
        let mut a = build(&[big, reg(1, 1)], 16, 2);
        assert!(a.done[1] < a.done[0]);
        a.in_order();
        assert_eq!(a.done[1], a.done[0]);
        assert_eq!(fills(&a, a.done[0]), vec![0, 1]);
    }

    #[test]
    fn keep_outlines() {
        let mut a = build(&[reg(0, 1), reg(1, 1), reg(2, 1)], 16, 2);
        a.keep = true;
        assert!(fills(&a, a.len).is_empty() && a.frame(a.len).outlines.is_empty());
        let e = crate::raster::events(&a);
        assert_eq!(e.len(), 3);
        assert!(e.iter().all(|e| e.2 && e.0 == a.tr[e.1].end()));
        assert!(e.windows(2).all(|w| w[0].0 <= w[1].0));
    }

    #[test]
    fn odd_inputs() {
        let a = super::build(100, 100, &[reg(0, 2)], 16, 0, 300);
        assert_eq!(a.tr.len(), 2);
        assert!(a.tr.iter().all(|t| t.pts.len().is_power_of_two()));
    }

    #[test]
    fn empty() {
        let a = build(&[], 16, 8);
        assert_eq!(a.len, 0.0);
        assert!(fills(&a, 0.0).is_empty() && a.frame(0.0).active.is_empty());
    }

    #[test]
    fn pts_follow_loop() {
        let a = build(&[reg(0, 1)], 64, 1);
        assert!(a.tr[0].pts.iter().all(|p| ((p.0 - 50.0).hypot(p.1 - 50.0) - 10.0).abs() < 0.1));
    }

    #[test]
    fn open_stroke_drawn_once() {
        let line = Shape { nz: false, col: [1; 3], fill: false, paths: vec![((0..40).map(|i| (10.0 + i as f64, 20.0)).collect(), false)] };
        let a = build(&[line], 256, 1);
        assert!(a.keep && a.tr[0].span == 0.5);
        let (p, q) = (a.tr[0].pts[0], *a.tr[0].pts.last().unwrap());
        assert!((p.0 - 10.0).abs() < 0.5 && (q.0 - 49.0).abs() < 0.5, "{p:?} {q:?}");
    }
}
