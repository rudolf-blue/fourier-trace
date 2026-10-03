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
    fn area(&self) -> [f64; 4];
    fn fill(&mut self, loops: &[Vec<Pt>], c: Rgb, nz: bool);

    fn line(&mut self, a: Pt, b: Pt, c: Rgb) {
        let (d, [x0, y0, x1, y1]) = ((b.0 - a.0, b.1 - a.1), self.area());
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, q) in [(-d.0, a.0 - x0 + 1.0), (d.0, x1 + 1.0 - a.0), (-d.1, a.1 - y0 + 1.0), (d.1, y1 + 1.0 - a.1)] {
            if p == 0.0 && q < 0.0 {
                return;
            }
            if p != 0.0 {
                let r = q / p;
                if p < 0.0 { t0 = t0.max(r) } else { t1 = t1.min(r) }
            }
        }
        if t0 > t1 {
            return;
        }
        let (a, b) = ((a.0 + d.0 * t0, a.1 + d.1 * t0), (a.0 + d.0 * t1, a.1 + d.1 * t1));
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

    pub fn scan(&mut self, loops: &[Vec<Pt>], c: Rgb, nz: bool) {
        let ys = loops.iter().flatten().map(|p| p.1);
        let (y0, y1) = ys.fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
        for y in (y0.max(0.0) as usize)..(y1.max(0.0).ceil() as usize).min(self.h) {
            let yc = y as f64 + 0.5;
            let mut xs = vec![];
            for l in loops {
                for i in 0..l.len() {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    if (a.1 <= yc) != (b.1 <= yc) {
                        // same x whichever way a shared edge is walked
                        let (a, b, dir) = if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) };
                        xs.push((a.0 + (yc - a.1) / (b.1 - a.1) * (b.0 - a.0), dir));
                    }
                }
            }
            xs.sort_by(|p, q| p.0.total_cmp(&q.0));
            let mut wind = 0;
            for p in xs.windows(2) {
                wind += p[0].1;
                if if nz { wind == 0 } else { wind % 2 == 0 } {
                    continue;
                }
                let x0 = (p[0].0 - 0.5).ceil().max(0.0) as usize;
                let x1 = ((p[1].0 - 0.5).ceil().max(0.0) as usize).min(self.w);
                for x in x0..x1 {
                    self.px[y * self.w + x] = c;
                }
            }
        }
    }
}

impl Plot for Img {
    fn area(&self) -> [f64; 4] {
        [0.0, 0.0, self.w as f64, self.h as f64]
    }

    fn dot(&mut self, x: f64, y: f64, c: Rgb) {
        let (x, y) = (x.floor(), y.floor());
        if x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = c;
        }
    }

    fn fill(&mut self, loops: &[Vec<Pt>], c: Rgb, nz: bool) {
        self.scan(loops, c, nz);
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
    cov: Vec<u8>,
    hit: Vec<usize>,
    lit: bool,
    bg: Rgb,
}

impl Aa {
    pub fn new(w: usize, h: usize, c: Rgb, lw: f64) -> Aa {
        Aa { im: Img::new(w, h, c), lw, cov: vec![0; w * h], hit: vec![], lit: false, bg: c }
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
            let (mut x, mut xe) = (x0, x1);
            if dy.abs() > 1e-9 {
                let rr = r + 1.0;
                let (ta, tb) = (((y - rr - a.1) / dy).clamp(0.0, 1.0), ((y + 1.0 + rr - a.1) / dy).clamp(0.0, 1.0));
                let (xa, xb) = (a.0 + ta * dx, a.0 + tb * dx);
                x = x.max((xa.min(xb) - rr).floor());
                xe = xe.min((xa.max(xb) + rr).ceil());
            }
            while x < xe {
                let (px, py) = (x + 0.5 - a.0, y + 0.5 - a.1);
                let f = if l2 > 0.0 { ((px * dx + py * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let (ex, ey) = (px - f * dx, py - f * dy);
                let d2 = ex * ex + ey * ey;
                let c = if d2 < far { ((r + 0.5 - d2.sqrt()).min(top) * 255.0).round() as u8 } else { 0 };
                if c > 0 {
                    let i = y as usize * self.im.w + x as usize;
                    if self.cov[i] == 0 {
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
            let (k, p) = (self.cov[i] as f32 / 255.0, &mut self.im.px[i]);
            for j in 0..3 {
                let v = (p[j] as f32 + (c[j] as f32 - p[j] as f32) * k).round() as u8;
                p[j] = if self.lit { p[j].max(v) } else { v };
            }
            self.cov[i] = 0;
        }
        self.hit.clear();
    }
}

impl Plot for Aa {
    fn area(&self) -> [f64; 4] {
        self.im.area()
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

    fn fill(&mut self, loops: &[Vec<Pt>], c: Rgb, nz: bool) {
        self.im.scan(loops, c, nz);
        // one soft pixel around the edge
        for l in loops {
            self.path(l, true, c, 1.0 / self.lw);
        }
    }

    fn glow(&mut self, v: &[Pt], closed: bool, c: Rgb) {
        let bg = self.bg;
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

pub fn still(a: &Anim, t: f64, v: Tf, p: &mut impl Plot) {
    for e in events(a).into_iter().take_while(|e| e.0 <= t) {
        bake(a, e, v, p);
    }
}

pub fn events(a: &Anim) -> Vec<(f64, usize, bool)> {
    let (mut e, mut i) = (vec![], 0);
    for r in 0..a.col.len() {
        let j = i + a.tr[i..].iter().take_while(|t| t.reg == r).count();
        if a.stroke(r) {
            e.extend((i..j).map(|k| (a.fixed(k), k, true)));
        } else {
            e.push((a.done[r], r, false));
        }
        i = j;
    }
    e.sort_by(|x, y| x.0.total_cmp(&y.0));
    e
}

fn bake(a: &Anim, e: (f64, usize, bool), v: Tf, p: &mut impl Plot) {
    if e.2 {
        done(a, e.1, v, p);
    } else {
        paint(a, e.1, v, p);
    }
}

fn paint(a: &Anim, r: usize, v: Tf, p: &mut impl Plot) {
    let ls: Vec<Vec<Pt>> = a.loops(r).iter().map(|l| l.iter().map(|q| at(v, q)).collect()).collect();
    p.fill(&ls, a.col[r], a.src[r].nz);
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
    for &i in &f.outlines {
        done(a, i, v, p);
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
    still(a, t, v, p);
    moving(a, &a.frame(t), v, p);
}

pub struct Cache<P> {
    ord: Vec<(f64, usize, bool)>,
    n: Option<usize>,
    v: Tf,
    base: P,
    #[cfg(test)]
    baked: usize,
}

// a canvas the cache can wipe and copy
pub trait Layer: Plot {
    fn clear(&mut self, bg: Rgb);
    fn copy(&mut self, from: &Self);
}

impl Layer for Aa {
    fn clear(&mut self, bg: Rgb) {
        self.bg = bg;
        self.im.px.fill(bg);
    }
    fn copy(&mut self, from: &Self) {
        self.im.px.copy_from_slice(&from.im.px);
    }
}

impl<P: Layer> Cache<P> {
    pub fn new(base: P) -> Cache<P> {
        Cache { ord: vec![], n: None, v: [0.0; 3], base, #[cfg(test)] baked: 0 }
    }

    pub fn render(&mut self, a: &Anim, t: f64, v: Tf, out: &mut P) {
        let n = a.tr.iter().filter(|t| a.stroke(t.reg)).count() + (0..a.col.len()).filter(|&r| !a.stroke(r)).count();
        if self.ord.len() != n || self.v != v {
            self.v = v;
            self.ord = events(a);
            self.n = None;
        }
        let m = self.ord.partition_point(|e| e.0 <= t);
        let from = match self.n {
            Some(n) if n <= m => n,
            _ => {
                self.base.clear(a.th.bg);
                0
            }
        };
        for &e in &self.ord[from..m] {
            bake(a, e, v, &mut self.base);
            #[cfg(test)]
            {
                self.baked += 1;
            }
        }
        self.n = Some(m);
        out.copy(&self.base);
        moving(a, &a.frame(t), v, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::build;
    use crate::quant::Quant;
    use crate::trace::{parse, smooth, vectorize, Shape};

    fn count(im: &Img, c: Rgb) -> usize {
        im.px.iter().filter(|&&p| p == c).count()
    }

    fn sq(a: f64, b: f64) -> Vec<Pt> {
        vec![(a, a), (b, a), (b, b), (a, b)]
    }

    #[test]
    fn far_lines_are_clipped() {
        let mut im = Img::new(10, 10, [0; 3]);
        let t = std::time::Instant::now();
        im.line((-1e9, 5.0), (1e9, 5.0), [9; 3]);
        im.line((50.0, 50.0), (60.0, 70.0), [9; 3]);
        assert!(t.elapsed().as_millis() < 50);
        assert_eq!(count(&im, [9; 3]), 10);
    }

    #[test]
    fn fill_square() {
        let mut im = Img::new(10, 10, [0; 3]);
        im.fill(&[sq(2.0, 6.0)], [9; 3], false);
        assert_eq!(count(&im, [9; 3]), 25);
    }

    #[test]
    fn fill_hole() {
        let mut im = Img::new(10, 10, [0; 3]);
        im.fill(&[sq(0.0, 10.0), sq(3.0, 7.0)], [9; 3], false);
        assert_eq!(count(&im, [9; 3]), 91);
        let mut im = Img::new(10, 10, [0; 3]);
        im.fill(&[sq(0.0, 10.0), sq(3.0, 7.0)], [9; 3], true);
        assert_eq!(count(&im, [9; 3]), 100);
        let mut im = Img::new(10, 10, [0; 3]);
        im.fill(&[sq(0.0, 10.0), sq(3.0, 7.0).into_iter().rev().collect()], [9; 3], true);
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
        let a = build(100, 100, &[Shape { nz: false, col: [200, 0, 0], fill: true, paths: vec![(l, true)] }], 16, 1, 256);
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
        let regs: Vec<Shape> = (0..4).map(|c| Shape { nz: false, col: [[200, 0, 0], [0, 0, 200]][c % 2], fill: true, paths: vec![(l.iter().map(|p| (p.0 + c as f64, p.1)).collect(), true)] }).collect();
        let mut a = build(100, 100, &regs, 16, 1, 256);
        a.th = NIGHT;
        for keep in [true, false] {
            a.keep = keep;
            let mut c = Cache::new(Aa::new(100, 100, NIGHT.bg, 1.0));
            let mut out = Aa::new(100, 100, NIGHT.bg, 1.0);
            for t in [0.5, 1.5, 3.0, a.len] {
                c.render(&a, t, [1.0, 0.0, 0.0], &mut out);
            }
            assert_eq!(c.baked, events(&a).len());
            let mut full = Aa::new(100, 100, NIGHT.bg, 1.0);
            draw(&a, a.len, [1.0, 0.0, 0.0], &mut full);
            assert!(out.im.px == full.im.px, "keep {keep}");
        }
    }

    #[test]
    fn mixed_fills_and_strokes() {
        let sq: Vec<Pt> = vec![(10.0, 10.0), (40.0, 10.0), (40.0, 40.0), (10.0, 40.0)];
        let line: Vec<Pt> = (0..30).map(|i| (5.0 + i as f64 * 3.0, 70.0)).collect();
        let sh = vec![Shape { nz: false, col: [200, 0, 0], fill: true, paths: vec![(sq, true)] }, Shape { nz: false, col: [0, 200, 0], fill: false, paths: vec![(line, false)] }];
        let a = build(100, 100, &sh, 64, 1, 256);
        assert!(!a.keep && !a.stroke(0) && a.stroke(1));
        let mut c = Cache::new(Aa::new(100, 100, a.th.bg, 1.0));
        let mut out = Aa::new(100, 100, a.th.bg, 1.0);
        for t in [0.5, a.tr[0].end(), a.len] {
            c.render(&a, t, [1.0, 0.0, 0.0], &mut out);
        }
        let mut full = Aa::new(100, 100, a.th.bg, 1.0);
        draw(&a, a.len, [1.0, 0.0, 0.0], &mut full);
        assert!(out.im.px == full.im.px);
        // the square is filled and the line stays drawn
        assert_eq!(full.im.px[25 * 100 + 25], [200, 0, 0]);
        assert!((68..72).map(|y| full.im.px[y * 100 + 50][1]).max().unwrap() > 90);
    }

    #[test]
    fn strokes_stay_on_top() {
        let sq: Vec<Pt> = vec![(5.0, 5.0), (95.0, 5.0), (95.0, 95.0), (5.0, 95.0)];
        let line: Vec<Pt> = vec![(40.0, 50.0), (60.0, 50.0)];
        let sh = vec![Shape { nz: false, col: [200, 0, 0], fill: true, paths: vec![(sq, true)] }, Shape { nz: false, col: [0, 200, 0], fill: false, paths: vec![(line, false)] }];
        let mut a = build(100, 100, &sh, 64, 2, 256);
        assert!(a.tr[1].end() < a.done[0]);
        a.in_order();
        assert_eq!(a.frame(a.tr[1].end()).outlines, vec![1]);
        let mut c = Cache::new(Aa::new(100, 100, a.th.bg, 1.0));
        let mut out = Aa::new(100, 100, a.th.bg, 1.0);
        for t in [a.tr[1].end(), a.len] {
            c.render(&a, t, [1.0, 0.0, 0.0], &mut out);
        }
        assert!((48..52).map(|y| out.im.px[y * 100 + 50][1]).max().unwrap() > 90);
    }

    #[test]
    fn fills_leave_no_gaps() {
        let mut r = 3u32;
        let lab = (0..40 * 30)
            .map(|_| {
                r = r.wrapping_mul(1103515245).wrapping_add(12345);
                (r >> 16) as u8 % 4
            })
            .collect();
        let q = Quant { w: 40, h: 30, pal: vec![[10, 0, 0], [0, 10, 0], [0, 0, 10], [9, 9, 9]], lab };
        let px: Vec<crate::Rgb> = q.lab.iter().map(|&l| q.pal[l as usize]).collect();
        let (w, h, mut sh) = parse(&vectorize(&q, &px)).unwrap();
        smooth(&mut sh, w, h);
        let mut a = build(w, h, &sh, 8, 4, 64);
        a.th.bg = [255, 0, 255];
        for s in [1.0, 2.3, 7.0] {
            let (w, h) = ((40.0 * s) as usize, (30.0 * s) as usize);
            let mut im = Aa::new(w, h, a.th.bg, 1.5);
            draw(&a, a.len, [s, 0.0, 0.0], &mut im);
            assert!(!im.im.px.iter().any(|p| p[0] > 20 || p[2] > 20 && p[1] < 5), "gap at scale {s}");
        }
    }
}
