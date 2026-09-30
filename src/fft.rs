use crate::Pt;
use std::f64::consts::PI;
use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct C(pub f64, pub f64);

impl Add for C {
    type Output = C;
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
}

impl Sub for C {
    type Output = C;
    fn sub(self, o: C) -> C {
        C(self.0 - o.0, self.1 - o.1)
    }
}

impl Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
}

impl C {
    pub fn cis(a: f64) -> C {
        C(a.cos(), a.sin())
    }
    pub fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
}

pub fn fft(a: &mut [C]) {
    let n = a.len();
    assert!(n.is_power_of_two());
    let mut j = 0;
    for i in 1..n {
        let mut b = n >> 1;
        while j & b != 0 {
            j ^= b;
            b >>= 1;
        }
        j |= b;
        if i < j {
            a.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let w = C::cis(-2.0 * PI / len as f64);
        for s in (0..n).step_by(len) {
            let mut t = C(1.0, 0.0);
            for k in 0..len / 2 {
                let (u, v) = (a[s + k], a[s + k + len / 2] * t);
                a[s + k] = u + v;
                a[s + k + len / 2] = u - v;
                t = t * w;
            }
        }
        len <<= 1;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Term {
    pub f: i32,
    pub c: C,
}

pub fn terms(pts: &[Pt], k: usize) -> Vec<Term> {
    let n = pts.len();
    let mut a: Vec<C> = pts.iter().map(|&(x, y)| C(x, y)).collect();
    fft(&mut a);
    let mut t: Vec<Term> = a
        .iter()
        .enumerate()
        .map(|(i, &c)| Term { f: if i <= n / 2 { i as i32 } else { i as i32 - n as i32 }, c: C(c.0 / n as f64, c.1 / n as f64) })
        .collect();
    t.sort_by(|a, b| (a.f != 0).cmp(&(b.f != 0)).then(b.c.abs().total_cmp(&a.c.abs())));
    t.truncate(k);
    t
}

pub fn curve(ts: &[Term], n: usize) -> Vec<Pt> {
    let mut a = vec![C(0.0, 0.0); n];
    for t in ts {
        let i = t.f.rem_euclid(n as i32) as usize;
        a[i] = a[i] + C(t.c.0, -t.c.1);
    }
    fft(&mut a);
    a.iter().map(|c| (c.0, -c.1)).collect()
}

pub fn chain(ts: &[Term], t: f64) -> Vec<Pt> {
    let mut p = C(0.0, 0.0);
    ts.iter()
        .map(|x| {
            p = p + x.c * C::cis(2.0 * PI * x.f as f64 * t);
            (p.0, p.1)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wobble() -> Vec<Pt> {
        (0..64)
            .map(|i| {
                let a = i as f64 / 64.0 * 2.0 * PI;
                (3.0 * a.cos() + (5.0 * a).sin(), 2.0 * a.sin() + 10.0)
            })
            .collect()
    }

    #[test]
    fn matches_dft() {
        let x: Vec<C> = (0..16).map(|i| C((i as f64 * 0.7).sin(), (i as f64 * 1.3).cos())).collect();
        let mut y = x.clone();
        fft(&mut y);
        for (k, &yk) in y.iter().enumerate() {
            let d = (0..16).fold(C(0.0, 0.0), |s, j| s + x[j] * C::cis(-2.0 * PI * (j * k) as f64 / 16.0));
            assert!((d - yk).abs() < 1e-9);
        }
    }

    #[test]
    fn rebuilds_loop() {
        let pts = wobble();
        let ts = terms(&pts, 64);
        assert_eq!(ts[0].f, 0);
        for (i, p) in pts.iter().enumerate() {
            let q = *chain(&ts, i as f64 / 64.0).last().unwrap();
            assert!((q.0 - p.0).abs() < 1e-9 && (q.1 - p.1).abs() < 1e-9);
        }
    }

    #[test]
    fn curve_matches_chain() {
        let ts = terms(&wobble(), 5);
        for (i, p) in curve(&ts, 64).iter().enumerate() {
            let q = *chain(&ts, i as f64 / 64.0).last().unwrap();
            assert!((q.0 - p.0).abs() < 1e-9 && (q.1 - p.1).abs() < 1e-9);
        }
    }

    #[test]
    fn keeps_biggest() {
        let ts = terms(&wobble(), 3);
        assert_eq!(ts.len(), 3);
        assert_eq!(ts[0].f, 0);
        assert!(ts[1].c.abs() >= ts[2].c.abs());
    }
}
