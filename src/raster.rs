use crate::anim::{Anim, Frame};
use crate::fft::chain;
use crate::{Pt, Rgb};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub bg: Rgb,
    pub circ: Rgb,
    pub arm: Rgb,
    pub pen: Rgb,
}

pub const DARK: Theme = Theme { bg: [18, 18, 24], circ: [70, 70, 90], arm: [140, 140, 160], pen: [255, 255, 255] };
pub const NIGHT: Theme = Theme { bg: [13, 16, 27], circ: [48, 55, 78], arm: [98, 107, 134], pen: [235, 238, 245] };

pub trait Plot {
    // circles smaller than this are skipped
    fn tiny(&self) -> f64 {
        1.0
    }
    fn dot(&mut self, x: f64, y: f64, c: Rgb);
    fn fill(&mut self, loops: &[Vec<Pt>], c: Rgb);

    fn line(&mut self, a: Pt, b: Pt, c: Rgb) {
        let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().max(1.0) as usize;
        for i in 0..=n {
            let f = i as f64 / n as f64;
            self.dot(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f, c);
        }
    }

    fn path(&mut self, v: &[Pt], closed: bool, c: Rgb, _wd: f64) {
        for w in v.windows(2) {
            self.line(w[0], w[1], c);
        }
        if closed && v.len() > 1 {
            self.line(v[v.len() - 1], v[0], c);
        }
    }

    fn glow(&mut self, _v: &[Pt], _closed: bool, _c: Rgb) {}

    fn cover(&mut self, _a: &Anim, _r: usize, _v: Tf) {}

    fn circle(&mut self, o: Pt, r: f64, c: Rgb, wd: f64) {
        let n = (r * 1.5).clamp(8.0, 200.0) as usize;
        let v: Vec<Pt> = (0..n)
            .map(|i| {
                let a = i as f64 / n as f64 * std::f64::consts::TAU;
                (o.0 + r * a.cos(), o.1 + r * a.sin())
            })
            .collect();
        self.path(&v, true, c, wd);
    }
}

#[derive(Clone)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Rgb>,
}

impl Img {
    pub fn new(w: usize, h: usize, c: Rgb) -> Img {
        Img { w, h, px: vec![c; w * h] }
    }

    pub fn scan(&mut self, loops: &[Vec<Pt>], c: Rgb) {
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
    }
}

impl Img {
    pub fn cover_at(&mut self, a: &Anim, r: usize, v: Tf, cell: Pt, off: Pt) {
        let Some(ps) = a.px.get(r) else { return };
        let span = |s: f64, c: f64, o: f64, vo: f64, n: usize| {
            let e = |s: f64| (((s * v[0] - vo + o) / c - 0.5).ceil().max(0.0) as usize).min(n);
            e(s)..e(s + 1.0)
        };
        for &i in ps {
            let (sx, sy) = ((i as usize % a.w) as f64, (i as usize / a.w) as f64);
            for y in span(sy, cell.1, off.1, v[2], self.h) {
                for x in span(sx, cell.0, off.0, v[1], self.w) {
                    self.px[y * self.w + x] = a.col[r];
                }
            }
        }
    }
}

impl Plot for Img {
    fn cover(&mut self, a: &Anim, r: usize, v: Tf) {
        self.cover_at(a, r, v, (1.0, 1.0), (0.0, 0.0));
    }

    fn dot(&mut self, x: f64, y: f64, c: Rgb) {
        let (x, y) = (x.floor(), y.floor());
        if x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = c;
        }
    }

    fn fill(&mut self, loops: &[Vec<Pt>], c: Rgb) {
        self.scan(loops, c);
        // stroke the edge too so neighbours meet
        for l in loops {
            self.path(l, true, c, 1.0);
        }
    }
}

#[derive(Clone)]
pub struct Aa {
    pub im: Img,
    pub lw: f64,
    cov: Vec<f32>,
    hit: Vec<usize>,
    lit: bool,
}

impl Aa {
    pub fn new(w: usize, h: usize, c: Rgb, lw: f64) -> Aa {
        Aa { im: Img::new(w, h, c), lw, cov: vec![0.0; w * h], hit: vec![], lit: false }
    }

    fn seg(&mut self, a: Pt, b: Pt, r: f64) {
        let (w, h) = (self.im.w as f64, self.im.h as f64);
        let x0 = (a.0.min(b.0) - r - 1.0).floor().max(0.0);
        let y0 = (a.1.min(b.1) - r - 1.0).floor().max(0.0);
        let x1 = (a.0.max(b.0) + r + 1.0).ceil().min(w);
        let y1 = (a.1.max(b.1) + r + 1.0).ceil().min(h);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = dx * dx + dy * dy;
        let top = (2.0 * r).min(1.0);
        let far = (r + 0.5) * (r + 0.5);
        let mut y = y0;
        while y < y1 {
            let mut x = x0;
            while x < x1 {
                let (px, py) = (x + 0.5 - a.0, y + 0.5 - a.1);
                let f = if l2 > 0.0 { ((px * dx + py * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let (ex, ey) = (px - f * dx, py - f * dy);
                let d2 = ex * ex + ey * ey;
                let c = if d2 < far { ((r + 0.5 - d2.sqrt()).min(top)) as f32 } else { 0.0 };
                if c > 0.0 {
                    let i = y as usize * self.im.w + x as usize;
                    if self.cov[i] == 0.0 {
                        self.hit.push(i);
                    }
                    self.cov[i] = self.cov[i].max(c);
                }
                x += 1.0;
            }
            y += 1.0;
        }
    }

    fn flush(&mut self, c: Rgb) {
        for &i in &self.hit {
            let (k, p) = (self.cov[i], &mut self.im.px[i]);
            for j in 0..3 {
                let v = (p[j] as f32 + (c[j] as f32 - p[j] as f32) * k).round() as u8;
                p[j] = if self.lit { p[j].max(v) } else { v };
            }
            self.cov[i] = 0.0;
        }
        self.hit.clear();
    }
}

impl Plot for Aa {
    fn cover(&mut self, a: &Anim, r: usize, v: Tf) {
        self.im.cover(a, r, v);
    }

    fn tiny(&self) -> f64 {
        2.0 * self.lw
    }

    fn dot(&mut self, x: f64, y: f64, c: Rgb) {
        self.seg((x, y), (x, y), self.lw / 2.0);
        self.flush(c);
    }

    fn line(&mut self, a: Pt, b: Pt, c: Rgb) {
        self.path(&[a, b], false, c, 1.0);
    }

    fn fill(&mut self, loops: &[Vec<Pt>], c: Rgb) {
        self.im.scan(loops, c);
        // one soft pixel around the edge
        for l in loops {
            self.path(l, true, c, 1.0 / self.lw);
        }
    }

    fn glow(&mut self, v: &[Pt], closed: bool, c: Rgb) {
        let bg = self.im.px[0];
        self.lit = true;
        for (k, wd) in [(0.05, 12.0), (0.09, 8.0), (0.14, 5.0), (0.22, 3.0)] {
            self.path(v, closed, [0, 1, 2].map(|j| (bg[j] as f64 + (c[j] as f64 - bg[j] as f64) * k) as u8), wd);
        }
        self.lit = false;
    }

    fn path(&mut self, v: &[Pt], closed: bool, c: Rgb, wd: f64) {
        let r = self.lw * wd / 2.0;
        for w in v.windows(2) {
            self.seg(w[0], w[1], r);
        }
        if closed && v.len() > 2 {
            self.seg(v[v.len() - 1], v[0], r);
        }
        if v.len() == 1 {
            self.seg(v[0], v[0], r);
        }
        self.flush(c);
    }
}

pub type Tf = [f64; 3];

fn at(v: Tf, q: &Pt) -> Pt {
    (q.0 * v[0] - v[1], q.1 * v[0] - v[2])
}

pub fn still(a: &Anim, f: &Frame, v: Tf, p: &mut impl Plot) {
    if a.keep {
        for &i in &f.outlines {
            done(a, i, v, p);
        }
    }
    for &r in &f.fills {
        paint(a, r, v, p);
    }
}

fn paint(a: &Anim, r: usize, v: Tf, p: &mut impl Plot) {
    p.cover(a, r, v);
    let ls: Vec<Vec<Pt>> = a.loops(r).iter().map(|l| l.iter().map(|q| at(v, q)).collect()).collect();
    p.fill(&ls, a.col[r]);
}

fn done(a: &Anim, i: usize, v: Tf, p: &mut impl Plot) {
    let l: Vec<Pt> = a.tr[i].pts.iter().map(|q| at(v, q)).collect();
    if a.keep {
        p.glow(&l, a.tr[i].span == 1.0, a.ink(i));
    }
    p.path(&l, a.tr[i].span == 1.0, a.ink(i), 1.0);
}

pub fn moving(a: &Anim, f: &Frame, v: Tf, p: &mut impl Plot) {
    let sc = |q: &Pt| at(v, q);
    if !a.keep {
        for &i in &f.outlines {
            done(a, i, v, p);
        }
    }
    for &(i, ph) in &f.active {
        let tr = &a.tr[i];
        let ch = chain(&tr.terms, ph * tr.span);
        for j in 1..ch.len() {
            let r = tr.terms[j].c.abs() * v[0];
            if r > p.tiny() {
                p.circle(sc(&ch[j - 1]), r, a.th.circ, 0.6);
            }
        }
        let arm: Vec<Pt> = ch.iter().map(sc).collect();
        p.path(&arm, false, a.th.arm, 0.7);
        let n = (ph * tr.pts.len() as f64) as usize;
        let v: Vec<Pt> = tr.pts[..n].iter().chain(ch.last()).map(sc).collect();
        p.path(&v, false, a.ink(i), 1.0);
    }
}

pub fn draw(a: &Anim, t: f64, v: Tf, p: &mut impl Plot) {
    let f = a.frame(t);
    still(a, &f, v, p);
    moving(a, &f, v, p);
}

pub struct Cache {
    ord: Vec<usize>,
    n: Option<usize>,
    v: Tf,
    base: Aa,
}

impl Cache {
    pub fn new(w: usize, h: usize, bg: Rgb, lw: f64) -> Cache {
        Cache { ord: vec![], n: None, v: [0.0; 3], base: Aa::new(w, h, bg, lw) }
    }

    pub fn render(&mut self, a: &Anim, t: f64, v: Tf, out: &mut Aa) {
        let end = |i: usize| if a.keep { a.tr[i].end() } else { a.done[i] };
        let n = if a.keep { a.tr.len() } else { a.done.len() };
        if self.ord.len() != n || self.v != v {
            self.v = v;
            self.ord = (0..n).collect();
            self.ord.sort_by(|&i, &j| end(i).total_cmp(&end(j)));
            self.n = None;
        }
        let m = self.ord.partition_point(|&i| end(i) <= t);
        match self.n {
            Some(n) if n == m => {}
            Some(n) if n < m => {
                for &i in &self.ord[n..m] {
                    if a.keep {
                        done(a, i, v, &mut self.base);
                    } else {
                        paint(a, i, v, &mut self.base);
                    }
                }
            }
            _ => {
                self.base.im.px.fill(a.th.bg);
                still(a, &a.frame(t), v, &mut self.base);
            }
        }
        self.n = Some(m);
        out.im.px.copy_from_slice(&self.base.im.px);
        moving(a, &a.frame(t), v, out);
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
        let a = build(&q, &[Region { px: vec![], color: 0, area: 0, loops: vec![l] }], 16, 1);
        let mut im = Img::new(100, 100, DARK.bg);
        draw(&a, 0.5, [1.0, 0.0, 0.0], &mut im);
        assert!(count(&im, DARK.pen) > 20 && count(&im, DARK.arm) > 0);
        let mut im = Img::new(100, 100, DARK.bg);
        draw(&a, a.len, [1.0, 0.0, 0.0], &mut im);
        assert!(count(&im, [200, 0, 0]) > 1000);
        assert_eq!(count(&im, DARK.pen), 0);
    }

    #[test]
    fn cache_matches_full_draw() {
        let l: Vec<Pt> = (0..64)
            .map(|i| {
                let a = i as f64 / 64.0 * std::f64::consts::TAU;
                (50.0 + 20.0 * a.cos(), 50.0 + 20.0 * a.sin())
            })
            .collect();
        let q = Quant { w: 100, h: 100, pal: vec![[200, 0, 0], [0, 0, 200]], lab: vec![] };
        let regs: Vec<Region> = (0..4)
            .map(|c| Region { px: (c * 2500..(c + 1) * 2500).map(|i| i as u32).collect(), color: c as u8 % 2, area: 1, loops: vec![l.iter().map(|p| (p.0 + c as f64, p.1)).collect()] })
            .collect();
        let mut a = build(&q, &regs, 16, 1);
        a.th = NIGHT;
        for keep in [true, false] {
            a.keep = keep;
            let mut c = Cache::new(100, 100, NIGHT.bg, 1.0);
            let mut out = Aa::new(100, 100, NIGHT.bg, 1.0);
            for t in [0.5, 1.5, 3.0, a.len] {
                c.render(&a, t, [1.0, 0.0, 0.0], &mut out);
            }
            let mut full = Aa::new(100, 100, NIGHT.bg, 1.0);
            draw(&a, a.len, [1.0, 0.0, 0.0], &mut full);
            assert!(out.im.px == full.im.px, "keep {keep}");
            if !keep {
                assert!(!full.im.px.contains(&NIGHT.bg), "every pixel covered");
            }
        }
    }
}
