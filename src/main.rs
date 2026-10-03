use fourier_trace::{anim, edges, html, quant, raster, trace, tui, video, win, Rgb};
use std::io::BufWriter;
use std::process::exit;

struct Args {
    input: String,
    out: Option<String>,
    tui: bool,
    window: bool,
    lines: bool,
    set: Vec<String>,
    blur: f64,
    edges: f64,
    colors: usize,
    min_area: usize,
    circles: usize,
    par: usize,
    pts: usize,
    max: usize,
    size: usize,
    fps: u32,
    sec: f64,
}

const USAGE: &str = "usage: fourier-trace IMAGE|SVG|VIDEO [-o out.html|.svg|.gif|.mp4] [--window|--tui] [--lines]
  --colors N (8, max 256)  --min-area A (32)  --circles K (64)  --par P (auto)
  --pts M (256)    --max PX (600)     --size PX (480)   --fps F (25)  --sec S (3)
  --lines: line art from the image's edges; --blur S (2) --edges F (0.25)
           defaults become --pts 2048 --circles 400 --max 2048 --min-area 20";

fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut a = Args {
        input: String::new(),
        out: None,
        tui: false,
        window: false,
        lines: false,
        set: vec![],
        blur: 2.0,
        edges: 0.25,
        colors: 8,
        min_area: 32,
        circles: 64,
        par: 8,
        pts: 256,
        max: 600,
        size: 480,
        fps: 25,
        sec: 3.0,
    };
    while let Some(s) = it.next() {
        if s == "-h" || s == "--help" {
            return Err(String::new());
        }
        if s == "--tui" || s == "--window" || s == "--lines" {
            a.tui |= s == "--tui";
            a.window |= s == "--window";
            a.lines |= s == "--lines";
            continue;
        }
        if !s.starts_with('-') {
            a.input = s;
            continue;
        }
        let v = it.next().ok_or(format!("{s} needs a value"))?;
        if s == "-o" {
            a.out = Some(v);
            continue;
        }
        let n: f64 = v.parse().map_err(|_| format!("bad number: {s} {v}"))?;
        if !n.is_finite() || n < 0.0 || (n == 0.0 && s != "--min-area") {
            return Err(format!("{s} must be a positive number"));
        }
        a.set.push(s.clone());
        match s.as_str() {
            // labels are one byte per pixel
            "--colors" => a.colors = (n as usize).clamp(2, u8::MAX as usize + 1),
            "--min-area" => a.min_area = n as usize,
            "--circles" => a.circles = (n as usize).clamp(2, 4096),
            "--par" => a.par = (n as usize).clamp(1, 100_000),
            "--pts" => a.pts = (n as usize).clamp(8, 4096).next_power_of_two(),
            "--max" => a.max = (n as usize).max(16),
            "--size" => a.size = (n as usize).clamp(16, 4096),
            "--fps" => a.fps = (n as u32).clamp(1, 60),
            "--sec" => a.sec = n.min(3600.0),
            "--blur" => a.blur = n.min(20.0),
            "--edges" => a.edges = n.min(1.0),
            _ => return Err(format!("unknown flag {s}")),
        }
    }
    if a.input.is_empty() {
        return Err("no input image".into());
    }
    let dflt = |a: &Args, f: &str| !a.set.iter().any(|s| s == f);
    let clip = is_clip(&a.input);
    if clip {
        a.lines = true;
        if !a.out.as_ref().is_some_and(|o| is(o, ".mp4") || is(o, ".gif")) {
            return Err("video input needs -o out.mp4 or out.gif".into());
        }
        if dflt(&a, "--max") {
            a.max = 720;
        }
    }
    if a.lines {
        if dflt(&a, "--pts") {
            a.pts = 2048;
        }
        if dflt(&a, "--circles") {
            a.circles = 400;
        }
        if dflt(&a, "--max") && !clip {
            a.max = 2048;
        }
        if dflt(&a, "--min-area") {
            a.min_area = 20;
        }
    }
    if let Some(o) = &a.out {
        if ![".html", ".svg", ".gif", ".mp4"].iter().any(|e| is(o, e)) {
            return Err(format!("{o}: use .html, .svg, .gif or .mp4"));
        }
    }
    Ok(a)
}

fn is(p: &str, e: &str) -> bool {
    p.to_lowercase().ends_with(e)
}

fn is_clip(p: &str) -> bool {
    [".mp4", ".mov", ".mkv", ".webm", ".avi", ".m4v", ".gif"].iter().any(|e| is(p, e))
}

// every frame of a video as finished line art
fn clip(a: &Args) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    let (mut ff, w, h, src) = video::decode(&a.input, a.max).map_err(e)?;
    let src = if src.is_finite() && src >= 1.0 { src } else { 30.0 };
    let o = a.out.as_deref().unwrap();
    let fps = if a.set.iter().any(|s| s == "--fps") { a.fps } else { src.round().min(60.0) as u32 };
    let fps = if is(o, ".gif") { fps.min(50) } else { fps };
    let keep = src.min(fps as f64);
    let (ow, oh, s) = video::dims(w, h, a.size);
    let th = raster::NIGHT;
    let mut sk = if is(o, ".gif") {
        video::Sink::gif(BufWriter::new(std::fs::File::create(o).map_err(e)?), ow, oh, video::palette(th, &edges::inks())).map_err(e)?
    } else {
        video::mp4_sink(o, ow, oh, fps, false).map_err(e)?
    };
    let mut rd = std::io::BufReader::new(ff.stdout.take().unwrap());
    let frames = std::iter::from_fn(move || {
        let mut px = vec![0u8; w * h * 3];
        std::io::Read::read_exact(&mut rd, &mut px).ok().map(|_| px)
    })
    .enumerate()
    .filter(move |(i, _)| *i == 0 || (*i as f64 * keep / src).floor() != ((*i - 1) as f64 * keep / src).floor())
    .map(|x| x.1);
    let mut last: Option<Vec<u8>> = None;
    let mut frames = frames;
    let chunks = std::iter::from_fn(move || {
        let c: Vec<Vec<u8>> = frames.by_ref().take(8).collect();
        let prime = last.take();
        last = c.last().cloned();
        (!c.is_empty()).then_some((prime, c))
    });
    type Prev = Option<(Vec<Rgb>, Vec<bool>)>;
    let one = |px: &[u8], prev: &Prev, im: Option<&mut raster::Aa>| -> Result<(Vec<Rgb>, Vec<bool>), String> {
        let mut rgb: Vec<Rgb> = px.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        if let Some((p, _)) = prev {
            for (c, q) in rgb.iter_mut().zip(p) {
                if (0..3).map(|j| (c[j] as i32 - q[j] as i32).abs()).sum::<i32>() < 48 {
                    *c = [0, 1, 2].map(|j| ((c[j] as u16 + q[j] as u16) / 2) as u8);
                }
            }
        }
        let (doc, mk) = edges::vectorize(&rgb, w, h, a.blur, a.edges, a.min_area, prev.as_ref().map(|p| p.1.as_slice()));
        if let Some(im) = im {
            let (w, h, mut sh) = trace::parse(&doc)?;
            trace::smooth(&mut sh, w, h);
            let mut an = anim::build(w, h, &sh, a.circles, 1, a.pts);
            an.th = th;
            im.im.px.fill(th.bg);
            raster::still(&an, an.len, [s, 0.0, 0.0], im);
        }
        Ok((rgb, mk))
    };
    let work = |im: &mut raster::Aa, (prime, c): (Option<Vec<u8>>, Vec<Vec<u8>>)| -> Result<Vec<raster::Img>, String> {
        let mut prev: Prev = prime.map(|p| one(&p, &None, None)).transpose()?;
        c.iter()
            .map(|px| {
                prev = Some(one(px, &prev, Some(im))?);
                Ok(im.im.clone())
            })
            .collect()
    };
    let each = ow * oh * (4 + 48) + w * h * (48 + 40);
    let (t0, mut n) = (std::time::Instant::now(), 0);
    video::par(chunks, (1 << 30) / each, || raster::Aa::new(ow, oh, th.bg, video::lw(ow, oh)), work, |r| {
        for im in r.map_err(std::io::Error::other)? {
            sk.put(&im, 1.0 / keep)?;
            n += 1;
        }
        eprint!("\rframe {n}  {:.1} fps ", n as f64 / t0.elapsed().as_secs_f64());
        Ok(())
    })
    .map_err(e)?;
    eprintln!();
    sk.finish().map_err(e)?;
    if !ff.wait().map_err(e)?.success() {
        return Err(format!("{}: ffmpeg could not decode it", a.input));
    }
    Ok(())
}

// alpha over white
fn flat(p: [u8; 4]) -> Rgb {
    let a = p[3] as u32;
    [0, 1, 2].map(|c| ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8)
}

fn load(path: &str) -> Result<(Vec<Rgb>, usize, usize), String> {
    if std::path::Path::new(path).is_dir() {
        return Err(format!("{path}: is a directory"));
    }
    let im = image::open(path).map_err(|e| format!("{path}: {e}"))?.to_rgba8();
    let (w, h) = (im.width() as usize, im.height() as usize);
    if w == 0 || h == 0 {
        return Err(format!("{path}: empty image"));
    }
    Ok((im.pixels().map(|p| flat(p.0)).collect(), w, h))
}

fn run(a: &Args) -> Result<(), String> {
    if is_clip(&a.input) {
        return clip(a);
    }
    let svg_in = is(&a.input, ".svg");
    let doc = if svg_in {
        std::fs::read_to_string(&a.input).map_err(|e| format!("{}: {e}", a.input))?
    } else {
        let (px, w, h) = load(&a.input)?;
        let (px, w, h) = quant::shrink(&px, w, h, a.max);
        if a.lines { edges::vectorize(&px, w, h, a.blur, a.edges, a.min_area, None).0 } else { trace::vectorize(&quant::quantize(&px, w, h, a.colors, a.min_area), &px) }
    };
    let (w, h, mut shapes) = trace::parse(&doc)?;
    if svg_in && doc.contains("<text") {
        eprintln!("note: text is skipped");
    }
    if svg_in && doc.contains("Gradient") {
        eprintln!("note: gradients are drawn in their first stop's colour");
    }
    if !svg_in {
        trace::smooth(&mut shapes, w, h);
    }
    eprintln!("{} shapes, {} paths", shapes.len(), shapes.iter().map(|s| s.paths.len()).sum::<usize>());
    let lines = !shapes.is_empty() && shapes.iter().all(|s| !s.fill);
    let loops: usize = shapes.iter().map(|s| s.paths.len()).sum();
    let par = if a.set.iter().any(|s| s == "--par") { a.par } else { loops.div_ceil(15).max(8) };
    let mk = |k: usize| {
        let mut an = anim::build(w, h, &shapes, k, par, a.pts);
        an.th = if lines { raster::NIGHT } else { raster::DARK };
        if svg_in {
            an.in_order();
        }
        an
    };
    if let Some(o) = a.out.as_deref().filter(|o| is(o, ".svg")) {
        let bg = if lines { raster::NIGHT } else { raster::DARK }.bg;
        std::fs::write(o, html::svg(w, h, bg, &shapes, !svg_in)).map_err(|e| e.to_string())?;
        if !a.window && !a.tui {
            return Ok(());
        }
    }
    let an = mk(a.circles);
    if a.out.as_deref().is_some_and(|o| is(o, ".gif") || is(o, ".mp4")) && an.len * a.sec > 600.0 {
        eprintln!("note: about {:.0} min of video; a higher --par or lower --sec makes it shorter", an.len * a.sec / 60.0);
    }
    let vo = video::Opts { size: a.size, fps: a.fps, sec: a.sec };
    let e = |e: std::io::Error| e.to_string();
    match &a.out {
        Some(o) if is(o, ".html") => std::fs::write(o, html::page(&an, a.sec, a.circles, par, a.pts, svg_in)?).map_err(e)?,
        Some(o) if is(o, ".gif") => video::gif(&an, &vo, BufWriter::new(std::fs::File::create(o).map_err(e)?)).map_err(e)?,
        Some(o) if is(o, ".mp4") => video::mp4(&an, &vo, o).map_err(e)?,
        _ => {}
    }
    let title = std::path::Path::new(&a.input).file_name().map_or(a.input.clone(), |f| f.to_string_lossy().into());
    if a.tui {
        tui::run(&mk, a.circles, a.sec).map_err(e)?;
    } else if a.window || a.out.is_none() {
        if let Err(x) = win::run(&mk, a.circles, a.sec, &title) {
            if a.window {
                return Err(x.to_string());
            }
            tui::run(&mk, a.circles, a.sec).map_err(e)?;
        }
    }
    Ok(())
}

fn main() {
    let a = match parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("error: {e}");
            }
            eprintln!("{USAGE}");
            exit(1)
        }
    };
    if let Err(e) = run(&a) {
        eprintln!("error: {e}");
        exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<Args, String> {
        parse(s.split_whitespace().map(String::from))
    }

    #[test]
    fn args() {
        let a = p("a.png -o x.gif --colors 4 --pts 300").unwrap();
        assert_eq!((a.input.as_str(), a.out.as_deref(), a.colors, a.pts), ("a.png", Some("x.gif"), 4, 512));
        assert!(p("a.png --bogus 1").is_err());
        assert!(p("-o x.gif").is_err());
        assert!(p("a.png --colors").is_err());
        assert!(p("a.png --sec -1").is_err());
        assert!(p("a.png --sec inf").is_err());
        assert!(p("a.png --sec nan").is_err());
        assert_eq!(p("a.png --colors 1000").unwrap().colors, 256);
        assert_eq!(p("a.png --par 1e300 --sec 1e300").map(|a| (a.par, a.sec)).unwrap(), (100_000, 3600.0));
    }

    #[test]
    fn alpha_to_white() {
        assert_eq!(flat([0, 0, 0, 0]), [255; 3]);
        assert_eq!(flat([10, 20, 30, 255]), [10, 20, 30]);
    }
}
