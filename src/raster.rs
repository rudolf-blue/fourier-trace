use crate::anim::Anim;
use crate::fft::chain;
use crate::{Pt, Rgb};

pub const BG: Rgb = [18, 18, 24];
pub const CIRC: Rgb = [70, 70, 90];
pub const ARM: Rgb = [140, 140, 160];
pub const PEN: Rgb = [255, 255, 255];

pub trait Plot {
    fn dot(&mut self, x: f64, y: f64, c: Rgb);
    fn fill(&mut self, loops: &[Vec<Pt>], c: Rgb);

    fn line(&mut self, a: Pt, b: Pt, c: Rgb) {
        let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().max(1.0) as usize;
        for i in 0..=n {
            let f = i as f64 / n as f64;
            self.dot(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f, c);
        }
    }

    fn circle(&mut self, o: Pt, r: f64, c: Rgb) {
        let n = (r * 1.5).clamp(8.0, 200.0) as usize;
        let p = |i: usize| {
            let a = i as f64 / n as f64 * std::f64::consts::TAU;
            (o.0 + r * a.cos(), o.1 + r * a.sin())
        };
        for i in 0..n {
            self.line(p(i), p(i + 1), c);
        }
    }
}

pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Rgb>,
}

impl Img {
    pub fn new(w: usize, h: usize, c: Rgb) -> Img {
        Img { w, h, px: vec![c; w * h] }
    }
}

impl Plot for Img {
    fn dot(&mut self, x: f64, y: f64, c: Rgb) {
        let (x, y) = (x.floor(), y.floor());
        if x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = c;
        }
    }

    fn fill(&mut self, loops: &[Vec<Pt>], c: Rgb) {
        let ys = loops.iter().flatten().map(|p| p.1);
        let (y0, y1) = ys.fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
        for y in (y0.max(0.0) as usize)..(y1.max(0.0).ceil() as usize).min(self.h) {
            let yc = y as f64 + 0.5;
            let mut xs = vec![];
            for l in loops {
                for i in 0..l.len() {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    if (a.1 <= yc) != (b.1 <= yc) {
                        xs.push(a.0 + (yc - a.1) / (b.1 - a.1) * (b.0 - a.0));
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for p in xs.chunks_exact(2) {
                let x0 = (p[0] - 0.5).ceil().max(0.0) as usize;
                let x1 = ((p[1] - 0.5).ceil().max(0.0) as usize).min(self.w);
                for x in x0..x1 {
                    self.px[y * self.w + x] = c;
                }
            }
        }
        // stroke the edge too so neighbours meet
        for l in loops {
            for i in 0..l.len() {
                self.line(l[i], l[(i + 1) % l.len()], c);
            }
        }
    }
}

fn poly(p: &mut impl Plot, pts: impl Iterator<Item = Pt>, closed: bool) {
    let v: Vec<Pt> = pts.collect();
    for w in v.windows(2) {
        p.line(w[0], w[1], PEN);
    }
    if closed && v.len() > 1 {
        p.line(v[v.len() - 1], v[0], PEN);
    }
}

pub fn draw(a: &Anim, t: f64, s: f64, p: &mut impl Plot) {
    let sc = |q: &Pt| (q.0 * s, q.1 * s);
    let f = a.frame(t);
    for &r in &f.fills {
        let ls: Vec<Vec<Pt>> = a.loops(r).iter().map(|l| l.iter().map(sc).collect()).collect();
        p.fill(&ls, a.col[r]);
    }
    for &i in &f.outlines {
        poly(p, a.tr[i].pts.iter().map(sc), true);
    }
    for &(i, ph) in &f.active {
        let tr = &a.tr[i];
        let ch = chain(&tr.terms, ph);
        for j in 1..ch.len() {
            let r = tr.terms[j].c.abs() * s;
            if r > 1.0 {
                p.circle(sc(&ch[j - 1]), r, CIRC);
            }
            p.line(sc(&ch[j - 1]), sc(&ch[j]), ARM);
        }
        let n = (ph * tr.pts.len() as f64) as usize;
        poly(p, tr.pts[..n].iter().chain(ch.last()).map(sc), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::build;
    use crate::quant::Quant;
    use crate::trace::Region;

    fn count(im: &Img, c: Rgb) -> usize {
        im.px.iter().filter(|&&p| p == c).count()
    }

    fn sq(a: f64, b: f64) -> Vec<Pt> {
        vec![(a, a), (b, a), (b, b), (a, b)]
    }

    #[test]
    fn fill_square() {
        let mut im = Img::new(10, 10, [0; 3]);
        im.fill(&[sq(2.0, 6.0)], [9; 3]);
        assert_eq!(count(&im, [9; 3]), 25);
    }

    #[test]
    fn fill_hole() {
        let mut im = Img::new(10, 10, [0; 3]);
        im.fill(&[sq(0.0, 10.0), sq(3.0, 7.0)], [9; 3]);
        assert_eq!(count(&im, [9; 3]), 91);
    }

    #[test]
    fn line_len() {
        let mut im = Img::new(10, 10, [0; 3]);
        im.line((0.0, 0.0), (9.0, 0.0), [9; 3]);
        assert_eq!(count(&im, [9; 3]), 10);
    }

    #[test]
    fn draws_frame() {
        let l = (0..64)
            .map(|i| {
                let a = i as f64 / 64.0 * std::f64::consts::TAU;
                (50.0 + 20.0 * a.cos(), 50.0 + 20.0 * a.sin())
            })
            .collect();
        let q = Quant { w: 100, h: 100, pal: vec![[200, 0, 0]], lab: vec![] };
        let a = build(&q, &[Region { color: 0, area: 0, loops: vec![l] }], 16, 1);
        let mut im = Img::new(100, 100, BG);
        draw(&a, 0.5, 1.0, &mut im);
        assert!(count(&im, PEN) > 20 && count(&im, ARM) > 0);
        let mut im = Img::new(100, 100, BG);
        draw(&a, 1.0, 1.0, &mut im);
        assert!(count(&im, [200, 0, 0]) > 1000);
        assert_eq!(count(&im, PEN), 0);
    }
}
