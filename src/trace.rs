use crate::quant::{comps, from_oklab, oklab, Quant};
use crate::{Pt, Rgb};
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub col: Rgb,
    pub fill: bool,
    pub paths: Vec<(Vec<Pt>, bool)>,
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn vectorize(q: &Quant, img: &[Rgb]) -> String {
    let (id, n) = comps(&q.lab, q.w, q.h);
    let mut px = vec![vec![]; n];
    for (i, &c) in id.iter().enumerate() {
        px[c as usize].push(i);
    }
    px.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let shapes: Vec<Shape> = px
        .iter()
        .map(|ps| {
            let c = id[ps[0]];
            let paths = edge_loops(ps, &id, c, q.w, q.h).into_iter().map(|l| (l.iter().map(|p| (p.0 as f64, p.1 as f64)).collect(), true)).collect();
            let s = ps.iter().fold([0f64; 3], |s, &i| {
                let o = oklab(img[i]);
                [0, 1, 2].map(|j| s[j] + o[j] as f64)
            });
            Shape { col: from_oklab(s.map(|v| (v / ps.len() as f64) as f32)), fill: true, paths }
        })
        .collect();
    svg(q.w, q.h, None, &shapes, "", 1.0)
}

pub fn svg(w: usize, h: usize, bg: Option<Rgb>, shapes: &[Shape], extra: &str, sw: f64) -> String {
    let mut s = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}">"#);
    if let Some(c) = bg {
        write!(s, r#"<rect width="100%" height="100%" fill="{}"/>"#, hex(c)).unwrap();
    }
    for sh in shapes {
        let mut d = String::new();
        for (l, closed) in &sh.paths {
            for (i, p) in l.iter().enumerate() {
                let r = |v: f64| (v * 100.0).round() / 100.0;
                write!(d, "{}{} {}", if i == 0 { "M" } else { "L" }, r(p.0), r(p.1)).unwrap();
            }
            if *closed {
                d.push('Z');
            }
        }
        let c = hex(sh.col);
        if sh.fill {
            write!(s, r#"<path fill="{c}" fill-rule="evenodd" stroke="{c}" stroke-width="{sw}" stroke-linejoin="round" d="{d}"{extra}/>"#).unwrap();
        } else {
            write!(s, r#"<path fill="none" stroke="{c}" stroke-width="{sw}" stroke-linejoin="round" d="{d}"{extra}/>"#).unwrap();
        }
    }
    s + "</svg>"
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let i = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[i..].split('"').next()
}

fn color(v: &str) -> Option<Rgb> {
    let v = v.strip_prefix('#')?;
    let n = u32::from_str_radix(v, 16).ok()?;
    Some(match v.len() {
        6 => [(n >> 16) as u8, (n >> 8) as u8, n as u8],
        3 => [(n >> 8 & 15) as u8 * 17, (n >> 4 & 15) as u8 * 17, (n & 15) as u8 * 17],
        _ => return None,
    })
}

pub fn parse(s: &str) -> Result<(usize, usize, Vec<Shape>), String> {
    let vb = s.split_once("viewBox=\"").and_then(|x| x.1.split('"').next()).ok_or("svg: no viewBox")?;
    let vb: Vec<f64> = vb.split([' ', ',']).filter_map(|x| x.parse().ok()).collect();
    if vb.len() != 4 || vb[2] < 1.0 || vb[3] < 1.0 {
        return Err("svg: bad viewBox".into());
    }
    let mut out = vec![];
    for tag in s.split("<path").skip(1).map(|t| t.split('>').next().unwrap_or("")) {
        let (fill, stroke) = (attr(tag, "fill").and_then(color), attr(tag, "stroke").and_then(color));
        let Some(col) = fill.or(stroke) else { continue };
        let paths = path(attr(tag, "d").unwrap_or(""), (vb[0], vb[1]))?;
        out.push(Shape { col, fill: fill.is_some(), paths });
    }
    Ok((vb[2].ceil() as usize, vb[3].ceil() as usize, out))
}

fn path(d: &str, o: Pt) -> Result<Vec<(Vec<Pt>, bool)>, String> {
    let mut toks = vec![];
    let mut num = String::new();
    for ch in d.chars() {
        let starts = ch.is_ascii_alphabetic() && ch != 'e' || ch == '-' && !num.ends_with('e') || ch == ' ' || ch == ',';
        if starts && !num.is_empty() {
            toks.push(num.clone());
            num.clear();
        }
        if ch.is_ascii_alphabetic() && ch != 'e' {
            toks.push(ch.to_string());
        } else if ch != ' ' && ch != ',' {
            num.push(ch);
        }
    }
    if !num.is_empty() {
        toks.push(num);
    }
    let (mut out, mut cur, mut p, mut start, mut cmd) = (vec![], vec![], (0.0, 0.0), (0.0, 0.0), 'M');
    let mut it = toks.iter().peekable();
    let n = |it: &mut std::iter::Peekable<std::slice::Iter<String>>| it.next().and_then(|t| t.parse::<f64>().ok()).ok_or(format!("svg: bad path near {d:.40}"));
    while let Some(t) = it.peek() {
        if let Some(c) = t.chars().next().filter(|c| c.is_ascii_alphabetic()) {
            cmd = c;
            it.next();
            if c == 'Z' || c == 'z' {
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), true));
                }
                p = start;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { p } else { (0.0, 0.0) };
        p = match cmd.to_ascii_uppercase() {
            'M' | 'L' => (base.0 + n(&mut it)?, base.1 + n(&mut it)?),
            'H' => (base.0 + n(&mut it)?, p.1),
            'V' => (p.0, base.1 + n(&mut it)?),
            c => return Err(format!("svg: only straight paths (M L H V Z), got {c}")),
        };
        if cmd.eq_ignore_ascii_case(&'M') {
            if !cur.is_empty() {
                out.push((std::mem::take(&mut cur), false));
            }
            start = p;
            cmd = if rel { 'l' } else { 'L' };
        }
        cur.push((p.0 - o.0, p.1 - o.1));
    }
    if !cur.is_empty() {
        out.push((cur, false));
    }
    Ok(out)
}

pub fn smooth(shapes: &mut [Shape], w: usize, h: usize) {
    let key = |p: Pt| ((p.0 * 1024.0).round() as i64, (p.1 * 1024.0).round() as i64);
    let mut ix: HashMap<(i64, i64), u32> = HashMap::new();
    let mut pos: Vec<Pt> = vec![];
    let mut ks: Vec<Vec<(Vec<u32>, bool)>> = vec![];
    for sh in shapes.iter() {
        let mut v = vec![];
        for (l, closed) in &sh.paths {
            let mut k = Vec::with_capacity(l.len());
            for &p in l {
                k.push(*ix.entry(key(p)).or_insert_with(|| {
                    pos.push(p);
                    pos.len() as u32 - 1
                }));
            }
            v.push((k, *closed));
        }
        ks.push(v);
    }
    let (w, h) = (w as f64, h as f64);
    relax(&ks, &mut pos, w, h);
    // one shared midpoint per edge
    let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
    for (l, closed) in ks.iter_mut().flatten() {
        let n = l.len();
        let mut v = Vec::with_capacity(2 * n);
        for i in 0..n {
            v.push(l[i]);
            if *closed || i + 1 < n {
                let (a, b) = (l[i], l[(i + 1) % n]);
                v.push(*mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    let (p, q) = (pos[a as usize], pos[b as usize]);
                    pos.push(((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0));
                    pos.len() as u32 - 1
                }));
            }
        }
        *l = v;
    }
    relax(&ks, &mut pos, w, h);
    for (sh, k) in shapes.iter_mut().zip(&ks) {
        sh.paths = k.iter().map(|(l, c)| (l.iter().map(|&i| pos[i as usize]).collect(), *c)).collect();
    }
}

fn relax(ks: &[Vec<(Vec<u32>, bool)>], pos: &mut [Pt], w: f64, h: f64) {
    let mut nb: Vec<Vec<u32>> = vec![vec![]; pos.len()];
    for (l, closed) in ks.iter().flatten() {
        let n = l.len();
        for i in 0..n {
            if *closed || i + 1 < n {
                let (a, b) = (l[i], l[(i + 1) % n]);
                if a != b && !nb[a as usize].contains(&b) {
                    nb[a as usize].push(b);
                    nb[b as usize].push(a);
                }
            }
        }
    }
    let mut next = pos.to_vec();
    for k in [0.5, -0.53].repeat(4) {
        for (v, ns) in nb.iter().enumerate() {
            if ns.len() < 2 {
                continue;
            }
            let p = pos[v];
            let m = ns.iter().fold((0.0, 0.0), |s, &q| (s.0 + pos[q as usize].0, s.1 + pos[q as usize].1));
            let (mx, my) = (m.0 / ns.len() as f64, m.1 / ns.len() as f64);
            let fx = p.0 <= 0.0 || p.0 >= w;
            let fy = p.1 <= 0.0 || p.1 >= h;
            next[v] = (if fx { p.0 } else { p.0 + k * (mx - p.0) }, if fy { p.1 } else { p.1 + k * (my - p.1) });
        }
        pos.copy_from_slice(&next);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn area(l: &[Pt]) -> f64 {
        (0..l.len())
            .map(|i| {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum::<f64>()
            / 2.0
    }

    fn square() -> Quant {
        let lab = (0..400)
            .map(|i| {
                let (x, y) = (i % 20, i / 20);
                u8::from((5..15).contains(&x) && (5..15).contains(&y))
            })
            .collect();
        Quant { w: 20, h: 20, pal: vec![[0; 3], [255; 3]], lab }
    }

    fn shapes(q: &Quant) -> Vec<Shape> {
        let px: Vec<Rgb> = q.lab.iter().map(|&l| q.pal[l as usize]).collect();
        let (w, h, mut s) = parse(&vectorize(q, &px)).unwrap();
        smooth(&mut s, w, h);
        s
    }

    #[test]
    fn square_and_hole() {
        let rs = shapes(&square());
        assert_eq!(rs.len(), 2);
        assert_eq!(rs[0].col, [0; 3]);
        let mut a: Vec<f64> = rs[0].paths.iter().map(|l| area(&l.0)).collect();
        a.sort_by(f64::total_cmp);
        assert!((a[0] + 100.0).abs() < 3.0 && (a[1] - 400.0).abs() < 1e-9, "{a:?}");
        assert!((area(&rs[1].paths[0].0) - 100.0).abs() < 3.0);
    }

    #[test]
    fn own_average_colour() {
        let q = Quant { w: 4, h: 2, pal: vec![[0; 3]], lab: vec![0; 8] };
        let px = [[10, 20, 30], [30, 40, 50]].repeat(4);
        let (_, _, s) = parse(&vectorize(&q, &px)).unwrap();
        assert_eq!(s[0].col, [20, 30, 40]);
    }

    #[test]
    fn tiny_kept() {
        let mut q = square();
        q.lab = vec![0; 400];
        q.lab[0] = 1;
        assert_eq!(shapes(&q).len(), 2);
    }

    #[test]
    fn svg_round_trip() {
        let s = vec![Shape { col: [1, 2, 3], fill: true, paths: vec![(vec![(0.0, 0.0), (2.5, 0.0), (2.5, 1.0)], true)] }, Shape { col: [9, 9, 9], fill: false, paths: vec![(vec![(1.0, 1.0), (3.0, 2.0)], false)] }];
        assert_eq!(parse(&svg(4, 3, Some([0; 3]), &s, "", 1.0)).unwrap(), (4, 3, s));
    }

    #[test]
    fn path_commands() {
        let (_, _, s) = parse(r##"<svg viewBox="0 0 9 9"><path fill="#fff" d="M1 1h2v2H1z m4 0 l1-1"/></svg>"##).unwrap();
        assert_eq!(s[0].paths, vec![(vec![(1.0, 1.0), (3.0, 1.0), (3.0, 3.0), (1.0, 3.0)], true), (vec![(5.0, 1.0), (6.0, 0.0)], false)]);
        assert!(parse(r##"<svg viewBox="0 0 9 9"><path fill="#fff" d="M0 0C1 1 2 2 3 3"/></svg>"##).is_err());
    }

    fn inside(ls: &[(Vec<Pt>, bool)], p: Pt) -> bool {
        let mut n = false;
        for (l, _) in ls {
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
        let rs = shapes(&Quant { w: 30, h: 20, pal: vec![[0; 3], [1; 3], [2; 3]], lab });
        for i in 0..30 * 20 * 9 {
            let p = ((i % 90) as f64 / 3.0 + 0.17, (i / 90) as f64 / 3.0 + 0.11);
            let n = rs.iter().filter(|g| inside(&g.paths, p)).count();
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
        let ones: Vec<_> = shapes(&q).into_iter().filter(|r| r.col == [255; 3]).collect();
        assert_eq!(ones.len(), 2);
        assert!(ones.iter().all(|r| r.paths.len() == 1 && (area(&r.paths[0].0) - 4.0).abs() < 1.0));
    }
}
