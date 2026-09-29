use crate::quant::oklab;
use crate::trace::{chaikin, perim, resample};
use crate::{Pt, Rgb};

pub fn mask(px: &[Rgb], w: usize, h: usize, sigma: f64, frac: f64) -> Vec<bool> {
    let g = blur(&px.iter().map(|&p| oklab(p)[0]).collect::<Vec<_>>(), w, h, sigma);
    let at = |x: usize, y: usize| g[y.min(h - 1) * w + x.min(w - 1)];
    let (mut mag, mut dir) = (vec![0f32; w * h], vec![0u8; w * h]);
    for y in 0..h {
        for x in 0..w {
            let (xm, ym) = (x.saturating_sub(1), y.saturating_sub(1));
            let gx = at(x + 1, ym) + 2.0 * at(x + 1, y) + at(x + 1, y + 1) - at(xm, ym) - 2.0 * at(xm, y) - at(xm, y + 1);
            let gy = at(xm, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1) - at(xm, ym) - 2.0 * at(x, ym) - at(x + 1, ym);
            mag[y * w + x] = gx.hypot(gy);
            let a = gy.atan2(gx).to_degrees().rem_euclid(180.0);
            dir[y * w + x] = ((a + 22.5) / 45.0) as u8 % 4;
        }
    }
    let mut thin = vec![0f32; w * h];
    for y in 1..h.saturating_sub(1) {
        for x in 1..w - 1 {
            let i = y * w + x;
            let (a, b) = match dir[i] {
                0 => (i - 1, i + 1),
                1 => (i - w - 1, i + w + 1),
                2 => (i - w, i + w),
                _ => (i - w + 1, i + w - 1),
            };
            if mag[i] > mag[a] && mag[i] >= mag[b] {
                thin[i] = mag[i];
            }
        }
    }
    let mut v: Vec<f32> = thin.iter().copied().filter(|&m| m > 1e-3).collect();
    if v.is_empty() {
        return vec![false; w * h];
    }
    v.sort_by(f32::total_cmp);
    let hi = v[((1.0 - frac.clamp(0.001, 1.0)) * (v.len() - 1) as f64) as usize].max(0.02);
    let lo = hi * 0.5;
    let mut m = vec![false; w * h];
    let mut st: Vec<usize> = (0..w * h).filter(|&i| thin[i] >= hi).collect();
    for &i in &st {
        m[i] = true;
    }
    while let Some(i) = st.pop() {
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
            let (nx, ny) = (x + dx, y + dy);
            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                let j = ny as usize * w + nx as usize;
                if !m[j] && thin[j] >= lo {
                    m[j] = true;
                    st.push(j);
                }
            }
        }
    }
    m
}

fn blur(g: &[f32], w: usize, h: usize, sigma: f64) -> Vec<f32> {
    let r = (sigma * 3.0).ceil() as i64;
    let k: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp() as f32).collect();
    let ks: f32 = k.iter().sum();
    let pass = |src: &[f32], dx: i64, dy: i64| -> Vec<f32> {
        let mut out = vec![0f32; w * h];
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let mut s = 0.0;
                for (j, kv) in k.iter().enumerate() {
                    let o = j as i64 - r;
                    let (xx, yy) = ((x + o * dx).clamp(0, w as i64 - 1), (y + o * dy).clamp(0, h as i64 - 1));
                    s += kv * src[(yy * w as i64 + xx) as usize];
                }
                out[(y * w as i64 + x) as usize] = s / ks;
            }
        }
        out
    };
    pass(&pass(g, 1, 0), 0, 1)
}

fn side(px: &[Rgb], chroma: &[f32], w: usize, h: usize, i: usize) -> Rgb {
    let (x, y) = (i % w, i / w);
    let mut best = i;
    for yy in y.saturating_sub(2)..(y + 3).min(h) {
        for xx in x.saturating_sub(2)..(x + 3).min(w) {
            if chroma[yy * w + xx] > chroma[best] {
                best = yy * w + xx;
            }
        }
    }
    px[best]
}

pub fn ink(c: [f64; 3]) -> Rgb {
    let mut c = c;
    while oklab(c.map(|v| v.round() as u8))[0] < 0.72 {
        let m = c.iter().copied().fold(0.0, f64::max);
        c = if m > 1.0 && m < 235.0 { c.map(|v| v * (1.08f64).min(255.0 / m)) } else { c.map(|v| v + (255.0 - v) * 0.08) };
    }
    c.map(|v| (v / 51.0).round().min(5.0) as u8 * 51)
}

fn nbs(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = ((i % w) as i64, (i / w) as i64);
    [(0, -1), (1, 0), (0, 1), (-1, 0), (1, -1), (1, 1), (-1, 1), (-1, -1)]
        .into_iter()
        .map(move |(dx, dy)| (x + dx, y + dy))
        .filter(move |&(x, y)| x >= 0 && y >= 0 && x < w as i64 && y < h as i64)
        .map(move |(x, y)| y as usize * w + x as usize)
}

fn chains(m: &[bool], w: usize, h: usize) -> Vec<Vec<usize>> {
    let mut seen = vec![false; m.len()];
    let walk = |seen: &mut Vec<bool>, s: usize| {
        let (mut v, mut c, mut d) = (vec![], s, (0i64, 0i64));
        loop {
            let at = |i: usize| ((i % w) as i64 - (c % w) as i64, (i / w) as i64 - (c / w) as i64);
            let Some(n) = nbs(c, w, h).filter(|&i| m[i] && !seen[i]).min_by_key(|&i| {
                let e = at(i);
                (e.0 - d.0).abs() + (e.1 - d.1).abs()
            }) else { break };
            d = at(n);
            seen[n] = true;
            v.push(n);
            c = n;
        }
        v
    };
    let mut out = vec![];
    for pass in 0..2 {
        for i in 0..m.len() {
            if m[i] && !seen[i] && (pass == 1 || nbs(i, w, h).filter(|&j| m[j]).count() == 1) {
                seen[i] = true;
                let f = walk(&mut seen, i);
                let mut c = walk(&mut seen, i);
                c.reverse();
                c.push(i);
                c.extend(f);
                out.push(c);
            }
        }
    }
    out
}

fn join(mut cs: Vec<Vec<usize>>, w: usize, g: i64) -> Vec<(Vec<usize>, bool)> {
    let xy = |i: usize| ((i % w) as i64, (i / w) as i64);
    let tip = |c: &[usize], end: bool| {
        let (a, b) = if end { (c[c.len() - 1], c[c.len().saturating_sub(4)]) } else { (c[0], c[3.min(c.len() - 1)]) };
        let (p, q) = (xy(a), xy(b));
        (p, (p.0 - q.0, p.1 - q.1))
    };
    let mut closed = vec![false; cs.len()];
    loop {
        let mut best = None;
        let live: Vec<usize> = (0..cs.len()).filter(|&i| !cs[i].is_empty() && !closed[i]).collect();
        let mut ends = std::collections::HashMap::new();
        for &i in &live {
            for e in [false, true] {
                ends.insert(tip(&cs[i], e).0, (i, e));
            }
        }
        'find: for &i in &live {
            for e in [false, true] {
                let (p, d) = tip(&cs[i], e);
                for dy in -g..=g {
                    for dx in -g..=g {
                        let Some(&(j, f)) = ends.get(&(p.0 + dx, p.1 + dy)) else { continue };
                        if (j, f) == (i, e) || (dx, dy) == (0, 0) && i != j || dx * dx + dy * dy > g * g {
                            continue;
                        }
                        let (_, d2) = tip(&cs[j], f);
                        if d.0 * dx + d.1 * dy >= 0 && -(d2.0 * dx + d2.1 * dy) >= 0 {
                            best = Some((i, e, j, f));
                            break 'find;
                        }
                    }
                }
            }
        }
        let Some((i, e, j, f)) = best else { break };
        if i == j {
            closed[i] = cs[i].len() >= 8;
            if !closed[i] {
                break;
            }
            continue;
        }
        let (mut a, mut b) = (std::mem::take(&mut cs[i]), std::mem::take(&mut cs[j]));
        if !e {
            a.reverse();
        }
        if f {
            b.reverse();
        }
        a.extend(b);
        cs[i] = a;
    }
    // loops the walk already closed
    cs.into_iter().zip(closed).filter(|(c, _)| !c.is_empty()).map(|(c, k)| {
        let (p, q) = (xy(c[0]), xy(c[c.len() - 1]));
        let k = k || c.len() >= 8 && (p.0 - q.0).abs() <= 1 && (p.1 - q.1).abs() <= 1;
        (c, k)
    }).collect()
}

pub fn strokes(px: &[Rgb], w: usize, h: usize, sigma: f64, frac: f64, min: usize, m: usize) -> Vec<(Vec<Pt>, f64, Rgb)> {
    let mk = mask(px, w, h, sigma, frac);
    let chroma: Vec<f32> = px.iter().map(|&p| oklab(p)[1].hypot(oklab(p)[2])).collect();
    let mut out: Vec<_> = join(chains(&mk, w, h), w, 3)
        .into_iter()
        .filter(|(c, _)| c.len() >= min.max(3))
        .map(|(c, closed)| {
            let mut s = [0.0; 3];
            for &i in &c {
                let p = side(px, &chroma, w, h, i);
                for j in 0..3 {
                    s[j] += p[j] as f64 / c.len() as f64;
                }
            }
            let mut l: Vec<Pt> = c.iter().map(|&i| ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5)).collect();
            if !closed {
                let back: Vec<Pt> = l[1..l.len() - 1].iter().rev().copied().collect();
                l.extend(back);
            }
            for _ in 0..3 {
                l = chaikin(&l);
            }
            let n = ((perim(&l) / 2.0) as usize).next_power_of_two().clamp(32, m);
            (resample(&l, n), if closed { 1.0 } else { 0.5 }, ink(s))
        })
        .collect();
    out.sort_by(|a, b| (b.0.len() as f64 * b.1).total_cmp(&(a.0.len() as f64 * a.1)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // dark square on white
    fn square() -> Vec<Rgb> {
        (0..40 * 40).map(|i| if (10..30).contains(&(i % 40)) && (10..30).contains(&(i / 40)) { [0; 3] } else { [255; 3] }).collect()
    }

    #[test]
    fn inks_readable_on_dark() {
        for c in [[0.0; 3], [20.0, 20.0, 60.0], [120.0, 60.0, 30.0], [250.0; 3]] {
            let k = ink(c);
            assert!(oklab(k)[0] > 0.65, "{c:?} -> {k:?}");
        }
        let k = ink([100.0, 10.0, 10.0]);
        assert!(k[0] > 2 * k[1] && k[0] > 2 * k[2], "{k:?}");
    }

    #[test]
    fn flat_has_no_edges() {
        assert!(mask(&[[90; 3]; 400], 20, 20, 1.0, 0.2).iter().all(|&b| !b));
    }

    #[test]
    fn square_outline() {
        let m = mask(&square(), 40, 40, 1.0, 0.5);
        let n = m.iter().filter(|&&b| b).count();
        assert!((60..=110).contains(&n), "{n}");
        assert!(!m[20 * 40 + 20] && !m[2 * 40 + 2]);
    }

    #[test]
    fn square_is_one_closed_stroke() {
        let s = strokes(&square(), 40, 40, 1.0, 0.5, 4, 256);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].1, 1.0);
    }

    #[test]
    fn line_is_open_and_gaps_join() {
        let mut m = vec![false; 400];
        for x in (2..8).chain(10..18) {
            m[10 * 20 + x] = true;
        }
        let cs = join(chains(&m, 20, 20), 20, 3);
        assert_eq!(cs.len(), 1);
        assert_eq!((cs[0].0.len(), cs[0].1), (14, false));
    }

    #[test]
    fn short_strokes_dropped() {
        assert!(strokes(&square(), 40, 40, 1.0, 0.5, 1000, 256).is_empty());
    }
}
