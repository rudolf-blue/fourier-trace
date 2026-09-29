use crate::anim::Anim;
use crate::gif::Gif;
use crate::raster::{draw, Img, ARM, BG, CIRC, PEN};
use crate::Rgb;
use std::collections::HashMap;
use std::io::{self, Write};
use std::process::{Command, Stdio};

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

fn frames(a: &Anim, o: &Opts, mut f: impl FnMut(&Img, bool) -> io::Result<()>) -> io::Result<()> {
    let (w, h, s) = dims(a.w, a.h, o.size);
    let per = o.sec * o.fps as f64;
    let n = (a.len as f64 * per).ceil() as usize;
    let mut im = Img::new(w, h, BG);
    for i in 0..=n {
        im.px.fill(BG);
        draw(a, (i as f64 / per).min(a.len as f64), s, &mut im);
        f(&im, i == n)?;
        eprint!("\rframe {}/{}", i + 1, n + 1);
    }
    eprintln!();
    Ok(())
}

pub fn gif(a: &Anim, o: &Opts, out: impl Write) -> io::Result<()> {
    let (w, h, _) = dims(a.w, a.h, o.size);
    let mut pal = vec![BG, CIRC, ARM, PEN];
    for c in &a.col {
        if !pal.contains(c) {
            pal.push(*c);
        }
    }
    let idx: HashMap<Rgb, u8> = pal.iter().enumerate().map(|(i, &c)| (c, i as u8)).collect();
    let mut g = Gif::new(out, w as u16, h as u16, &pal)?;
    let d = (100 / o.fps).max(2) as u16;
    frames(a, o, |im, last| g.frame(&im.px.iter().map(|c| idx[c]).collect::<Vec<_>>(), if last { 200 } else { d }))?;
    g.finish()
}

pub fn mp4(a: &Anim, o: &Opts, path: &str) -> io::Result<()> {
    let (w, h, _) = dims(a.w, a.h, o.size);
    let (sz, r) = (format!("{w}x{h}"), o.fps.to_string());
    let mut ff = Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", sz.as_str(), "-r", r.as_str()])
        .args(["-i", "-", "-pix_fmt", "yuv420p", path])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|_| io::Error::new(io::ErrorKind::NotFound, "ffmpeg not found"))?;
    let mut sin = ff.stdin.take().unwrap();
    frames(a, o, |im, last| {
        let buf = im.px.concat();
        for _ in 0..if last { 2 * o.fps as usize } else { 1 } {
            sin.write_all(&buf)?;
        }
        Ok(())
    })?;
    drop(sin);
    if ff.wait()?.success() { Ok(()) } else { Err(io::Error::other("ffmpeg failed")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::build;
    use crate::quant::Quant;
    use crate::trace::Region;

    fn count_frames(buf: &[u8]) -> usize {
        let mut d = ::gif::DecodeOptions::new().read_info(buf).unwrap();
        let mut n = 0;
        while d.read_next_frame().unwrap().is_some() {
            n += 1;
        }
        n
    }

    fn q() -> Quant {
        Quant { w: 100, h: 60, pal: vec![[200, 0, 0]], lab: vec![] }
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
        let a = build(&q(), &[Region { color: 0, area: 1, loops: vec![l] }], 16, 8);
        let mut buf = vec![];
        gif(&a, &Opts { size: 64, fps: 10, sec: 0.5 }, &mut buf).unwrap();
        assert_eq!(count_frames(&buf), 6);
    }

    #[test]
    fn empty_anim_gif() {
        let a = build(&q(), &[], 16, 8);
        let mut buf = vec![];
        gif(&a, &Opts { size: 64, fps: 10, sec: 0.5 }, &mut buf).unwrap();
        assert_eq!(count_frames(&buf), 1);
    }
}
