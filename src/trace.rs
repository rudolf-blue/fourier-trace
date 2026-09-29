use crate::quant::{comps, Quant};
use crate::Pt;
use std::collections::HashMap;

pub struct Region {
    pub color: u8,
    pub area: usize,
    pub loops: Vec<Vec<Pt>>,
    pub shapes: Vec<Vec<Pt>>,
}

type V = (i32, i32);

pub fn regions(q: &Quant, m: usize) -> Vec<Region> {
    let (id, n) = comps(&q.lab, q.w, q.h);
    let mut px = vec![vec![]; n];
    for (i, &c) in id.iter().enumerate() {
        px[c as usize].push(i);
    }
    let (w, h) = (q.w as i32, q.h as i32);
    let lab = |x: i32, y: i32| if x >= 0 && y >= 0 && x < w && y < h { id[(y * w + x) as usize] } else { u32::MAX };
    let cut = |(x, y): V| {
        let (a, b, c, d) = (lab(x - 1, y - 1), lab(x, y - 1), lab(x - 1, y), lab(x, y));
        (a != b) as u8 + (c != d) as u8 + (a != c) as u8 + (b != d) as u8 > 2 || (x == 0 || x == w) && (y == 0 || y == h)
    };
    let ls: Vec<Vec<Vec<V>>> = px.iter().enumerate().map(|(c, ps)| edge_loops(ps, &id, c as u32, q.w, q.h)).collect();
    let pos = relax(&ls, w, h);
    let mut seen: HashMap<(V, V), (usize, bool)> = HashMap::new();
    let mut pieces: Vec<Vec<Pt>> = vec![];
    let mut out = vec![];
    for (ps, l) in px.iter().zip(&ls) {
        let shapes: Vec<Vec<Pt>> = l.iter().map(|l| shape(l, &pos, &cut, &mut seen, &mut pieces)).collect();
        let loops = shapes.iter().map(|s| resample(s, m)).collect();
        out.push(Region { color: q.lab[ps[0]], area: ps.len(), loops, shapes });
    }
    out.sort_by(|a, b| b.area.cmp(&a.area));
    out
}

fn relax(ls: &[Vec<Vec<V>>], w: i32, h: i32) -> HashMap<V, Pt> {
    let mut nb: HashMap<V, Vec<V>> = HashMap::new();
    for l in ls.iter().flatten() {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            for (p, q) in [(a, b), (b, a)] {
                let e = nb.entry(p).or_default();
                if !e.contains(&q) {
                    e.push(q);
                }
            }
        }
    }
    let mut pos: HashMap<V, Pt> = nb.keys().map(|&v| (v, (v.0 as f64, v.1 as f64))).collect();
    for k in [0.5, -0.53, 0.5, -0.53, 0.5, -0.53] {
        let next: Vec<(V, Pt)> = nb
            .iter()
            .map(|(&v, ns)| {
                let p = pos[&v];
                let m = ns.iter().fold((0.0, 0.0), |s, q| (s.0 + pos[q].0, s.1 + pos[q].1));
                let (mx, my) = (m.0 / ns.len() as f64, m.1 / ns.len() as f64);
                let fx = v.0 == 0 || v.0 == w;
                let fy = v.1 == 0 || v.1 == h;
                (v, (if fx { p.0 } else { p.0 + k * (mx - p.0) }, if fy { p.1 } else { p.1 + k * (my - p.1) }))
            })
            .collect();
        pos.extend(next);
    }
    pos
}

fn shape(l: &[V], pos: &HashMap<V, Pt>, cut: &dyn Fn(V) -> bool, seen: &mut HashMap<(V, V), (usize, bool)>, pieces: &mut Vec<Vec<Pt>>) -> Vec<Pt> {
    let n = l.len();
    let f = |v: &V| pos[v];
    let mut get = |vs: Vec<V>, closed: bool| {
        let k = vs.len();
        let (i, rev) = *seen.entry((vs[0], vs[1])).or_insert_with(|| {
            let mut p: Vec<Pt> = vs.iter().map(f).collect();
            p = if closed { chaikin(&p) } else { chaikin_open(&p) };
            pieces.push(p);
            (pieces.len() - 1, false)
        });
        if !rev {
            seen.insert(if closed { (vs[0], vs[k - 1]) } else { (vs[k - 1], vs[k - 2]) }, (i, true));
        }
        let mut p = pieces[i].clone();
        if rev {
            p.reverse();
        }
        p
    };
    let js: Vec<usize> = (0..n).filter(|&i| cut(l[i])).collect();
    if js.is_empty() {
        let k = (0..n).min_by_key(|&i| l[i]).unwrap();
        return get(l[k..].iter().chain(&l[..k]).copied().collect(), true);
    }
    let mut out = vec![];
    for (a, &ja) in js.iter().enumerate() {
        let jb = js[(a + 1) % js.len()];
        let len = (jb + n - ja - 1) % n + 1;
        let vs: Vec<V> = (0..=len).map(|i| l[(ja + i) % n]).collect();
        let mut p = get(vs, false);
        p.pop();
        out.extend(p);
    }
    out
}

fn edge_loops(ps: &[usize], id: &[u32], c: u32, w: usize, h: usize) -> Vec<Vec<(i32, i32)>> {
    let inside = |x: i32, y: i32| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && id[y as usize * w + x as usize] == c;
    let mut out_e: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    for &i in ps {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        for (nx, ny, a, b) in [
            (x, y - 1, (x, y), (x + 1, y)),
            (x + 1, y, (x + 1, y), (x + 1, y + 1)),
            (x, y + 1, (x + 1, y + 1), (x, y + 1)),
            (x - 1, y, (x, y + 1), (x, y)),
        ] {
            if !inside(nx, ny) {
                out_e.entry(a).or_default().push(b);
            }
        }
    }
    let mut starts: Vec<_> = out_e.keys().copied().collect();
    starts.sort();
    let mut loops = vec![];
    for s in starts {
        while let Some(first) = out_e.get_mut(&s).and_then(|v| v.pop()) {
            let mut l = vec![s];
            let (mut prev, mut cur) = (s, first);
            while cur != s {
                l.push(cur);
                let d = (cur.0 - prev.0, cur.1 - prev.1);
                let r = (cur.0 - d.1, cur.1 + d.0);
                let v = out_e.get_mut(&cur).unwrap();
                let k = v.iter().position(|&e| e == r).unwrap_or(0);
                prev = cur;
                cur = v.swap_remove(k);
            }
            loops.push(l);
        }
    }
    loops
}

fn chaikin_open(l: &[Pt]) -> Vec<Pt> {
    let mut out = vec![l[0]];
    for w in l.windows(2) {
        let (a, b) = (w[0], w[1]);
        out.push((0.75 * a.0 + 0.25 * b.0, 0.75 * a.1 + 0.25 * b.1));
        out.push((0.25 * a.0 + 0.75 * b.0, 0.25 * a.1 + 0.75 * b.1));
    }
    out.push(l[l.len() - 1]);
    out
}

pub fn chaikin(l: &[Pt]) -> Vec<Pt> {
    let n = l.len();
    (0..n)
        .flat_map(|i| {
            let (a, b) = (l[i], l[(i + 1) % n]);
            let (ax, ay, bx, by) = (a.0, a.1, b.0, b.1);
            [(0.75 * ax + 0.25 * bx, 0.75 * ay + 0.25 * by), (0.25 * ax + 0.75 * bx, 0.25 * ay + 0.75 * by)]
        })
        .collect()
}

fn dist(a: Pt, b: Pt) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

pub fn perim(l: &[Pt]) -> f64 {
    (0..l.len()).map(|i| dist(l[i], l[(i + 1) % l.len()])).sum()
}

pub fn resample(l: &[Pt], m: usize) -> Vec<Pt> {
    let n = l.len();
    let seg: Vec<f64> = (0..n).map(|i| dist(l[i], l[(i + 1) % n])).collect();
    let tot: f64 = seg.iter().sum();
    let (mut i, mut acc) = (0, 0.0);
    let mut out = Vec::with_capacity(m);
    for k in 0..m {
        let t = tot * k as f64 / m as f64;
        while i + 1 < n && acc + seg[i] < t {
            acc += seg[i];
            i += 1;
        }
        let f = if seg[i] > 0.0 { (t - acc) / seg[i] } else { 0.0 };
        let (a, b) = (l[i], l[(i + 1) % n]);
        out.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
    }
    out
}

pub fn area(l: &[Pt]) -> f64 {
    (0..l.len())
        .map(|i| {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Quant {
        let lab = (0..400)
            .map(|i| {
                let (x, y) = (i % 20, i / 20);
                u8::from((5..15).contains(&x) && (5..15).contains(&y))
            })
            .collect();
        Quant { w: 20, h: 20, pal: vec![[0; 3], [255; 3]], lab }
    }

    #[test]
    fn square_and_hole() {
        let rs = regions(&square(), 256);
        assert_eq!(rs.len(), 2);
        assert_eq!(rs[0].color, 0);
        assert_eq!(rs[0].loops.len(), 2);
        let mut a: Vec<f64> = rs[0].loops.iter().map(|l| area(l)).collect();
        a.sort_by(f64::total_cmp);
        assert!((a[0] + 100.0).abs() < 2.0 && (a[1] - 400.0).abs() < 2.0, "{a:?}");
        assert_eq!(rs[1].loops.len(), 1);
        assert!((area(&rs[1].loops[0]) - 100.0).abs() < 2.0);
        assert!(rs.iter().all(|r| r.loops.iter().all(|l| l.len() == 256)));
    }

    #[test]
    fn tiny_kept() {
        let mut q = square();
        q.lab = vec![0; 400];
        q.lab[0] = 1;
        assert_eq!(regions(&q, 64).len(), 2);
    }

    fn inside(ls: &[Vec<Pt>], p: Pt) -> bool {
        let mut n = false;
        for l in ls {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                    n = !n;
                }
            }
        }
        n
    }

    #[test]
    fn shapes_tile() {
        let mut r = 7u32;
        let lab = (0..30 * 20)
            .map(|_| {
                r = r.wrapping_mul(1103515245).wrapping_add(12345);
                (r >> 16) as u8 % 3
            })
            .collect();
        let rs = regions(&Quant { w: 30, h: 20, pal: vec![[0; 3]; 3], lab }, 64);
        for i in 0..30 * 20 * 9 {
            let p = ((i % 90) as f64 / 3.0 + 0.17, (i / 90) as f64 / 3.0 + 0.11);
            let n = rs.iter().filter(|g| inside(&g.shapes, p)).count();
            assert_eq!(n, 1, "{p:?}");
        }
    }

    #[test]
    fn diagonal_touch() {
        let mut q = square();
        q.lab = vec![0; 400];
        for (x, y) in [(4, 4), (5, 4), (4, 5), (5, 5), (6, 6), (7, 6), (6, 7), (7, 7)] {
            q.lab[y * 20 + x] = 1;
        }
        let rs = regions(&q, 64);
        let ones: Vec<_> = rs.iter().filter(|r| r.color == 1).collect();
        assert_eq!(ones.len(), 2);
        assert!(ones.iter().all(|r| r.loops.len() == 1 && (area(&r.loops[0]) - 4.0).abs() < 0.5));
    }
}
