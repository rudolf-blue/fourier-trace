use crate::Rgb;

pub struct Quant {
    pub w: usize,
    pub h: usize,
    pub pal: Vec<Rgb>,
    pub lab: Vec<u8>,
}

// box filter so the longest side is at most max
pub fn shrink(img: &[Rgb], w: usize, h: usize, max: usize) -> (Vec<Rgb>, usize, usize) {
    let f = w.max(h).div_ceil(max).max(1);
    if f == 1 {
        return (img.to_vec(), w, h);
    }
    let (nw, nh) = (w.div_ceil(f), h.div_ceil(f));
    let mut out = Vec::with_capacity(nw * nh);
    for y in 0..nh {
        for x in 0..nw {
            let mut s = [0u32; 4];
            for yy in y * f..((y + 1) * f).min(h) {
                for xx in x * f..((x + 1) * f).min(w) {
                    let p = img[yy * w + xx];
                    for c in 0..3 {
                        s[c] += p[c] as u32;
                    }
                    s[3] += 1;
                }
            }
            out.push([(s[0] / s[3]) as u8, (s[1] / s[3]) as u8, (s[2] / s[3]) as u8]);
        }
    }
    (out, nw, nh)
}

fn lin(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

#[allow(clippy::excessive_precision)]
pub fn oklab(p: Rgb) -> [f32; 3] {
    let (r, g, b) = (lin(p[0]), lin(p[1]), lin(p[2]));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

#[allow(clippy::excessive_precision)]
pub fn from_oklab(c: [f32; 3]) -> Rgb {
    let l = (c[0] + 0.3963377774 * c[1] + 0.2158037573 * c[2]).powi(3);
    let m = (c[0] - 0.1055613458 * c[1] - 0.0638541728 * c[2]).powi(3);
    let s = (c[0] - 0.0894841775 * c[1] - 1.2914855480 * c[2]).powi(3);
    let g = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        ((if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8
    };
    [
        g(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
        g(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
        g(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s),
    ]
}

fn d2(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

fn near(cs: &[[f32; 3]], p: &[f32; 3]) -> usize {
    let (mut b, mut bd) = (0, f32::MAX);
    for (i, c) in cs.iter().enumerate() {
        let d = d2(c, p);
        if d < bd {
            (b, bd) = (i, d);
        }
    }
    b
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

// k-means++ init then 10 lloyd steps
fn kmeans(px: &[[f32; 3]], k: usize) -> Vec<[f32; 3]> {
    let mut r = Rng(0x9e3779b97f4a7c15);
    let mut cs = vec![px[r.next() as usize % px.len()]];
    let mut ds = vec![f32::MAX; px.len()];
    while cs.len() < k {
        let c = cs[cs.len() - 1];
        for (d, p) in ds.iter_mut().zip(px) {
            *d = d.min(d2(&c, p));
        }
        let tot: f32 = ds.iter().sum();
        if tot == 0.0 {
            break;
        }
        let mut x = r.f() * tot;
        let i = ds.iter().position(|&d| { x -= d; x <= 0.0 }).unwrap_or(px.len() - 1);
        cs.push(px[i]);
    }
    for _ in 0..10 {
        let mut sum = vec![[0f32; 4]; cs.len()];
        for p in px {
            let s = &mut sum[near(&cs, p)];
            s[0] += p[0];
            s[1] += p[1];
            s[2] += p[2];
            s[3] += 1.0;
        }
        for (c, s) in cs.iter_mut().zip(&sum) {
            if s[3] > 0.0 {
                *c = [s[0] / s[3], s[1] / s[3], s[2] / s[3]];
            }
        }
    }
    cs
}

pub fn nb(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)]
        .into_iter()
        .filter(|p| p.0)
        .map(|p| p.1)
}

// 4-connected components of equal labels
pub fn comps(lab: &[u8], w: usize, h: usize) -> (Vec<u32>, usize) {
    let mut id = vec![u32::MAX; lab.len()];
    let (mut n, mut st) = (0, vec![]);
    for s in 0..lab.len() {
        if id[s] != u32::MAX {
            continue;
        }
        id[s] = n as u32;
        st.push(s);
        while let Some(i) = st.pop() {
            for j in nb(i, w, h) {
                if id[j] == u32::MAX && lab[j] == lab[s] {
                    id[j] = n as u32;
                    st.push(j);
                }
            }
        }
        n += 1;
    }
    (id, n)
}

fn despeck(lab: &mut [u8], w: usize, h: usize, min: usize) {
    for _ in 0..4 {
        let (id, n) = comps(lab, w, h);
        let (mut size, mut cl) = (vec![0usize; n], vec![0u8; n]);
        for (&c, &l) in id.iter().zip(lab.iter()) {
            size[c as usize] += 1;
            cl[c as usize] = l;
        }
        let key = |c: usize| (size[c], std::cmp::Reverse(c));
        let mut to: Vec<usize> = (0..n).collect();
        for i in 0..lab.len() {
            let c = id[i] as usize;
            if size[c] < min {
                for j in nb(i, w, h).map(|j| id[j] as usize) {
                    if key(j) > key(to[c]) {
                        to[c] = j;
                    }
                }
            }
        }
        let mut ord: Vec<usize> = (0..n).collect();
        ord.sort_by_key(|&c| std::cmp::Reverse(key(c)));
        for c in ord {
            to[c] = to[to[c]];
        }
        if (0..n).all(|c| to[c] == c) {
            break;
        }
        for (l, &c) in lab.iter_mut().zip(&id) {
            *l = cl[to[c as usize]];
        }
    }
}

pub fn quantize(img: &[Rgb], w: usize, h: usize, k: usize, min_area: usize) -> Quant {
    let ok: Vec<[f32; 3]> = img.iter().map(|&p| oklab(p)).collect();
    let step = (ok.len() / 20000).max(1);
    let samp: Vec<_> = ok.iter().step_by(step).copied().collect();
    let cs = kmeans(&samp, k);
    let mut lab = vec![0u8; ok.len()];
    let n = ok.len().div_ceil(std::thread::available_parallelism().map_or(1, |n| n.get()));
    std::thread::scope(|s| {
        for (l, o) in lab.chunks_mut(n).zip(ok.chunks(n)) {
            let cs = &cs;
            s.spawn(move || l.iter_mut().zip(o).for_each(|(l, p)| *l = near(cs, p) as u8));
        }
    });
    despeck(&mut lab, w, h, min_area);
    // palette is the mean rgb of each label
    let mut sum = vec![[0u64; 4]; cs.len()];
    for (&l, p) in lab.iter().zip(img) {
        let s = &mut sum[l as usize];
        for c in 0..3 {
            s[c] += p[c] as u64;
        }
        s[3] += 1;
    }
    let pal = sum
        .iter()
        .map(|s| [0, 1, 2].map(|c| s[c].checked_div(s[3]).unwrap_or(0) as u8))
        .collect();
    Quant { w, h, pal, lab }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn halves(w: usize, h: usize) -> Vec<Rgb> {
        (0..w * h).map(|i| if i % w < w / 2 { [255, 0, 0] } else { [0, 0, 255] }).collect()
    }

    #[test]
    fn two_colors() {
        let q = quantize(&halves(20, 20), 20, 20, 2, 1);
        assert_ne!(q.lab[0], q.lab[19]);
        assert_eq!(q.pal[q.lab[0] as usize], [255, 0, 0]);
        assert_eq!(q.pal[q.lab[19] as usize], [0, 0, 255]);
    }

    #[test]
    fn all_256_labels() {
        let img: Vec<Rgb> = (0..256 * 4).map(|i| [(i % 256) as u8, (i / 256 * 60) as u8, 0]).collect();
        let q = quantize(&img, 256, 4, 256, 1);
        assert_eq!(q.pal.len(), 256);
        assert!(q.lab.contains(&255));
    }

    #[test]
    fn oklab_round_trip() {
        for c in [[0, 0, 0], [255, 255, 255], [200, 30, 30], [12, 180, 90], [40, 60, 250], [128, 128, 128]] {
            let r = from_oklab(oklab(c));
            assert!((0..3).all(|j| (r[j] as i32 - c[j] as i32).abs() <= 1), "{c:?} -> {r:?}");
        }
    }

    #[test]
    fn more_clusters_than_colors() {
        let q = quantize(&halves(20, 20), 20, 20, 8, 1);
        assert_eq!(q.pal[q.lab[0] as usize], [255, 0, 0]);
        assert_eq!(q.pal[q.lab[19] as usize], [0, 0, 255]);
    }

    #[test]
    fn speck_absorbed() {
        let mut img = vec![[255u8; 3]; 400];
        for (x, y) in [(5, 5), (6, 5), (5, 6), (6, 6)] {
            img[y * 20 + x] = [0, 0, 0];
        }
        let q = quantize(&img, 20, 20, 2, 10);
        assert!(q.lab.iter().all(|&l| l == q.lab[0]));
    }

    #[test]
    fn comps_counts() {
        let q = quantize(&halves(20, 20), 20, 20, 2, 1);
        assert_eq!(comps(&q.lab, 20, 20).1, 2);
    }

    #[test]
    fn despeck_checkerboard() {
        let mut lab: Vec<u8> = (0..400).map(|i| ((i % 20 + i / 20) % 2) as u8).collect();
        despeck(&mut lab, 20, 20, 32);
        let (id, n) = comps(&lab, 20, 20);
        let mut size = vec![0; n];
        id.iter().for_each(|&c| size[c as usize] += 1);
        assert!(size.iter().all(|&s| s >= 32), "{size:?}");
    }

    #[test]
    fn shrink_box() {
        let img = vec![[10u8, 20, 30]; 1000 * 10];
        let (s, w, h) = shrink(&img, 1000, 10, 100);
        assert_eq!((w, h), (100, 1));
        assert_eq!(s.len(), 100);
        assert_eq!(s[0], [10, 20, 30]);
        // the last column survives
        let mut img = vec![[0u8; 3]; 601 * 600];
        (0..600).for_each(|y| img[y * 601 + 600] = [255, 0, 0]);
        let (s, w, _) = shrink(&img, 601, 600, 600);
        assert_eq!((w, s[w - 1]), (301, [255, 0, 0]));
    }
}
