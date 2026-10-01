use crate::anim::Anim;
use crate::gif::Gif;
use crate::raster::{Aa, Cache, Img, Theme};
use crate::Rgb;
use std::collections::HashMap;
use std::io::{self, Write};
use std::process::{Child, Command, Stdio};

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

pub fn render<W: Write>(a: &Anim, o: &Opts, out: &mut Sink<W>) -> io::Result<()> {
    let (w, h, s) = dims(a.w, a.h, o.size);
    let per = o.sec * o.fps as f64;
    let n = (a.len * per).ceil() as usize;
    let mut c = Cache::new(Aa::new(w, h, a.th.bg, lw(w, h)));
    let mut im = Aa::new(w, h, a.th.bg, lw(w, h));
    for i in 0..=n {
        c.render(a, (i as f64 / per).min(a.len), [s, 0.0, 0.0], &mut im);
        out.put(&im.im, if i == n { 2.0 } else { 1.0 / o.fps as f64 })?;
        eprint!("\rframe {}/{}", i + 1, n + 1);
    }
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

pub enum Sink<W: Write> {
    Gif { g: Gif<W>, pal: Vec<Rgb>, idx: HashMap<Rgb, u8>, prev: Vec<u8>, last: Vec<Rgb>, w: usize },
    Mp4 { ff: Child, fps: f64 },
}

impl<W: Write> Sink<W> {
    pub fn gif(out: W, w: usize, h: usize, pal: Vec<Rgb>) -> io::Result<Self> {
        let mut p = pal.clone();
        p.push([0; 3]);
        Ok(Sink::Gif { g: Gif::new(out, w as u16, h as u16, &p)?, pal, idx: HashMap::new(), prev: vec![], last: vec![], w })
    }

    pub fn put(&mut self, im: &Img, sec: f64) -> io::Result<()> {
        match self {
            Sink::Gif { g, pal, idx, prev, last, w } => {
                let px: Vec<u8> = if last.is_empty() {
                    im.px.iter().map(|&c| *idx.entry(c).or_insert_with(|| nearest(pal, c))).collect()
                } else {
                    let mut look = |c: Rgb| *idx.entry(c).or_insert_with(|| nearest(pal, c));
                    im.px.iter().zip(last.iter()).zip(prev.iter()).map(|((&c, &l), &p)| if c == l { p } else { look(c) }).collect()
                };
                last.clone_from(&im.px);
                let d = (sec * 100.0).round().max(2.0) as u16;
                if prev.is_empty() {
                    g.frame(&px, d)?;
                } else {
                    let t = pal.len() as u8;
                    let ch: Vec<usize> = (0..px.len()).filter(|&i| px[i] != prev[i]).collect();
                    let (x0, x1) = ch.iter().fold((usize::MAX, 0), |(a, b), &i| (a.min(i % *w), b.max(i % *w)));
                    let (y0, y1) = (ch.first().map_or(0, |i| i / *w), ch.last().map_or(0, |i| i / *w));
                    let (x0, x1) = if ch.is_empty() { (0, 0) } else { (x0, x1) };
                    let mut sub = Vec::with_capacity((x1 - x0 + 1) * (y1 - y0 + 1));
                    for y in y0..=y1 {
                        for x in x0..=x1 {
                            let i = y * *w + x;
                            sub.push(if px[i] == prev[i] { t } else { px[i] });
                        }
                    }
                    let r = [x0, y0, x1 - x0 + 1, y1 - y0 + 1].map(|v| v as u16);
                    g.part(&sub, d, r, Some(t))?;
                }
                *prev = px;
            }
            Sink::Mp4 { ff, fps } => {
                let buf = im.px.concat();
                for _ in 0..((sec * *fps).round() as usize).max(1) {
                    ff.stdin.as_mut().unwrap().write_all(&buf)?;
                }
            }
        }
        Ok(())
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
    let (w, h) = ((v[0] / f) as usize / 2 * 2, (v[1] / f) as usize / 2 * 2);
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
    Ok(Sink::Mp4 { ff, fps: fps as f64 })
}

pub fn gif(a: &Anim, o: &Opts, out: impl Write) -> io::Result<()> {
    let (w, h, _) = dims(a.w, a.h, o.size);
    let mut s = Sink::gif(out, w, h, palette(a.th, &a.col))?;
    render(a, o, &mut s)?;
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
        let a = build(100, 60, &[Shape { col: [200, 0, 0], fill: true, paths: vec![(l, true)] }], 16, 8, 256);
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
