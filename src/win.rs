#[cfg(not(target_os = "macos"))]
pub fn run(_mk: &dyn Fn(usize) -> crate::anim::Anim, _k: usize, _sec: f64, _title: &str) -> std::io::Result<()> {
    Err(std::io::Error::other("--window needs macOS, use --tui or -o"))
}

#[cfg(target_os = "macos")]
pub use mac::run;

pub fn fit(aw: usize, ah: usize, w: f64, h: f64) -> (usize, usize, f64) {
    let s = (w / aw as f64).min(h / ah as f64);
    (((aw as f64 * s) as usize).max(1), ((ah as f64 * s) as usize).max(1), s)
}

#[cfg(target_os = "macos")]
mod mac {
    use super::fit;
    use crate::anim::Anim;
    use crate::play::{Player, KEYS};
    use crate::raster::{Aa, Cache};
    use crate::video::lw;
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::io;
    use std::ptr::null;
    use std::time::{Duration, Instant};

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
        fn CGImageCreate(
            w: usize,
            h: usize,
            bpc: usize,
            bpp: usize,
            row: usize,
            cs: *const c_void,
            info: u32,
            prov: *const c_void,
            decode: *const f64,
            interp: bool,
            intent: i32,
        ) -> *const c_void;
        fn CGImageRelease(i: *const c_void);
    }

    macro_rules! msg {
        ($r:ty, $o:expr, $s:literal $(, $a:expr => $t:ty)*) => {{
            let f: unsafe extern "C" fn(Id, Id $(, $t)*) -> $r = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            f($o as Id, sel_registerName(concat!($s, "\0").as_ptr() as *const c_char) $(, $a)*)
        }};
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

    unsafe fn set_title(win: Id, s: &str) {
        let t = nsstr(s);
        msg!((), win, "setTitle:", t => Id);
        msg!((), t, "release");
    }

    unsafe fn key(ev: Id, win: Id) -> Option<char> {
        let code: u16 = msg!(u16, ev, "keyCode");
        let flags: usize = msg!(usize, ev, "modifierFlags");
        let s: Id = msg!(Id, ev, "charactersIgnoringModifiers");
        let p: *const c_char = msg!(*const c_char, s, "UTF8String");
        let c = if p.is_null() { None } else { CStr::from_ptr(p).to_str().ok().and_then(|s| s.chars().next()) };
        let cmd = flags & (1 << 20) != 0;
        match (code, c) {
            (53, _) => Some('q'),
            (123, _) => Some('p'),
            (124, _) => Some('n'),
            (_, Some('q' | 'w')) if cmd => Some('q'),
            (_, Some('f')) if !cmd => {
                msg!((), win, "toggleFullScreen:", null::<c_void>() as Id => Id);
                None
            }
            (_, c) if !cmd => c,
            _ => None,
        }
    }

    pub fn run(mk: &dyn Fn(usize) -> Anim, k: usize, sec: f64, title: &str) -> io::Result<()> {
        unsafe { go(mk, k, sec, title) }
    }

    unsafe fn go(mk: &dyn Fn(usize) -> Anim, k: usize, sec: f64, title: &str) -> io::Result<()> {
        let mut a = mk(k);
        let mut p = Player::new(k);
        let app: Id = msg!(Id, cls("NSApplication"), "sharedApplication");
        msg!(bool, app, "setActivationPolicy:", 0isize => isize);
        msg!((), app, "finishLaunching");

        let scr: Id = msg!(Id, cls("NSScreen"), "mainScreen");
        let vf = if scr.is_null() { Rect { x: 0.0, y: 0.0, w: 1280.0, h: 800.0 } } else { msg!(Rect, scr, "visibleFrame") };
        let (w, h, _) = fit(a.w, a.h, vf.w * 0.85, vf.h * 0.85);
        let r = Rect { x: vf.x + (vf.w - w as f64) / 2.0, y: vf.y + (vf.h - h as f64) / 2.0, w: w as f64, h: h as f64 };
        let win: Id = msg!(Id, cls("NSWindow"), "alloc");
        let win: Id = msg!(Id, win, "initWithContentRect:styleMask:backing:defer:", r => Rect, 15usize => usize, 2usize => usize, false => bool);
        if win.is_null() {
            return Err(io::Error::other("could not open a window"));
        }
        msg!((), win, "setReleasedWhenClosed:", false => bool);
        msg!((), win, "setCollectionBehavior:", 1usize << 7 => usize);
        set_title(win, title);
        let view: Id = msg!(Id, win, "contentView");
        msg!((), view, "setWantsLayer:", true => bool);
        let layer: Id = msg!(Id, view, "layer");
        let g = nsstr("resizeAspect");
        msg!((), layer, "setContentsGravity:", g => Id);
        let bg = a.th.bg.map(|c| c as f64 / 255.0);
        let col = CGColorCreateSRGB(bg[0], bg[1], bg[2], 1.0);
        msg!((), layer, "setBackgroundColor:", col => *const c_void);
        msg!((), win, "makeKeyAndOrderFront:", null::<c_void>() as Id => Id);
        msg!((), app, "activateIgnoringOtherApps:", true => bool);

        let mode = nsstr("kCFRunLoopDefaultMode");
        let cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let mut canvas: Option<(Cache, Aa, f64)> = None;
        let mut bgrx: Vec<u32> = vec![];
        let mut shown = (f64::NAN, 0, 0, 0);
        let mut last_title = Instant::now();
        let mut nf = 0;
        let frame = Duration::from_micros(16_667);
        'main: loop {
            let t0 = Instant::now();
            let pool = objc_autoreleasePoolPush();
            loop {
                let past: Id = msg!(Id, cls("NSDate"), "distantPast");
                let ev: Id = msg!(Id, app, "nextEventMatchingMask:untilDate:inMode:dequeue:", u64::MAX => u64, past => Id, mode => Id, true => bool);
                if ev.is_null() {
                    break;
                }
                if msg!(usize, ev, "type") == 10 {
                    if let Some(c) = key(ev, win) {
                        let k0 = p.k;
                        if !p.key(c, &mut a, mk) {
                            objc_autoreleasePoolPop(pool);
                            break 'main;
                        }
                        if p.k != k0 {
                            canvas = None;
                        }
                    }
                    continue;
                }
                msg!((), app, "sendEvent:", ev => Id);
            }
            msg!((), app, "updateWindows");
            if !msg!(bool, win, "isVisible") && !msg!(bool, win, "isMiniaturized") {
                objc_autoreleasePoolPop(pool);
                break;
            }
            p.tick(&a, sec);

            let b: Rect = msg!(Rect, view, "bounds");
            let sc: f64 = msg!(f64, win, "backingScaleFactor");
            let (iw, ih, s) = fit(a.w, a.h, b.w * sc, b.h * sc);
            if canvas.as_ref().is_none_or(|c| (c.1.im.w, c.1.im.h) != (iw, ih)) {
                let l = lw(iw, ih);
                canvas = Some((Cache::new(iw, ih, a.th.bg, l), Aa::new(iw, ih, a.th.bg, l), s));
                shown.0 = f64::NAN;
            }
            let now = (p.t, iw, ih, p.k);
            if now != shown {
                let (c, im, s) = canvas.as_mut().unwrap();
                c.render(&a, p.t, *s, im);
                bgrx.clear();
                bgrx.extend(im.im.px.iter().map(|p| (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32));
                let data = CFDataCreate(null(), bgrx.as_ptr() as *const u8, (bgrx.len() * 4) as isize);
                let prov = CGDataProviderCreateWithCFData(data);
                let img = CGImageCreate(iw, ih, 8, 32, iw * 4, cs, 6 | 2 << 12, prov, null(), false, 0);
                msg!((), layer, "setContents:", img => *const c_void);
                CGImageRelease(img);
                CGDataProviderRelease(prov);
                CFRelease(data);
                shown = now;
                nf += 1;
            }
            if last_title.elapsed() > Duration::from_millis(500) {
                let fps = nf as f64 / last_title.elapsed().as_secs_f64();
                nf = 0;
                set_title(win, &format!("{title}   {}  {fps:.0} fps   {KEYS}  [f] full screen", p.status(&a)));
                last_title = Instant::now();
            }
            objc_autoreleasePoolPop(pool);
            if let Some(d) = frame.checked_sub(t0.elapsed()) {
                std::thread::sleep(d);
            }
        }
        msg!((), win, "close");
        Ok(())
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
}
