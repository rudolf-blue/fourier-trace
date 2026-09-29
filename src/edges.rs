use crate::quant::{comps, oklab, Quant};
use crate::Rgb;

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

pub fn ink(c: [f64; 3]) -> u8 {
    let mut c = c;
    while oklab(c.map(|v| v.round() as u8))[0] < 0.72 {
        let m = c.iter().copied().fold(0.0, f64::max);
        c = if m > 1.0 && m < 235.0 { c.map(|v| v * (1.08f64).min(255.0 / m)) } else { c.map(|v| v + (255.0 - v) * 0.08) };
    }
    let q = c.map(|v| ((v / 51.0).round() as u8).min(5));
    36 * q[0] + 6 * q[1] + q[2]
}

pub fn cube(i: u8) -> Rgb {
    [i / 36, i / 6 % 6, i % 6].map(|v| v * 51)
}

pub fn quant(px: &[Rgb], w: usize, h: usize, sigma: f64, frac: f64, min: usize, paper: Rgb) -> Quant {
    let m = mask(px, w, h, sigma, frac);
    let mut lab: Vec<u8> = m.iter().map(|&b| b as u8).collect();
    for y in 0..h.saturating_sub(1) {
        for x in 0..w {
            let i = y * w + x;
            if lab[i] == 0 {
                continue;
            }
            if x + 1 < w && lab[i + w + 1] == 1 && lab[i + 1] == 0 && lab[i + w] == 0 {
                lab[i + 1] = 1;
            }
            if x > 0 && lab[i + w - 1] == 1 && lab[i - 1] == 0 && lab[i + w] == 0 {
                lab[i - 1] = 1;
            }
        }
    }
    let (id, n) = comps(&lab, w, h);
    let chroma: Vec<f32> = px.iter().map(|&p| oklab(p)[1].hypot(oklab(p)[2])).collect();
    let mut sum = vec![[0f64; 4]; n];
    for i in 0..lab.len() {
        if lab[i] == 1 {
            let c = side(px, &chroma, w, h, i);
            let s = &mut sum[id[i] as usize];
            for j in 0..3 {
                s[j] += c[j] as f64;
            }
            s[3] += 1.0;
        }
    }
    let inks: Vec<u8> = sum.iter().map(|s| if s[3] > 0.0 { ink([0, 1, 2].map(|j| s[j] / s[3])) } else { 0 }).collect();
    for i in 0..lab.len() {
        if lab[i] == 1 {
            let c = id[i] as usize;
            lab[i] = if (sum[c][3] as usize) < min { 0 } else { 1 + inks[c] };
        }
    }
    let mut pal = vec![paper];
    pal.extend((0..216).map(cube));
    Quant { w, h, pal, lab }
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
            let k = cube(ink(c));
            assert!(oklab(k)[0] > 0.65, "{c:?} -> {k:?}");
        }
        let k = cube(ink([100.0, 10.0, 10.0]));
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
        assert!((5..15).any(|x| m[20 * 40 + x]) && (26..35).any(|x| m[20 * 40 + x]));
    }

    #[test]
    fn stroke_is_4_connected() {
        let q = quant(&square(), 40, 40, 1.0, 0.5, 1, [255; 3]);
        let (id, n) = comps(&q.lab, 40, 40);
        let inks: std::collections::HashSet<_> = (0..1600).filter(|&i| q.lab[i] > 0).map(|i| id[i]).collect();
        assert_eq!(inks.len(), 1, "{n}");
        assert!(q.lab.iter().all(|&l| l == 0 || oklab(q.pal[l as usize])[0] > 0.65));
    }

    #[test]
    fn short_strokes_dropped() {
        let q = quant(&square(), 40, 40, 1.0, 0.5, 1000, [255; 3]);
        assert!(q.lab.iter().all(|&l| l == 0));
    }
}
