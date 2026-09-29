use fourier_trace::{anim, html, quant, trace, tui, video, Rgb};
use std::io::BufWriter;
use std::process::exit;

struct Args {
    input: String,
    out: Option<String>,
    tui: bool,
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

const USAGE: &str = "usage: fourier-trace IMAGE [-o out.html|.svg|.gif|.mp4] [--tui]
  --colors N (8)   --min-area A (32)  --circles K (64)  --par P (8)
  --pts M (256)    --max PX (600)     --size PX (480)   --fps F (25)  --sec S (3)";

fn parse(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut a = Args {
        input: String::new(),
        out: None,
        tui: false,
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
        if s == "--tui" {
            a.tui = true;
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
        if !n.is_finite() || n <= 0.0 {
            return Err(format!("{s} must be a positive number"));
        }
        match s.as_str() {
            "--colors" => a.colors = (n as usize).clamp(2, 64),
            "--min-area" => a.min_area = n as usize,
            "--circles" => a.circles = (n as usize).max(2),
            "--par" => a.par = (n as usize).max(1),
            "--pts" => a.pts = (n as usize).clamp(8, 4096).next_power_of_two(),
            "--max" => a.max = (n as usize).max(16),
            "--size" => a.size = (n as usize).clamp(16, 4096),
            "--fps" => a.fps = (n as u32).clamp(1, 60),
            "--sec" => a.sec = n,
            _ => return Err(format!("unknown flag {s}")),
        }
    }
    if a.input.is_empty() {
        return Err("no input image".into());
    }
    if let Some(o) = &a.out {
        if ![".html", ".svg", ".gif", ".mp4"].iter().any(|e| o.ends_with(e)) {
            return Err(format!("{o}: use .html, .svg, .gif or .mp4"));
        }
    }
    Ok(a)
}

// alpha over white
fn flat(p: [u8; 4]) -> Rgb {
    let a = p[3] as u32;
    [0, 1, 2].map(|c| ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8)
}

fn load(path: &str) -> Result<(Vec<Rgb>, usize, usize), String> {
    let im = image::open(path).map_err(|e| format!("{path}: {e}"))?.to_rgba8();
    let (w, h) = (im.width() as usize, im.height() as usize);
    if w == 0 || h == 0 {
        return Err(format!("{path}: empty image"));
    }
    Ok((im.pixels().map(|p| flat(p.0)).collect(), w, h))
}

fn run(a: &Args) -> Result<(), String> {
    let (px, w, h) = load(&a.input)?;
    let (px, w, h) = quant::shrink(&px, w, h, a.max);
    let q = quant::quantize(&px, w, h, a.colors, a.min_area);
    let regs = trace::regions(&q, a.pts);
    eprintln!("{} regions, {} loops", regs.len(), regs.iter().map(|r| r.loops.len()).sum::<usize>());
    let an = anim::build(&q, &regs, a.circles, a.par);
    let vo = video::Opts { size: a.size, fps: a.fps, sec: a.sec };
    let e = |e: std::io::Error| e.to_string();
    match &a.out {
        Some(o) if o.ends_with(".html") => std::fs::write(o, html::page(&an, a.sec)).map_err(e)?,
        Some(o) if o.ends_with(".svg") => std::fs::write(o, html::svg(&an, false)).map_err(e)?,
        Some(o) if o.ends_with(".gif") => video::gif(&an, &vo, BufWriter::new(std::fs::File::create(o).map_err(e)?)).map_err(e)?,
        Some(o) if o.ends_with(".mp4") => video::mp4(&an, &vo, o).map_err(e)?,
        Some(_) => unreachable!(),
        None => {}
    }
    if a.tui || a.out.is_none() {
        tui::run(&q, &regs, a.circles, a.par, a.sec).map_err(e)?;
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
    }

    #[test]
    fn alpha_to_white() {
        assert_eq!(flat([0, 0, 0, 0]), [255; 3]);
        assert_eq!(flat([10, 20, 30, 255]), [10, 20, 30]);
    }
}
