use crate::anim::Anim;
use crate::gif::{self, Dict, Gif};
use crate::raster::{Aa, Cache, Img, Theme};
use crate::Rgb;
use std::collections::HashMap;
use std::io::{self, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Instant;

pub struct Opts {
    pub size: usize,
    pub fps: u32,
    pub sec: f64,
}

pub fn dims(w: usize, h: usize, size: usize) -> (usize, usize, f64) {
    let s = size as f64 / w.max(h) as f64;
    let ev = |v: usize| ((v as f64 * s).round() as usize / 2 * 2).max(2);
    (ev(w), ev(h), s)
}

// stroke width that reads the same at any size
pub fn lw(w: usize, h: usize) -> f64 {
    (w.max(h) as f64 / 640.0).max(1.0)
}

pub fn par<J: Send, R: Send, S>(jobs: impl Iterator<Item = J> + Send, cap: usize, state: impl Fn() -> S + Sync, work: impl Fn(&mut S, J) -> R + Sync, mut out: impl FnMut(R) -> io::Result<()>) -> io::Result<()> {
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16).min(cap.max(1));
    let (state, work) = (&state, &work);
    std::thread::scope(|sc| {
        let (mut jt, mut rr) = (vec![], vec![]);
        for _ in 0..n {
            let (tx, rx) = mpsc::sync_channel::<J>(1);
            let (rtx, rrx) = mpsc::sync_channel::<R>(1);
            jt.push(tx);
            rr.push(rrx);
            sc.spawn(move || {
                let mut s = state();
                for j in rx {
                    if rtx.send(work(&mut s, j)).is_err() {
                        break;
                    }
                }
            });
        }
        sc.spawn(move || {
            for (k, j) in jobs.enumerate() {
                if jt[k % n].send(j).is_err() {
                    break;
                }
            }
        });
        let mut k = 0;
        while let Ok(r) = rr[k % n].recv() {
            out(r)?;
            k += 1;
        }
        Ok(())
    })
}

pub fn render<W: Write>(a: &Anim, o: &Opts, out: &mut Sink<W>) -> io::Result<()> {
    let (w, h, s) = dims(a.w, a.h, o.size);
    let per = o.sec * o.fps as f64;
    let n = (a.len * per).ceil() as usize;
    let at = |i: usize| (i as f64 / per).min(a.len);
    let sec = |i: usize| if i == n { 2.0 } else { 1.0 / o.fps as f64 };
    let cs = |i: usize| if i == n { 200 } else { ((i + 1) * 100 / o.fps as usize) as u16 - (i * 100 / o.fps as usize) as u16 };
    let pal = if let Sink::Gif { e, .. } = out { Some(e.pal.clone()) } else { None };
    let state = || (Cache::new(Aa::new(w, h, a.th.bg, lw(w, h))), Aa::new(w, h, a.th.bg, lw(w, h)), pal.clone().map(|p| Enc::new(p, w)));
    let work = |(c, im, e): &mut (Cache<Aa>, Aa, Option<Enc>), (lo, hi): (usize, usize)| {
        if let (Some(e), true) = (e.as_mut(), lo > 0) {
            c.render(a, at(lo - 1), [s, 0.0, 0.0], im);
            e.prime(&im.im);
        }
        (lo..hi)
            .map(|i| {
                c.render(a, at(i), [s, 0.0, 0.0], im);
                (e.as_mut().map_or_else(|| im.im.px.concat(), |e| e.encode(&im.im, cs(i))), sec(i))
            })
            .collect::<Vec<_>>()
    };
    let t0 = Instant::now();
    let mut done = 0;
    let raw = w * h * 3;
    let ch = if pal.is_some() { 16 } else { ((32 << 20) / raw).clamp(1, 16) };
    let each = w * h * 8 + if pal.is_some() { w * h * 6 + (4 << 20) } else { 4 * ch * raw };
    par((0..=n).step_by(ch).map(|lo| (lo, (lo + ch).min(n + 1))), (1 << 30) / each, state, work, |fs| {
        for (b, t) in fs {
            out.raw(&b, t)?;
            done += 1;
        }
        let left = t0.elapsed().as_secs_f64() / done as f64 * (n + 1 - done) as f64;
        eprint!("\rframe {done}/{}  {left:.0}s left ", n + 1);
        Ok(())
    })?;
    eprintln!();
    Ok(())
}

pub fn palette(th: Theme, col: &[Rgb]) -> Vec<Rgb> {
    let mut pal = vec![th.bg, th.circ, th.arm, th.pen];
    for c in col {
        if pal.len() < 255 && !pal.contains(c) {
            pal.push(*c);
        }
    }
    let base = pal.clone();
    for k in 1..8 {
        for c in &base[1..] {
            let m = [0, 1, 2].map(|j| (th.bg[j] as f64 + (c[j] as f64 - th.bg[j] as f64) * k as f64 / 8.0).round() as u8);
            if pal.len() < 255 && !pal.contains(&m) {
                pal.push(m);
            }
        }
    }
    pal
}

fn nearest(pal: &[Rgb], c: Rgb) -> u8 {
    let d = |p: &Rgb| (0..3).map(|j| (p[j] as i32 - c[j] as i32).pow(2)).sum::<i32>();
    (0..pal.len()).min_by_key(|&i| d(&pal[i])).unwrap() as u8
}

pub struct Enc {
    pal: Vec<Rgb>,
    idx: HashMap<Rgb, u8>,
    prev: Vec<u8>,
    last: Vec<Rgb>,
    w: usize,
    dict: Dict,
}

impl Enc {
    pub fn new(pal: Vec<Rgb>, w: usize) -> Enc {
        Enc { pal, idx: HashMap::new(), prev: vec![], last: vec![], w, dict: Dict::new() }
    }

    fn index(&mut self, im: &Img) -> Vec<u8> {
        let (pal, idx) = (&self.pal, &mut self.idx);
        let mut look = |c: Rgb| *idx.entry(c).or_insert_with(|| nearest(pal, c));
        let px = if self.last.is_empty() { im.px.iter().map(|&c| look(c)).collect() } else { im.px.iter().zip(&self.last).zip(&self.prev).map(|((&c, &l), &p)| if c == l { p } else { look(c) }).collect() };
        self.last.clone_from(&im.px);
        px
    }

    // take im as the previous frame without encoding it
    pub fn prime(&mut self, im: &Img) {
        self.prev = self.index(im);
    }

    pub fn encode(&mut self, im: &Img, d: u16) -> Vec<u8> {
        let px = self.index(im);
        let (w, bits, t) = (self.w, gif::bits(self.pal.len() + 1), self.pal.len() as u8);
        let b = if self.prev.is_empty() {
            gif::image(&px, d, [0, 0, w as u16, (px.len() / w) as u16], None, bits, &mut self.dict)
        } else {
            let prev = &self.prev;
            // the changed box in one pass
            let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
            for (y, (r, q)) in px.chunks_exact(w).zip(prev.chunks_exact(w)).enumerate() {
                if let Some(a) = (0..w).find(|&x| r[x] != q[x]) {
                    let b = (0..w).rev().find(|&x| r[x] != q[x]).unwrap();
                    (x0, x1, y0, y1) = (x0.min(a), x1.max(b), y0.min(y), y);
                }
            }
            if y0 == usize::MAX {
                (x0, x1, y0, y1) = (0, 0, 0, 0);
            }
            let mut sub = Vec::with_capacity((x1 - x0 + 1) * (y1 - y0 + 1));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let i = y * w + x;
                    sub.push(if px[i] == prev[i] { t } else { px[i] });
                }
            }
            gif::image(&sub, d, [x0, y0, x1 - x0 + 1, y1 - y0 + 1].map(|v| v as u16), Some(t), bits, &mut self.dict)
        };
        self.prev = px;
        b
    }
}

pub enum Sink<W: Write> {
    Gif { g: Gif<W>, e: Enc, t: f64 },
    Mp4 { ff: Child, fps: f64, t: f64 },
}

impl<W: Write> Sink<W> {
    pub fn gif(out: W, w: usize, h: usize, pal: Vec<Rgb>) -> io::Result<Self> {
        let mut p = pal.clone();
        p.push([0; 3]);
        Ok(Sink::Gif { g: Gif::new(out, w as u16, h as u16, &p)?, e: Enc::new(pal, w), t: 0.0 })
    }

    pub fn put(&mut self, im: &Img, sec: f64) -> io::Result<()> {
        let b = match self {
            Sink::Gif { e, t, .. } => e.encode(im, (((*t + sec) * 100.0).round() - (*t * 100.0).round()).max(2.0) as u16),
            Sink::Mp4 { .. } => im.px.concat(),
        };
        self.raw(&b, sec)
    }

    pub fn raw(&mut self, b: &[u8], sec: f64) -> io::Result<()> {
        match self {
            Sink::Gif { g, t, .. } => {
                *t += sec;
                g.raw(b)
            }
            Sink::Mp4 { ff, fps, t } => {
                let k = ((*t + sec) * *fps).round() - (*t * *fps).round();
                *t += sec;
                for _ in 0..k as usize {
                    ff.stdin.as_mut().unwrap().write_all(b)?;
                }
                Ok(())
            }
        }
    }

    pub fn finish(self) -> io::Result<()> {
        match self {
            Sink::Gif { g, .. } => g.finish(),
            Sink::Mp4 { mut ff, .. } => {
                drop(ff.stdin.take());
                if ff.wait()?.success() { Ok(()) } else { Err(io::Error::other("ffmpeg failed")) }
            }
        }
    }
}

pub fn decode(path: &str, max: usize) -> io::Result<(Child, usize, usize, f64)> {
    let pr = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,r_frame_rate", "-of", "csv=p=0", path])
        .output()
        .map_err(|_| io::Error::new(io::ErrorKind::NotFound, "ffprobe not found"))?;
    let t = String::from_utf8_lossy(&pr.stdout);
    let v: Vec<f64> = t.trim().split([',', '/']).filter_map(|x| x.parse().ok()).collect();
    if v.len() < 4 || v[0] < 1.0 || v[1] < 1.0 {
        return Err(io::Error::other(format!("{path}: not a video")));
    }
    let f = (v[0].max(v[1]) / max as f64).max(1.0);
    let (w, h) = (((v[0] / f) as usize / 2 * 2).max(2), ((v[1] / f) as usize / 2 * 2).max(2));
    let ff = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-i", path, "-vf", &format!("scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .stdout(Stdio::piped())
        .spawn()?;
    Ok((ff, w, h, v[2] / v[3].max(1.0)))
}

// raw rgb frames piped into ffmpeg
pub fn mp4_sink<W: Write>(path: &str, w: usize, h: usize, fps: u32, fast: bool) -> io::Result<Sink<W>> {
    let (sz, r) = (format!("{w}x{h}"), fps.to_string());
    let ff = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", sz.as_str(), "-r", r.as_str()])
        .args(["-i", "-", "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2", "-pix_fmt", "yuv420p"])
        .args(if fast { &["-preset", "ultrafast"][..] } else { &[] })
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|_| io::Error::new(io::ErrorKind::NotFound, "ffmpeg not found"))?;
    Ok(Sink::Mp4 { ff, fps: fps as f64, t: 0.0 })
}

pub fn gif(a: &Anim, o: &Opts, out: impl Write) -> io::Result<()> {
    let (w, h, _) = dims(a.w, a.h, o.size);
    let mut s = Sink::gif(out, w, h, palette(a.th, &a.col))?;
    render(a, &Opts { fps: o.fps.min(50), ..*o }, &mut s)?;
    s.finish()
}

pub fn mp4(a: &Anim, o: &Opts, path: &str) -> io::Result<()> {
    let (w, h, _) = dims(a.w, a.h, o.size);
    let mut s: Sink<io::Sink> = mp4_sink(path, w, h, o.fps, false)?;
    render(a, o, &mut s)?;
    s.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::build;
    use crate::trace::Shape;

    fn count_frames(buf: &[u8]) -> usize {
        let mut d = ::gif::DecodeOptions::new().read_info(buf).unwrap();
        let mut n = 0;
        while d.read_next_frame().unwrap().is_some() {
            n += 1;
        }
        n
    }

    #[test]
    fn par_keeps_order() {
        let mut got = vec![];
        par(0..200u32, 16, || 0u32, |n, j| {
            *n += 1;
            j * 2
        }, |r| {
            got.push(r);
            Ok(())
        })
        .unwrap();
        assert_eq!(got, (0..200).map(|j| j * 2).collect::<Vec<_>>());
    }

    #[test]
    fn even_dims() {
        let (w, h, _) = dims(101, 51, 101);
        assert_eq!((w % 2, h % 2), (0, 0));
        assert_eq!(dims(1000, 10, 480).1, 4);
        assert_eq!(dims(1000, 1, 480).1, 2);
    }

    #[test]
    fn gif_frames() {
        let l = (0..64)
            .map(|i| {
                let a = i as f64 / 64.0 * std::f64::consts::TAU;
                (50.0 + 20.0 * a.cos(), 30.0 + 20.0 * a.sin())
            })
            .collect();
        let a = build(100, 60, &[Shape { nz: false, col: [200, 0, 0], fill: true, paths: vec![(l, true)] }], 16, 8, 256);
        let mut buf = vec![];
        gif(&a, &Opts { size: 64, fps: 10, sec: 0.5 }, &mut buf).unwrap();
        assert_eq!(count_frames(&buf), (a.len * 5.0).ceil() as usize + 1);
    }

    #[test]
    fn empty_anim_gif() {
        let a = build(100, 60, &[], 16, 8, 256);
        let mut buf = vec![];
        gif(&a, &Opts { size: 64, fps: 10, sec: 0.5 }, &mut buf).unwrap();
        assert_eq!(count_frames(&buf), 1);
    }
}
