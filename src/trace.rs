use crate::quant::{comps, nb, Quant};
use crate::Pt;
use std::collections::HashMap;

pub struct Region {
    pub px: Vec<u32>,
    pub color: u8,
    pub area: usize,
    pub loops: Vec<Vec<Pt>>,
}

pub fn regions(q: &Quant, m: usize) -> Vec<Region> {
    let (id, n) = comps(&q.lab, q.w, q.h);
    let mut px = vec![vec![]; n];
    for (i, &c) in id.iter().enumerate() {
        px[c as usize].push(i);
    }
    let mut out = vec![];
    for (c, ps) in px.iter().enumerate() {
        let loops: Vec<_> = edge_loops(ps, &id, c as u32, q.w, q.h)
            .into_iter()
            .filter(|l| l.len() >= 8)
            .map(|l| resample(&chaikin(&l.iter().map(|p| (p.0 as f64, p.1 as f64)).collect::<Vec<_>>()), m))
            .collect();
        if !loops.is_empty() {
            out.push(Region { px: ps.iter().map(|&i| i as u32).collect(), color: q.lab[ps[0]], area: ps.len(), loops });
        }
    }
    out.sort_by(|a, b| b.area.cmp(&a.area));
    let mut own = vec![u32::MAX; id.len()];
    for (r, g) in out.iter().enumerate() {
        for &i in &g.px {
            own[i as usize] = r as u32;
        }
    }
    let mut left: Vec<usize> = (0..own.len()).filter(|&i| own[i] == u32::MAX).collect();
    while !left.is_empty() && !out.is_empty() {
        let n = left.len();
        left.retain(|&i| match nb(i, q.w, q.h).map(|j| own[j]).find(|&o| o != u32::MAX) {
            Some(o) => {
                own[i] = o;
                out[o as usize].px.push(i as u32);
                false
            }
            None => true,
        });
        if left.len() == n {
            break;
        }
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
    fn tiny_dropped() {
        let mut q = square();
        q.lab = vec![0; 400];
        q.lab[0] = 1;
        let rs = regions(&q, 64);
        assert_eq!(rs.len(), 1);
        assert_eq!(rs[0].loops.len(), 1);
        assert_eq!(rs[0].px.len(), 400);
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
