use std::path::Path;
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_fourier-trace"))
}

fn disc(path: &Path, alpha: bool) {
    image::RgbaImage::from_fn(64, 64, |x, y| {
        let d = (x as f64 - 32.0).hypot(y as f64 - 32.0);
        if d < 20.0 {
            image::Rgba([220, 30, 30, 255])
        } else if alpha {
            image::Rgba([0, 0, 0, 0])
        } else {
            image::Rgba([255, 255, 255, 255])
        }
    })
    .save(path)
    .unwrap();
}

#[test]
fn writes_all_formats() {
    let d = std::env::temp_dir().join("ft-e2e");
    std::fs::create_dir_all(&d).unwrap();
    let png = d.join("disc.png");
    disc(&png, true);
    let mut exts = vec!["html", "svg", "gif"];
    if Command::new("ffmpeg").arg("-version").output().is_ok() {
        exts.push("mp4");
    }
    for ext in exts {
        let out = d.join(format!("out.{ext}"));
        let st = bin().arg(&png).arg("-o").arg(&out).args(["--sec", "0.2", "--fps", "10", "--size", "64"]).status().unwrap();
        assert!(st.success(), "{ext}");
        assert!(std::fs::metadata(&out).unwrap().len() > 100, "{ext}");
    }
    let svg = std::fs::read_to_string(d.join("out.svg")).unwrap();
    assert!(svg.contains("#dc1e1e"), "disc region");
    assert!(svg.contains("#ffffff"), "transparent bg became white");
}

#[test]
fn opaque_input() {
    let d = std::env::temp_dir().join("ft-e2e2");
    std::fs::create_dir_all(&d).unwrap();
    let png = d.join("disc.png");
    disc(&png, false);
    let out = d.join("out.svg");
    assert!(bin().arg(&png).arg("-o").arg(&out).status().unwrap().success());
}

#[test]
fn bad_input_exits_1() {
    assert_eq!(bin().args(["/nonexistent.png", "-o", "x.svg"]).status().unwrap().code(), Some(1));
    assert_eq!(bin().args(["a.png", "--bogus", "1"]).status().unwrap().code(), Some(1));
    let d = std::env::temp_dir().join("ft-e2e3");
    std::fs::create_dir_all(&d).unwrap();
    let png = d.join("disc.png");
    disc(&png, false);
    let o = bin().arg(&png).args(["-o", "x.bmp"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("use .html"));
}

#[test]
fn line_art() {
    let d = std::env::temp_dir().join("ft-e2e4");
    std::fs::create_dir_all(&d).unwrap();
    let png = d.join("disc.png");
    disc(&png, false);
    for ext in ["svg", "gif"] {
        let out = d.join(format!("lines.{ext}"));
        let st = bin().arg(&png).arg("--lines").arg("-o").arg(&out).args(["--sec", "0.2", "--fps", "10", "--size", "64"]).status().unwrap();
        assert!(st.success(), "{ext}");
    }
    let svg = std::fs::read_to_string(d.join("lines.svg")).unwrap();
    assert!(svg.contains("#ff9999"), "{}", &svg[..svg.len().min(400)]);
}

#[test]
fn video_input() {
    let d = std::env::temp_dir().join("ft-e2e5");
    std::fs::create_dir_all(&d).unwrap();
    let clip = d.join("in.mp4");
    let ok = Command::new("ffmpeg").args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=96x64:rate=5:duration=1"]).arg(&clip).status();
    if !ok.is_ok_and(|s| s.success()) {
        return;
    }
    assert_eq!(bin().arg(&clip).status().unwrap().code(), Some(1), "needs -o");
    for ext in ["gif", "mp4"] {
        let out = d.join(format!("out.{ext}"));
        assert!(bin().arg(&clip).arg("-o").arg(&out).args(["--size", "64"]).status().unwrap().success(), "{ext}");
        assert!(std::fs::metadata(&out).unwrap().len() > 100, "{ext}");
    }
}
