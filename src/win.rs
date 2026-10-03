use crate::anim::Anim;
use crate::play::{Player, KEYS};
use crate::raster::{Aa, Cache};
use crate::video::{lw, mp4_sink, Sink};
use crate::Rgb;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

pub enum Ev {
    Key(char),
    Quit,
    Down(f64, f64, u32),
    Drag(f64, f64),
    Up,
    Scroll(f64, f64, f64),
    Zoom(f64, f64, f64),
    Expose,
}

pub fn fit(aw: usize, ah: usize, w: f64, h: f64) -> (usize, usize, f64) {
    let s = (w / aw as f64).min(h / ah as f64);
    (((aw as f64 * s) as usize).max(1), ((ah as f64 * s) as usize).max(1), s)
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct View {
    x: f64,
    y: f64,
    z: f64,
}

impl View {
    const ALL: View = View { x: 0.0, y: 0.0, z: 1.0 };

    fn w(&self) -> f64 {
        1.0 / self.z
    }

    // keeps unit point u under the cursor
    fn zoom(&mut self, f: f64, u: (f64, f64)) {
        let z = (self.z * f).clamp(1.0, 40.0);
        let k = self.z / z;
        (self.x, self.y, self.z) = (u.0 - (u.0 - self.x) * k, u.1 - (u.1 - self.y) * k, z);
        self.pan(0.0, 0.0);
    }

    fn pan(&mut self, dx: f64, dy: f64) {
        let m = 1.0 - self.w();
        (self.x, self.y) = ((self.x + dx).clamp(0.0, m), (self.y + dy).clamp(0.0, m));
    }
}

fn free(stem: &str, ext: &str) -> String {
    (1..).map(|i| format!("{stem}-{i}.{ext}")).find(|p| !Path::new(p).exists()).unwrap()
}

pub fn run(mk: &dyn Fn(usize) -> Anim, k: usize, sec: f64, title: &str) -> io::Result<()> {
    let mut a = mk(k);
    let mut p = Player::new(k);
    let mut os = os::Os::open(a.w, a.h, title, a.th.bg)?;
    let stem = Path::new(title).file_stem().map_or("frame".into(), |s| s.to_string_lossy().to_string());
    let (mut view, mut drawn, mut moved) = (View::ALL, View::ALL, Instant::now());
    let mut canvas: Option<(Cache<Aa>, Aa)> = None;
    let mut mouse: Option<(f64, f64, bool)> = None;
    let mut rec: Option<(Sink<io::Sink>, String, Instant, usize)> = None;
    let mut note = (String::new(), Instant::now());
    let (mut nf, mut tick, mut shown) = (0, Instant::now(), None);
    'main: loop {
        let t0 = Instant::now();
        let (bw, bh, sc) = os.size();
        let (iw, ih, s) = fit(a.w, a.h, bw * sc, bh * sc);
        let (pw, ph) = (iw as f64 / sc, ih as f64 / sc);
        let (px, py) = ((bw - pw) / 2.0, (bh - ph) / 2.0);
        for ev in os.poll() {
            let u = |x: f64, y: f64| (view.x + ((x - px) / pw).clamp(0.0, 1.0) * view.w(), view.y + ((y - py) / ph).clamp(0.0, 1.0) * view.w());
            let seek = |p: &mut Player, x: f64| p.t = (x / bw).clamp(0.0, 1.0) * a.len;
            match ev {
                Ev::Quit => break 'main,
                Ev::Key('f') => os.full(),
                Ev::Key('0') => view = View::ALL,
                Ev::Key('s') => {
                    if let Some((_, im)) = &canvas {
                        let f = free(&stem, "png");
                        image::save_buffer(&f, &im.im.px.concat(), im.im.w as u32, im.im.h as u32, image::ExtendedColorType::Rgb8).map_err(io::Error::other)?;
                        note = (format!("saved {f}"), Instant::now());
                    }
                }
                Ev::Key('v') => match rec.take() {
                    Some((r, f, ..)) => {
                        r.finish()?;
                        note = (format!("saved {f}"), Instant::now());
                    }
                    None => {
                        let f = free(&stem, "mp4");
                        rec = Some((mp4_sink(&f, iw, ih, 60, true)?, f, Instant::now(), 0));
                    }
                },
                Ev::Key(c) => {
                    let k0 = p.k;
                    if !p.key(c, &mut a, mk) {
                        break 'main;
                    }
                    if p.k != k0 {
                        canvas = None;
                    }
                }
                Ev::Scroll(dy, x, y) => {
                    view.zoom((-dy * 0.01).exp(), u(x, y));
                    moved = Instant::now();
                }
                Ev::Zoom(f, x, y) => {
                    view.zoom(f, u(x, y));
                    moved = Instant::now();
                }
                Ev::Down(x, y, n) => {
                    if n >= 2 {
                        view = View::ALL;
                    }
                    let bar = y > bh - 16.0;
                    if bar {
                        seek(&mut p, x);
                    }
                    mouse = Some((x, y, bar));
                }
                Ev::Drag(x, y) => {
                    if let Some((mx, my, bar)) = mouse {
                        if bar {
                            seek(&mut p, x);
                        } else {
                            view.pan(-(x - mx) / pw * view.w(), -(y - my) / ph * view.w());
                            moved = Instant::now();
                        }
                        mouse = Some((x, y, bar));
                    }
                }
                Ev::Up => mouse = None,
                Ev::Expose => shown = None,
            }
        }
        p.tick(&a, sec);
        if canvas.as_ref().is_none_or(|c| (c.1.im.w, c.1.im.h) != (iw, ih)) {
            let l = lw(iw, ih);
            canvas = Some((Cache::new(Aa::new(iw, ih, a.th.bg, l)), Aa::new(iw, ih, a.th.bg, l)));
            shown = None;
            if let Some((r, f, ..)) = rec.take() {
                r.finish()?;
                note = (format!("size changed, saved {f}"), Instant::now());
            }
        }
        if view != drawn && moved.elapsed() > Duration::from_millis(150) {
            drawn = view;
        }
        let z = s * drawn.z;
        let v = [z, drawn.x * a.w as f64 * z, drawn.y * a.h as f64 * z];
        let r = [(view.x - drawn.x) / drawn.w(), (view.y - drawn.y) / drawn.w(), view.w() / drawn.w(), view.w() / drawn.w()];
        let (c, im) = canvas.as_mut().unwrap();
        let now = Some((p.t, v, r, (bw, bh, sc)));
        if now != shown {
            c.render(&a, p.t, v, im);
            os.show(&im.im.px, iw, ih, r, p.t / a.len.max(1e-9));
            shown = now;
            nf += 1;
        }
        if let Some((r, _, t, n)) = &mut rec {
            while (*n as f64) < t.elapsed().as_secs_f64() * 60.0 {
                r.put(&im.im, 1.0 / 60.0)?;
                *n += 1;
            }
        }
        if tick.elapsed() > Duration::from_millis(500) {
            let fps = nf as f64 / tick.elapsed().as_secs_f64();
            let st = if note.1.elapsed().as_secs() < 3 { note.0.clone() } else { format!("{fps:.0} fps") };
            let rc = if rec.is_some() { "  ● rec" } else { "" };
            os.title(&format!("{title}   {}  {st}{rc}   {KEYS}  [f] full  [s] png  [v] record  scroll zoom, drag pan", p.status(&a)));
            (nf, tick) = (0, Instant::now());
        }
        if let Some(d) = Duration::from_micros(16_667).checked_sub(t0.elapsed()) {
            std::thread::sleep(d);
        }
    }
    if let Some((r, ..)) = rec {
        r.finish()?;
    }
    Ok(())
}

fn xrgb(px: &[Rgb], out: &mut Vec<u32>) {
    out.clear();
    out.extend(px.iter().map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32));
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod os {
    pub struct Os;
    impl Os {
        pub fn open(_: usize, _: usize, _: &str, _: crate::Rgb) -> std::io::Result<Os> {
            Err(std::io::Error::other("no window on this platform, use --tui or -o"))
        }
        pub fn poll(&mut self) -> Vec<super::Ev> {
            vec![]
        }
        pub fn size(&self) -> (f64, f64, f64) {
            (1.0, 1.0, 1.0)
        }
        pub fn show(&mut self, _: &[crate::Rgb], _: usize, _: usize, _: [f64; 4], _: f64) {}
        pub fn title(&mut self, _: &str) {}
        pub fn full(&mut self) {}
    }
}

// cocoa through the objc runtime
#[cfg(target_os = "macos")]
mod os {
    use super::{fit, xrgb, Ev};
    use crate::Rgb;
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::io;
    use std::ptr::null;

    type Id = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Id;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(p: *mut c_void);
    }

    #[cfg(target_arch = "x86_64")]
    #[link(name = "objc")]
    extern "C" {
        fn objc_msgSend_stret();
    }

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {}

    #[link(name = "QuartzCore", kind = "framework")]
    extern "C" {}

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFDataCreate(a: *const c_void, bytes: *const u8, len: isize) -> *const c_void;
        fn CFRelease(p: *const c_void);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        static kCGColorSpaceSRGB: *const c_void;
        fn CGColorSpaceCreateWithName(name: *const c_void) -> *const c_void;
        fn CGColorCreateSRGB(r: f64, g: f64, b: f64, a: f64) -> *const c_void;
        fn CGDataProviderCreateWithCFData(d: *const c_void) -> *const c_void;
        fn CGDataProviderRelease(p: *const c_void);
        #[allow(clippy::too_many_arguments)]
        fn CGImageCreate(w: usize, h: usize, bpc: usize, bpp: usize, row: usize, cs: *const c_void, info: u32, prov: *const c_void, decode: *const f64, interp: bool, intent: i32) -> *const c_void;
        fn CGImageRelease(i: *const c_void);
    }

    macro_rules! msg {
        ($r:ty, $o:expr, $s:literal $(, $a:expr => $t:ty)*) => {{
            let f: unsafe extern "C" fn(Id, Id $(, $t)*) -> $r = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            f($o as Id, sel_registerName(concat!($s, "\0").as_ptr() as *const c_char) $(, $a)*)
        }};
    }

    unsafe fn rect(o: Id, s: &str) -> Rect {
        let sel = sel_registerName(s.as_ptr() as *const c_char);
        #[cfg(target_arch = "x86_64")]
        {
            let f: unsafe extern "C" fn(*mut Rect, Id, Id) = std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
            let mut r = Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
            f(&mut r, o, sel);
            r
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            let f: unsafe extern "C" fn(Id, Id) -> Rect = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            f(o, sel)
        }
    }

    unsafe fn cls(n: &str) -> Id {
        let n = CString::new(n).unwrap();
        objc_getClass(n.as_ptr())
    }

    unsafe fn nsstr(s: &str) -> Id {
        let c = CString::new(s.replace('\0', "")).unwrap();
        let o: Id = msg!(Id, cls("NSString"), "alloc");
        msg!(Id, o, "initWithUTF8String:", c.as_ptr() => *const c_char)
    }

    unsafe fn color(c: Rgb, a: f64) -> *const c_void {
        CGColorCreateSRGB(c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0, a)
    }

    pub struct Os {
        app: Id,
        win: Id,
        view: Id,
        layer: Id,
        bar: Id,
        mode: Id,
        cs: *const c_void,
        buf: Vec<u32>,
    }

    impl Os {
        pub fn open(aw: usize, ah: usize, title: &str, bg: Rgb) -> io::Result<Os> {
            unsafe {
                let app: Id = msg!(Id, cls("NSApplication"), "sharedApplication");
                msg!(bool, app, "setActivationPolicy:", 0isize => isize);
                msg!((), app, "finishLaunching");
                let scr: Id = msg!(Id, cls("NSScreen"), "mainScreen");
                let vf = if scr.is_null() { Rect { x: 0.0, y: 0.0, w: 1280.0, h: 800.0 } } else { rect(scr, "visibleFrame\0") };
                let (w, h, _) = fit(aw, ah, vf.w * 0.85, vf.h * 0.85);
                let r = Rect { x: vf.x + (vf.w - w as f64) / 2.0, y: vf.y + (vf.h - h as f64) / 2.0, w: w as f64, h: h as f64 };
                let win: Id = msg!(Id, cls("NSWindow"), "alloc");
                let win: Id = msg!(Id, win, "initWithContentRect:styleMask:backing:defer:", r => Rect, 15usize => usize, 2usize => usize, false => bool);
                if win.is_null() {
                    return Err(io::Error::other("could not open a window"));
                }
                msg!((), win, "setReleasedWhenClosed:", false => bool);
                msg!((), win, "setCollectionBehavior:", 1usize << 7 => usize);
                let view: Id = msg!(Id, win, "contentView");
                msg!((), view, "setWantsLayer:", true => bool);
                let layer: Id = msg!(Id, view, "layer");
                msg!((), layer, "setContentsGravity:", nsstr("resizeAspect") => Id);
                msg!((), layer, "setBackgroundColor:", color(bg, 1.0) => *const c_void);
                let bar: Id = msg!(Id, cls("CALayer"), "layer");
                msg!((), bar, "setBackgroundColor:", color([150, 160, 190], 0.5) => *const c_void);
                msg!((), layer, "addSublayer:", bar => Id);
                msg!((), win, "makeKeyAndOrderFront:", null::<c_void>() as Id => Id);
                msg!((), app, "activateIgnoringOtherApps:", true => bool);
                let mut o = Os { app, win, view, layer, bar, mode: nsstr("kCFRunLoopDefaultMode"), cs: CGColorSpaceCreateWithName(kCGColorSpaceSRGB), buf: vec![] };
                o.title(title);
                Ok(o)
            }
        }

        pub fn poll(&mut self) -> Vec<Ev> {
            let mut out = vec![];
            unsafe {
                let pool = objc_autoreleasePoolPush();
                let bh = rect(self.view, "bounds\0").h;
                loop {
                    let past: Id = msg!(Id, cls("NSDate"), "distantPast");
                    let ev: Id = msg!(Id, self.app, "nextEventMatchingMask:untilDate:inMode:dequeue:", u64::MAX => u64, past => Id, self.mode => Id, true => bool);
                    if ev.is_null() {
                        break;
                    }
                    let ty: usize = msg!(usize, ev, "type");
                    if ty == 10 {
                        let code: u16 = msg!(u16, ev, "keyCode");
                        let cmd = msg!(usize, ev, "modifierFlags") & (1 << 20) != 0;
                        let s: Id = msg!(Id, ev, "charactersIgnoringModifiers");
                        let p: *const c_char = msg!(*const c_char, s, "UTF8String");
                        let c = if p.is_null() { None } else { CStr::from_ptr(p).to_str().ok().and_then(|s| s.chars().next()) };
                        out.extend(match (code, c) {
                            (53, _) => Some('q'),
                            (123, _) => Some('p'),
                            (124, _) => Some('n'),
                            (_, Some('q' | 'w')) if cmd => Some('q'),
                            (_, c) if !cmd => c,
                            _ => None,
                        }
                        .map(Ev::Key));
                        continue;
                    }
                    let (x, y) = {
                        let l: (f64, f64) = msg!((f64, f64), ev, "locationInWindow");
                        (l.0, bh - l.1)
                    };
                    let inside = y >= 0.0 && msg!(Id, ev, "window") == self.win;
                    match ty {
                        1 if inside => out.push(Ev::Down(x, y, msg!(isize, ev, "clickCount") as u32)),
                        2 => out.push(Ev::Up),
                        6 => out.push(Ev::Drag(x, y)),
                        22 if inside => {
                            let d: f64 = msg!(f64, ev, "scrollingDeltaY");
                            let fine: bool = msg!(bool, ev, "hasPreciseScrollingDeltas");
                            out.push(Ev::Scroll(if fine { -d } else { -d * 10.0 }, x, y));
                        }
                        30 if inside => out.push(Ev::Zoom(1.0 + msg!(f64, ev, "magnification"), x, y)),
                        _ => {}
                    }
                    msg!((), self.app, "sendEvent:", ev => Id);
                }
                msg!((), self.app, "updateWindows");
                if !msg!(bool, self.win, "isVisible") && !msg!(bool, self.win, "isMiniaturized") {
                    out.push(Ev::Quit);
                }
                objc_autoreleasePoolPop(pool);
            }
            out
        }

        pub fn size(&self) -> (f64, f64, f64) {
            unsafe {
                let b = rect(self.view, "bounds\0");
                (b.w, b.h, msg!(f64, self.win, "backingScaleFactor"))
            }
        }

        pub fn show(&mut self, px: &[Rgb], w: usize, h: usize, r: [f64; 4], prog: f64) {
            xrgb(px, &mut self.buf);
            unsafe {
                let pool = objc_autoreleasePoolPush();
                let data = CFDataCreate(null(), self.buf.as_ptr() as *const u8, (self.buf.len() * 4) as isize);
                let prov = CGDataProviderCreateWithCFData(data);
                let img = CGImageCreate(w, h, 8, 32, w * 4, self.cs, 6 | 2 << 12, prov, null(), false, 0);
                let ca = cls("CATransaction");
                msg!((), ca, "begin");
                msg!((), ca, "setDisableActions:", true => bool);
                msg!((), self.layer, "setContents:", img => *const c_void);
                msg!((), self.layer, "setContentsRect:", Rect { x: r[0], y: 1.0 - r[1] - r[3], w: r[2], h: r[3] } => Rect);
                let b = rect(self.view, "bounds\0");
                msg!((), self.bar, "setFrame:", Rect { x: 0.0, y: 0.0, w: b.w * prog, h: 3.0 } => Rect);
                msg!((), ca, "commit");
                CGImageRelease(img);
                CGDataProviderRelease(prov);
                CFRelease(data);
                objc_autoreleasePoolPop(pool);
            }
        }

        pub fn title(&mut self, s: &str) {
            unsafe {
                let t = nsstr(s);
                msg!((), self.win, "setTitle:", t => Id);
                msg!((), t, "release");
            }
        }

        pub fn full(&mut self) {
            unsafe { msg!((), self.win, "toggleFullScreen:", null::<c_void>() as Id => Id) }
        }
    }

    impl Drop for Os {
        fn drop(&mut self) {
            unsafe { msg!((), self.win, "close") }
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn crop(src: &[u32], w: usize, h: usize, r: [f64; 4], out: &mut Vec<u32>) {
    if r == [0.0, 0.0, 1.0, 1.0] {
        out.clear();
        out.extend_from_slice(src);
        return;
    }
    out.resize(w * h, 0);
    for y in 0..h {
        let sy = ((r[1] + r[3] * (y as f64 + 0.5) / h as f64) * h as f64).clamp(0.0, h as f64 - 1.0) as usize;
        for x in 0..w {
            let sx = ((r[0] + r[2] * (x as f64 + 0.5) / w as f64) * w as f64).clamp(0.0, w as f64 - 1.0) as usize;
            out[y * w + x] = src[sy * w + sx];
        }
    }
}

#[cfg(target_os = "linux")]
mod os {
    use super::{crop, fit, xrgb, Ev};
    use crate::Rgb;
    use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CString};
    use std::io;
    use std::ptr::{null, null_mut};

    type Dpy = *mut c_void;

    #[repr(C)]
    struct Btn {
        ty: c_int,
        serial: c_ulong,
        send: c_int,
        dpy: Dpy,
        win: c_ulong,
        root: c_ulong,
        sub: c_ulong,
        time: c_ulong,
        x: c_int,
        y: c_int,
        xr: c_int,
        yr: c_int,
        state: c_uint,
        button: c_uint,
        same: c_int,
    }

    #[repr(C)]
    struct Conf {
        ty: c_int,
        serial: c_ulong,
        send: c_int,
        dpy: Dpy,
        ev: c_ulong,
        win: c_ulong,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
    }

    #[repr(C)]
    struct Msg {
        ty: c_int,
        serial: c_ulong,
        send: c_int,
        dpy: Dpy,
        win: c_ulong,
        kind: c_ulong,
        format: c_int,
        data: [c_long; 5],
    }

    #[link(name = "X11")]
    extern "C" {
        fn XOpenDisplay(n: *const c_char) -> Dpy;
        fn XDefaultScreen(d: Dpy) -> c_int;
        fn XRootWindow(d: Dpy, s: c_int) -> c_ulong;
        fn XDefaultVisual(d: Dpy, s: c_int) -> *mut c_void;
        fn XDefaultGC(d: Dpy, s: c_int) -> *mut c_void;
        fn XDefaultDepth(d: Dpy, s: c_int) -> c_int;
        fn XDisplayWidth(d: Dpy, s: c_int) -> c_int;
        fn XDisplayHeight(d: Dpy, s: c_int) -> c_int;
        #[allow(clippy::too_many_arguments)]
        fn XCreateSimpleWindow(d: Dpy, p: c_ulong, x: c_int, y: c_int, w: c_uint, h: c_uint, b: c_uint, bc: c_ulong, bg: c_ulong) -> c_ulong;
        fn XSelectInput(d: Dpy, w: c_ulong, m: c_long) -> c_int;
        fn XInternAtom(d: Dpy, n: *const c_char, only: c_int) -> c_ulong;
        fn XSetWMProtocols(d: Dpy, w: c_ulong, a: *mut c_ulong, n: c_int) -> c_int;
        fn XMapWindow(d: Dpy, w: c_ulong) -> c_int;
        fn XStoreName(d: Dpy, w: c_ulong, n: *const c_char) -> c_int;
        fn XPending(d: Dpy) -> c_int;
        fn XNextEvent(d: Dpy, e: *mut [c_long; 24]) -> c_int;
        fn XLookupString(e: *mut [c_long; 24], b: *mut c_char, n: c_int, k: *mut c_ulong, s: *mut c_void) -> c_int;
        #[allow(clippy::too_many_arguments)]
        fn XCreateImage(d: Dpy, v: *mut c_void, depth: c_uint, f: c_int, off: c_int, data: *mut c_char, w: c_uint, h: c_uint, pad: c_int, row: c_int) -> *mut c_void;
        #[allow(clippy::too_many_arguments)]
        fn XPutImage(d: Dpy, w: c_ulong, gc: *mut c_void, i: *mut c_void, sx: c_int, sy: c_int, dx: c_int, dy: c_int, iw: c_uint, ih: c_uint) -> c_int;
        fn XFree(p: *mut c_void) -> c_int;
        fn XSetForeground(d: Dpy, gc: *mut c_void, c: c_ulong) -> c_int;
        fn XFillRectangle(d: Dpy, w: c_ulong, gc: *mut c_void, x: c_int, y: c_int, iw: c_uint, ih: c_uint) -> c_int;
        fn XSendEvent(d: Dpy, w: c_ulong, prop: c_int, m: c_long, e: *mut Msg) -> c_int;
        fn XFlush(d: Dpy) -> c_int;
        fn XDestroyWindow(d: Dpy, w: c_ulong) -> c_int;
        fn XCloseDisplay(d: Dpy) -> c_int;
    }

    pub struct Os {
        dpy: Dpy,
        win: c_ulong,
        scr: c_int,
        gc: *mut c_void,
        close: c_ulong,
        size: (f64, f64),
        bg: c_ulong,
        last: (c_ulong, c_int, c_int),
        buf: Vec<u32>,
        img: Vec<u32>,
    }

    fn atom(d: Dpy, n: &str) -> c_ulong {
        let n = CString::new(n).unwrap();
        unsafe { XInternAtom(d, n.as_ptr(), 0) }
    }

    impl Os {
        pub fn open(aw: usize, ah: usize, title: &str, bg: Rgb) -> io::Result<Os> {
            unsafe {
                let dpy = XOpenDisplay(null());
                if dpy.is_null() {
                    return Err(io::Error::other("no X display"));
                }
                let scr = XDefaultScreen(dpy);
                // frames are 32-bit 0RGB pixels
                if XDefaultDepth(dpy, scr) < 24 {
                    return Err(io::Error::other("X display is not 24-bit colour"));
                }
                let (w, h, _) = fit(aw, ah, XDisplayWidth(dpy, scr) as f64 * 0.85, XDisplayHeight(dpy, scr) as f64 * 0.85);
                let bg = xrgb_of(bg);
                let win = XCreateSimpleWindow(dpy, XRootWindow(dpy, scr), 0, 0, w as c_uint, h as c_uint, 0, 0, bg);
                XSelectInput(dpy, win, 1 | 1 << 2 | 1 << 3 | 1 << 13 | 1 << 15 | 1 << 17);
                let mut close = atom(dpy, "WM_DELETE_WINDOW");
                XSetWMProtocols(dpy, win, &mut close, 1);
                XMapWindow(dpy, win);
                let mut o = Os { dpy, win, scr, gc: XDefaultGC(dpy, scr), close, size: (w as f64, h as f64), bg, last: (0, 0, 0), buf: vec![], img: vec![] };
                o.title(title);
                Ok(o)
            }
        }

        pub fn poll(&mut self) -> Vec<Ev> {
            let mut out = vec![];
            unsafe {
                while XPending(self.dpy) > 0 {
                    let mut e = [0 as c_long; 24];
                    XNextEvent(self.dpy, &mut e);
                    let b = &*(e.as_ptr() as *const Btn);
                    let (x, y) = (b.x as f64, b.y as f64);
                    match b.ty {
                        2 => {
                            let (mut buf, mut ks) = ([0 as c_char; 8], 0 as c_ulong);
                            let n = XLookupString(&mut e, buf.as_mut_ptr(), 8, &mut ks, null_mut());
                            out.extend(match ks {
                                0xff1b => Some('q'),
                                0xff51 => Some('p'),
                                0xff53 => Some('n'),
                                _ if n > 0 => Some(buf[0] as u8 as char),
                                _ => None,
                            }
                            .map(Ev::Key));
                        }
                        4 if b.button == 4 || b.button == 5 => out.push(Ev::Scroll(if b.button == 4 { -40.0 } else { 40.0 }, x, y)),
                        4 if b.button == 1 => {
                            let dbl = b.time.wrapping_sub(self.last.0) < 400 && (b.x - self.last.1).abs() < 5 && (b.y - self.last.2).abs() < 5;
                            self.last = (b.time, b.x, b.y);
                            out.push(Ev::Down(x, y, if dbl { 2 } else { 1 }));
                        }
                        5 if b.button == 1 => out.push(Ev::Up),
                        6 => out.push(Ev::Drag(x, y)),
                        12 => out.push(Ev::Expose),
                        22 => {
                            let c = &*(e.as_ptr() as *const Conf);
                            self.size = (c.w as f64, c.h as f64);
                        }
                        33 if (*(e.as_ptr() as *const Msg)).data[0] as c_ulong == self.close => out.push(Ev::Quit),
                        _ => {}
                    }
                }
            }
            out
        }

        pub fn size(&self) -> (f64, f64, f64) {
            (self.size.0, self.size.1, 1.0)
        }

        pub fn show(&mut self, px: &[Rgb], w: usize, h: usize, r: [f64; 4], prog: f64) {
            xrgb(px, &mut self.buf);
            crop(&self.buf, w, h, r, &mut self.img);
            let (ww, wh) = (self.size.0 as c_int, self.size.1 as c_int);
            let (dx, dy) = ((ww - w as c_int) / 2, (wh - h as c_int) / 2);
            unsafe {
                let depth = XDefaultDepth(self.dpy, self.scr) as c_uint;
                let im = XCreateImage(self.dpy, XDefaultVisual(self.dpy, self.scr), depth, 2, 0, self.img.as_mut_ptr() as *mut c_char, w as c_uint, h as c_uint, 32, 0);
                if !im.is_null() {
                    XPutImage(self.dpy, self.win, self.gc, im, 0, 0, dx, dy, w as c_uint, h as c_uint);
                    XFree(im);
                }
                XSetForeground(self.dpy, self.gc, self.bg);
                for (x, y, a, b) in [(0, 0, ww, dy), (0, dy + h as c_int, ww, dy + 1), (0, 0, dx, wh), (dx + w as c_int, 0, dx + 1, wh)] {
                    if a > 0 && b > 0 {
                        XFillRectangle(self.dpy, self.win, self.gc, x, y, a as c_uint, b as c_uint);
                    }
                }
                XSetForeground(self.dpy, self.gc, 0x96a0be);
                XFillRectangle(self.dpy, self.win, self.gc, 0, wh - 3, (ww as f64 * prog) as c_uint + 1, 3);
                XFlush(self.dpy);
            }
        }

        pub fn title(&mut self, s: &str) {
            let c = CString::new(s.replace('\0', "")).unwrap();
            unsafe { XStoreName(self.dpy, self.win, c.as_ptr()) };
        }

        pub fn full(&mut self) {
            let mut m = Msg { ty: 33, serial: 0, send: 1, dpy: self.dpy, win: self.win, kind: atom(self.dpy, "_NET_WM_STATE"), format: 32, data: [2, atom(self.dpy, "_NET_WM_STATE_FULLSCREEN") as c_long, 0, 1, 0] };
            unsafe {
                XSendEvent(self.dpy, XRootWindow(self.dpy, self.scr), 0, 1 << 19 | 1 << 20, &mut m);
                XFlush(self.dpy);
            }
        }
    }

    fn xrgb_of(c: Rgb) -> c_ulong {
        (c[0] as c_ulong) << 16 | (c[1] as c_ulong) << 8 | c[2] as c_ulong
    }

    impl Drop for Os {
        fn drop(&mut self) {
            unsafe {
                XDestroyWindow(self.dpy, self.win);
                XCloseDisplay(self.dpy);
            }
        }
    }
}

// win32 and gdi
#[cfg(windows)]
mod os {
    use super::{fit, xrgb, Ev};
    use crate::Rgb;
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::io;
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct WndClass {
        style: u32,
        proc_: extern "system" fn(isize, u32, usize, isize) -> isize,
        cls_extra: i32,
        wnd_extra: i32,
        inst: isize,
        icon: isize,
        cursor: isize,
        bg: isize,
        menu: *const u16,
        name: *const u16,
    }

    #[repr(C)]
    struct Msg {
        hwnd: isize,
        msg: u32,
        w: usize,
        l: isize,
        time: u32,
        pt: [i32; 2],
        private: u32,
    }

    #[repr(C)]
    struct Rect {
        l: i32,
        t: i32,
        r: i32,
        b: i32,
    }

    #[repr(C)]
    struct Bmi {
        size: u32,
        w: i32,
        h: i32,
        planes: u16,
        bits: u16,
        comp: u32,
        img: u32,
        xp: i32,
        yp: i32,
        used: u32,
        imp: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(c: *const WndClass) -> u16;
        #[allow(clippy::too_many_arguments)]
        fn CreateWindowExW(ex: u32, c: *const u16, n: *const u16, st: u32, x: i32, y: i32, w: i32, h: i32, p: isize, m: isize, i: isize, a: *mut c_void) -> isize;
        fn DefWindowProcW(h: isize, m: u32, w: usize, l: isize) -> isize;
        fn PeekMessageW(m: *mut Msg, h: isize, a: u32, b: u32, r: u32) -> i32;
        fn TranslateMessage(m: *const Msg) -> i32;
        fn DispatchMessageW(m: *const Msg) -> isize;
        fn GetClientRect(h: isize, r: *mut Rect) -> i32;
        fn GetDC(h: isize) -> isize;
        fn ReleaseDC(h: isize, dc: isize) -> i32;
        fn SetWindowTextW(h: isize, s: *const u16) -> i32;
        fn FillRect(dc: isize, r: *const Rect, b: isize) -> i32;
        fn ShowWindow(h: isize, c: i32) -> i32;
        fn IsZoomed(h: isize) -> i32;
        fn DestroyWindow(h: isize) -> i32;
        fn SetProcessDPIAware() -> i32;
        fn GetSystemMetrics(i: i32) -> i32;
        fn LoadCursorW(i: isize, n: *const u16) -> isize;
        fn SetCapture(h: isize) -> isize;
        fn ReleaseCapture() -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        #[allow(clippy::too_many_arguments)]
        fn StretchDIBits(dc: isize, xd: i32, yd: i32, wd: i32, hd: i32, xs: i32, ys: i32, ws: i32, hs: i32, bits: *const c_void, bmi: *const Bmi, u: u32, rop: u32) -> i32;
        fn SetStretchBltMode(dc: isize, m: i32) -> i32;
        fn CreateSolidBrush(c: u32) -> isize;
        fn DeleteObject(o: isize) -> i32;
        fn GetDeviceCaps(dc: isize, i: i32) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(n: *const u16) -> isize;
    }

    thread_local! {
        static EVS: RefCell<(Vec<Ev>, f64, f64)> = const { RefCell::new((vec![], 0.0, 0.0)) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    extern "system" fn wndproc(h: isize, m: u32, w: usize, l: isize) -> isize {
        let (x, y) = ((l & 0xffff) as i16 as f64, ((l >> 16) & 0xffff) as i16 as f64);
        let ev = match m {
            0x10 => Some(Ev::Quit),
            0x100 => match w {
                0x1b => Some(Ev::Key('q')),
                0x25 => Some(Ev::Key('p')),
                0x27 => Some(Ev::Key('n')),
                _ => None,
            },
            0x102 if w >= 0x20 => char::from_u32(w as u32).map(Ev::Key),
            0x200 => {
                EVS.with(|e| (e.borrow_mut().1, e.borrow_mut().2) = (x, y));
                (w & 1 != 0).then_some(Ev::Drag(x, y))
            }
            0x201 | 0x203 => unsafe {
                SetCapture(h);
                Some(Ev::Down(x, y, if m == 0x203 { 2 } else { 1 }))
            },
            0x202 => unsafe {
                ReleaseCapture();
                Some(Ev::Up)
            },
            0x20a => {
                let d = ((w >> 16) & 0xffff) as i16 as f64;
                let (mx, my) = EVS.with(|e| (e.borrow().1, e.borrow().2));
                Some(Ev::Scroll(-d / 3.0, mx, my))
            }
            0x0f => {
                EVS.with(|e| e.borrow_mut().0.push(Ev::Expose));
                return unsafe { DefWindowProcW(h, m, w, l) };
            }
            _ => return unsafe { DefWindowProcW(h, m, w, l) },
        };
        EVS.with(|e| e.borrow_mut().0.extend(ev));
        0
    }

    pub struct Os {
        hwnd: isize,
        bg: Rgb,
        scale: f64,
        buf: Vec<u32>,
    }

    impl Os {
        pub fn open(aw: usize, ah: usize, title: &str, bg: Rgb) -> io::Result<Os> {
            unsafe {
                SetProcessDPIAware();
                let inst = GetModuleHandleW(null());
                let name = wide("fourier-trace");
                let wc = WndClass { style: 8 | 2 | 1, proc_: wndproc, cls_extra: 0, wnd_extra: 0, inst, icon: 0, cursor: LoadCursorW(0, 32512 as *const u16), bg: 0, menu: null(), name: name.as_ptr() };
                RegisterClassW(&wc);
                let (w, h, _) = fit(aw, ah, GetSystemMetrics(0) as f64 * 0.85, GetSystemMetrics(1) as f64 * 0.85);
                let t = wide(title);
                let hwnd = CreateWindowExW(0, name.as_ptr(), t.as_ptr(), 0x00CF0000 | 0x10000000, 0x80000000u32 as i32, 0x80000000u32 as i32, w as i32, h as i32, 0, 0, inst, null_mut());
                if hwnd == 0 {
                    return Err(io::Error::other("could not open a window"));
                }
                let dc = GetDC(hwnd);
                let scale = GetDeviceCaps(dc, 88) as f64 / 96.0;
                ReleaseDC(hwnd, dc);
                Ok(Os { hwnd, bg, scale: scale.max(1.0), buf: vec![] })
            }
        }

        pub fn poll(&mut self) -> Vec<Ev> {
            unsafe {
                let mut m: Msg = std::mem::zeroed();
                while PeekMessageW(&mut m, 0, 0, 0, 1) != 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            let s = self.scale;
            EVS.with(|e| std::mem::take(&mut e.borrow_mut().0))
                .into_iter()
                .map(|e| match e {
                    Ev::Down(x, y, n) => Ev::Down(x / s, y / s, n),
                    Ev::Drag(x, y) => Ev::Drag(x / s, y / s),
                    Ev::Scroll(d, x, y) => Ev::Scroll(d, x / s, y / s),
                    e => e,
                })
                .collect()
        }

        pub fn size(&self) -> (f64, f64, f64) {
            let mut r = Rect { l: 0, t: 0, r: 0, b: 0 };
            unsafe { GetClientRect(self.hwnd, &mut r) };
            ((r.r - r.l) as f64 / self.scale, (r.b - r.t) as f64 / self.scale, self.scale)
        }

        pub fn show(&mut self, px: &[Rgb], w: usize, h: usize, r: [f64; 4], prog: f64) {
            xrgb(px, &mut self.buf);
            let mut cr = Rect { l: 0, t: 0, r: 0, b: 0 };
            let bmi = Bmi { size: 40, w: w as i32, h: -(h as i32), planes: 1, bits: 32, comp: 0, img: 0, xp: 0, yp: 0, used: 0, imp: 0 };
            let bgr = |c: Rgb| c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16;
            unsafe {
                GetClientRect(self.hwnd, &mut cr);
                let (ww, wh) = (cr.r, cr.b);
                let (dx, dy) = ((ww - w as i32) / 2, (wh - h as i32) / 2);
                let dc = GetDC(self.hwnd);
                SetStretchBltMode(dc, 4);
                let src = [r[0] * w as f64, r[1] * h as f64, r[2] * w as f64, r[3] * h as f64].map(|v| v.round() as i32);
                StretchDIBits(dc, dx, dy, w as i32, h as i32, src[0], src[1], src[2], src[3], self.buf.as_ptr() as *const c_void, &bmi, 0, 0x00CC0020);
                let b = CreateSolidBrush(bgr(self.bg));
                for rc in [Rect { l: 0, t: 0, r: ww, b: dy }, Rect { l: 0, t: dy + h as i32, r: ww, b: wh }, Rect { l: 0, t: 0, r: dx, b: wh }, Rect { l: dx + w as i32, t: 0, r: ww, b: wh }] {
                    FillRect(dc, &rc, b);
                }
                DeleteObject(b);
                let b = CreateSolidBrush(bgr([150, 160, 190]));
                FillRect(dc, &Rect { l: 0, t: wh - 3, r: (ww as f64 * prog) as i32 + 1, b: wh }, b);
                DeleteObject(b);
                ReleaseDC(self.hwnd, dc);
            }
        }

        pub fn title(&mut self, s: &str) {
            let t = wide(s);
            unsafe { SetWindowTextW(self.hwnd, t.as_ptr()) };
        }

        pub fn full(&mut self) {
            unsafe { ShowWindow(self.hwnd, if IsZoomed(self.hwnd) != 0 { 9 } else { 3 }) };
        }
    }

    impl Drop for Os {
        fn drop(&mut self) {
            unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_aspect() {
        assert_eq!(fit(200, 100, 1000.0, 1000.0), (1000, 500, 5.0));
        assert_eq!(fit(100, 200, 1000.0, 1000.0), (500, 1000, 5.0));
        assert_eq!(fit(100, 100, 0.0, 10.0).0, 1);
    }

    #[test]
    fn crop_picks_the_right_quarter() {
        let src: Vec<u32> = (0..16).collect();
        let mut out = vec![];
        crop(&src, 4, 4, [0.5, 0.5, 0.5, 0.5], &mut out);
        assert_eq!(out, vec![10, 10, 11, 11, 10, 10, 11, 11, 14, 14, 15, 15, 14, 14, 15, 15]);
    }

    #[test]
    fn zoom_keeps_point_and_stays_inside() {
        let mut v = View::ALL;
        v.zoom(4.0, (0.5, 0.5));
        assert_eq!(v, View { x: 0.375, y: 0.375, z: 4.0 });
        v.pan(10.0, -10.0);
        assert_eq!((v.x, v.y), (0.75, 0.0));
        v.zoom(0.1, (0.9, 0.9));
        assert_eq!(v, View::ALL);
    }
}
