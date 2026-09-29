use crate::fft::{chain, terms, Term};
use crate::quant::Quant;
use crate::raster::{Theme, DARK};
use crate::trace::Region;
use crate::{Pt, Rgb};

pub struct Trace {
    pub reg: usize,
    pub start: f64,
    pub dur: f64,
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
}

#[derive(Default)]
pub struct Frame {
    pub fills: Vec<usize>,
    pub outlines: Vec<usize>,
    pub active: Vec<(usize, f64)>,
}

fn perim(l: &[Pt]) -> f64 {
    (0..l.len()).map(|i| (l[(i + 1) % l.len()].0 - l[i].0).hypot(l[(i + 1) % l.len()].1 - l[i].1)).sum()
}

pub fn build(q: &Quant, regs: &[Region], k: usize, par: usize) -> Anim {
    let mut a = Anim { w: q.w, h: q.h, col: vec![], done: vec![], tr: vec![], len: 0.0, th: DARK, keep: false };
    let mut ps: Vec<f64> = regs.iter().flat_map(|r| r.loops.iter().map(|l| perim(l))).collect();
    ps.sort_by(f64::total_cmp);
    let mid = ps.get(ps.len() / 2).copied().unwrap_or(1.0).max(1e-9);
    let mut free = vec![0.0f64; par];
    for (r, reg) in regs.iter().enumerate() {
        let mut done: f64 = 0.0;
        for l in &reg.loops {
            let terms = terms(l, k);
            let n = l.len();
            let pts = (0..n).map(|i| *chain(&terms, i as f64 / n as f64).last().unwrap()).collect();
            let dur = (perim(l) / mid).sqrt().clamp(0.5, 2.5) * jitter(a.tr.len());
            let lane = (0..par).min_by(|&i, &j| free[i].total_cmp(&free[j])).unwrap();
            let start = free[lane];
            free[lane] += dur;
            done = done.max(start + dur);
            a.tr.push(Trace { reg: r, start, dur, terms, pts });
        }
        a.col.push(q.pal[reg.color as usize]);
        a.done.push(done);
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
        if !self.keep {
            f.fills = (0..self.done.len()).filter(|&r| self.done[r] <= t).collect();
        }
        for (i, tr) in self.tr.iter().enumerate() {
            if tr.start <= t && t < tr.end() {
                f.active.push((i, (t - tr.start) / tr.dur));
            } else if tr.end() <= t && (self.keep || self.done[tr.reg] > t) {
                f.outlines.push(i);
            }
        }
        f.outlines.sort_by(|&i, &j| self.tr[i].end().total_cmp(&self.tr[j].end()));
        f
    }

    // color of trace i's outline
    pub fn ink(&self, i: usize) -> Rgb {
        if self.keep { self.col[self.tr[i].reg] } else { self.th.pen }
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
    fn lanes_stay_full() {
        let regs: Vec<Region> = (0..40).map(|i| reg(i as u8 % 3, 1)).collect();
        let a = build(&q(), &regs, 16, 4);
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
        let a = build(&q(), &[reg(0, 1), reg(1, 1), reg(2, 1)], 16, 2);
        assert_eq!(a.col, vec![[1; 3], [2; 3], [3; 3]]);
        let (e0, e1) = (a.tr[0].end(), a.tr[1].end());
        let f = a.frame(e0.min(e1) - 1e-6);
        assert_eq!((f.fills.len(), f.active.len()), (0, 2));
        assert!(a.frame(e0).fills.contains(&0));
        assert_eq!(a.frame(a.len).fills.len(), 3);
        assert!(a.frame(a.len).active.is_empty());
    }

    #[test]
    fn longer_loops_take_longer() {
        let big = Region { color: 0, area: 0, loops: vec![circle(64, 40.0)] };
        let a = build(&q(), &[big, reg(1, 1), reg(2, 1)], 16, 1);
        assert!(a.tr[0].dur > a.tr[1].dur);
        assert_eq!(a.tr[1].start, a.tr[0].end());
    }

    #[test]
    fn region_waits_for_all_loops() {
        let a = build(&q(), &[reg(0, 3)], 16, 1);
        let f = a.frame(a.tr[2].start + 0.01);
        assert_eq!(f.outlines, vec![0, 1]);
        assert!(f.fills.is_empty());
        assert_eq!(a.loops(0).len(), 3);
    }

    #[test]
    fn keep_outlines() {
        let mut a = build(&q(), &[reg(0, 1), reg(1, 1), reg(2, 1)], 16, 2);
        a.keep = true;
        let f = a.frame(a.len);
        assert!(f.fills.is_empty());
        let mut o = f.outlines.clone();
        o.sort();
        assert_eq!(o, vec![0, 1, 2]);
        assert!(f.outlines.windows(2).all(|w| a.tr[w[0]].end() <= a.tr[w[1]].end()));
    }

    #[test]
    fn empty() {
        let a = build(&q(), &[], 16, 8);
        assert_eq!(a.len, 0.0);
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
