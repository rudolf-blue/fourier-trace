use crate::trace::{self, Shape};
use crate::Rgb;

pub fn svg(w: usize, h: usize, bg: Rgb, shapes: &[Shape], curves: bool) -> String {
    trace::svg(w, h, Some(bg), shapes, "", (w.max(h) as f64 / 800.0).max(0.5), curves)
}

#[cfg(feature = "cli")]
const WASM: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/player.wasm"));

#[cfg(feature = "cli")]
fn b64(d: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(d.len() * 4 / 3 + 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

#[cfg(feature = "cli")]
pub fn page(a: &crate::anim::Anim, sec: f64, k: usize, par: usize, pts: usize, order: bool) -> Result<String, String> {
    if WASM.is_empty() {
        return Err("html needs the wasm32 target: rustup target add wasm32-unknown-unknown, then rebuild".into());
    }
    let bg = a.th.bg.map(|c| c as f64 / 255.0);
    Ok(format!(
        "<!doctype html><meta charset=utf-8><title>fourier-trace</title>\n<style>body{{margin:0;background:rgb({},{},{});overflow:hidden}}svg,canvas{{position:fixed;inset:0;width:100vw;height:100vh;display:block}}</style>\n{}\n<canvas></canvas>\n<script>\nconst P={{wasm:\"{}\",sec:{sec},k:{k},par:{par},pts:{pts},order:{},bg:[{},{},{}]}};\n{}</script>\n",
        a.th.bg[0], a.th.bg[1], a.th.bg[2], svg(a.w, a.h, a.th.bg, &a.src, !order), b64(WASM), order as u8, bg[0], bg[1], bg[2], JS
    ))
}

#[cfg(feature = "cli")]
const JS: &str = r##"(async () => {
  const svg = document.querySelector('svg').outerHTML, cv = document.querySelector('canvas');
  const bin = Uint8Array.from(atob(P.wasm), c => c.charCodeAt(0));
  const x = (await WebAssembly.instantiate(bin, {})).instance.exports;
  const src = new TextEncoder().encode(svg), p = x.alloc(src.length);
  new Uint8Array(x.memory.buffer, p, src.length).set(src);
  const len = x.init(p, src.length, P.k, P.par, P.pts, P.order);
  const gl = cv.getContext('webgl');
  const sh = (t, s) => { const o = gl.createShader(t); gl.shaderSource(o, s); gl.compileShader(o); return o; };
  const pr = gl.createProgram();
  gl.attachShader(pr, sh(gl.VERTEX_SHADER, 'attribute vec2 a;varying vec2 u;void main(){u=vec2(a.x+1.,1.-a.y)/2.;gl_Position=vec4(a,0,1);}'));
  gl.attachShader(pr, sh(gl.FRAGMENT_SHADER, 'precision mediump float;varying vec2 u;uniform sampler2D t;void main(){gl_FragColor=texture2D(t,u);}'));
  gl.linkProgram(pr); gl.useProgram(pr);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
  document.querySelector('svg').style.visibility = 'hidden';
  let t0 = null, last = -1;
  document.onclick = () => { t0 = null; };
  function step(now) {
    if (t0 === null) t0 = now;
    const d = devicePixelRatio, w = Math.round(innerWidth * d), h = Math.round(innerHeight * d);
    const t = Math.min((now - t0) / 1000 / P.sec, len);
    if (cv.width !== w || cv.height !== h) { cv.width = w; cv.height = h; last = -1; }
    if (t !== last) {
      const q = x.frame(t, w, h), iw = x.fw(), ih = x.fh();
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, iw, ih, 0, gl.RGB, gl.UNSIGNED_BYTE, new Uint8Array(x.memory.buffer, q, iw * ih * 3));
      gl.clearColor(P.bg[0], P.bg[1], P.bg[2], 1); gl.clear(gl.COLOR_BUFFER_BIT);
      gl.viewport((w - iw) >> 1, (h - ih) >> 1, iw, ih);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
      last = t;
    }
    requestAnimationFrame(step);
  }
  requestAnimationFrame(step);
})();
"##;

#[cfg(target_arch = "wasm32")]
mod web {
    use crate::anim::{build, Anim};
    use crate::raster::{Aa, Cache, DARK, NIGHT};
    use std::cell::RefCell;

    struct Player {
        a: Anim,
        out: Option<(Cache<Aa>, Aa, [f64; 3])>,
    }

    thread_local! {
        static P: RefCell<Option<Player>> = const { RefCell::new(None) };
    }

    #[no_mangle]
    pub extern "C" fn alloc(n: usize) -> *mut u8 {
        let mut v = Vec::<u8>::with_capacity(n);
        let p = v.as_mut_ptr();
        std::mem::forget(v);
        p
    }

    #[no_mangle]
    pub extern "C" fn init(p: *const u8, n: usize, k: usize, par: usize, pts: usize, order: u32) -> f64 {
        let s = unsafe { std::slice::from_raw_parts(p, n) };
        let Ok((w, h, sh)) = std::str::from_utf8(s).map_err(|e| e.to_string()).and_then(crate::trace::parse) else { return -1.0 };
        let mut a = build(w, h, &sh, k, par, pts);
        a.th = if a.keep { NIGHT } else { DARK };
        if order != 0 {
            a.in_order();
        }
        let len = a.len;
        P.with(|x| *x.borrow_mut() = Some(Player { a, out: None }));
        len
    }

    #[no_mangle]
    pub extern "C" fn frame(t: f64, w: usize, h: usize) -> *const u8 {
        P.with(|x| {
            let mut x = x.borrow_mut();
            let Some(p) = x.as_mut() else { return std::ptr::null() };
            let (w, h) = (w.max(1), h.max(1));
            let s = (w as f64 / p.a.w as f64).min(h as f64 / p.a.h as f64);
            if p.out.as_ref().is_none_or(|o| (o.1.im.w, o.1.im.h) != (w, h)) {
                let (iw, ih) = (p.a.w as f64 * s, p.a.h as f64 * s);
                let lw = (iw.max(ih) / 640.0).max(1.0);
                let v = [s, -((w as f64 - iw) / 2.0).floor(), -((h as f64 - ih) / 2.0).floor()];
                p.out = Some((Cache::new(Aa::new(w, h, p.a.th.bg, lw)), Aa::new(w, h, p.a.th.bg, lw), v));
            }
            let (c, im, v) = p.out.as_mut().unwrap();
            c.render(&p.a, t, *v, im);
            im.im.px.as_ptr() as *const u8
        })
    }

    #[no_mangle]
    pub extern "C" fn fw() -> usize {
        P.with(|x| x.borrow().as_ref().and_then(|p| p.out.as_ref()).map_or(0, |o| o.1.im.w))
    }

    #[no_mangle]
    pub extern "C" fn fh() -> usize {
        P.with(|x| x.borrow().as_ref().and_then(|p| p.out.as_ref()).map_or(0, |o| o.1.im.h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{build, Anim};

    fn anim() -> Anim {
        let l: Vec<_> = (0..64)
            .map(|i| {
                let a = i as f64 / 64.0 * std::f64::consts::TAU;
                (50.0 + 20.0 * a.cos(), 50.0 + 20.0 * a.sin())
            })
            .collect();
        let regs = [Shape { nz: false, col: [200, 0, 0], fill: true, paths: vec![(l.clone(), true)] }, Shape { nz: false, col: [0, 0, 200], fill: true, paths: vec![(l, true)] }];
        build(100, 100, &regs, 16, 8, 256)
    }

    #[test]
    fn page_carries_svg_and_wasm() {
        let s = page(&anim(), 3.0, 16, 8, 256, false).unwrap();
        assert!(s.contains("<svg") && s.contains("WebAssembly.instantiate") && s.contains("wasm:\"AGFzbQ"));
    }

    #[test]
    fn static_svg() {
        let a = anim();
        let s = svg(a.w, a.h, a.th.bg, &a.src, true);
        assert!(s.starts_with("<svg") && s.ends_with("</svg>"));
        assert!(s.contains("#c80000") && s.contains("#0000c8"));
    }
}
