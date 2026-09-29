use crate::anim::Anim;
use crate::Rgb;
use image::ImageEncoder;
use std::fmt::Write;

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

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

fn under(a: &Anim) -> Option<String> {
    if a.keep || a.px.is_empty() {
        return None;
    }
    let mut px = vec![a.th.bg; a.w * a.h];
    for (r, ps) in a.px.iter().enumerate() {
        for &i in ps {
            px[i as usize] = a.col[r];
        }
    }
    let px = px.concat();
    let mut png = vec![];
    image::codecs::png::PngEncoder::new(&mut png).write_image(&px, a.w as u32, a.h as u32, image::ExtendedColorType::Rgb8).ok()?;
    Some(b64(&png))
}

pub fn svg(a: &Anim, hidden: bool) -> String {
    let mut s = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}"><rect width="100%" height="100%" fill="{}"/>"#,
        a.w, a.h, hex(a.th.bg)
    );
    let hide = if hidden { r#" display="none""# } else { "" };
    if let Some(d) = under(a) {
        write!(s, r#"<image id="u" width="{}" height="{}" href="data:image/png;base64,{d}"{hide}/>"#, a.w, a.h).unwrap();
    }
    for r in 0..a.col.len() {
        let mut d = String::new();
        for t in a.tr.iter().filter(|t| t.reg == r) {
            for (i, p) in t.pts.iter().enumerate() {
                write!(d, "{}{:.1} {:.1}", if i == 0 { "M" } else { "L" }, p.0, p.1).unwrap();
            }
            if t.span == 1.0 {
                d.push('Z');
            }
        }
        let c = hex(a.col[r]);
        if a.keep {
            let lw = a.w.max(a.h) as f64 / 800.0;
            write!(s, r#"<path class="r" fill="none" stroke="{c}" stroke-width="{lw:.2}" stroke-linejoin="round" d="{d}"{hide}/>"#).unwrap();
        } else {
            write!(s, r#"<path class="r" fill="{c}" stroke="{c}" stroke-width="1" stroke-linejoin="round" fill-rule="evenodd" d="{d}"{hide}/>"#).unwrap();
        }
    }
    s + "</svg>"
}

pub fn page(a: &Anim, sec: f64) -> String {
    let lw = a.w.max(a.h) as f64 / 400.0;
    let th = &a.th;
    let mut j = format!(
        r#"{{"len":{},"sec":{},"lw":{:.2},"keep":{},"done":{:?},"col":["{}","{}","{}"],"tr":["#,
        a.len,
        sec,
        lw,
        a.keep,
        a.done,
        hex(th.circ),
        hex(th.arm),
        hex(th.pen)
    );
    for (i, t) in a.tr.iter().enumerate() {
        if i > 0 {
            j.push(',');
        }
        let n = if t.span == 1.0 { t.pts.len() } else { ((t.pts.len() - 1) as f64 / t.span) as usize };
        write!(j, r#"{{"r":{},"a":{:.4},"d":{:.4},"s":{},"n":{},"m":{},"t":["#, t.reg, t.start, t.dur, t.span, n, t.pts.len()).unwrap();
        for (k, x) in t.terms.iter().enumerate() {
            write!(j, "{}[{},{:.3},{:.3}]", if k > 0 { "," } else { "" }, x.f, x.c.0, x.c.1).unwrap();
        }
        j.push_str("]}");
    }
    j.push_str("]}");
    format!(
        "<!doctype html><meta charset=utf-8><title>fourier-trace</title>\n<style>body{{margin:0;background:{}}}svg{{width:100vw;height:100vh;display:block}}</style>\n{}\n<script>\nconst D={};\n{}</script>\n",
        hex(a.th.bg),
        svg(a, true),
        j,
        JS
    )
}

const JS: &str = r##"const svg = document.querySelector('svg'), regs = [...svg.querySelectorAll('.r')], U = document.getElementById('u');
const mk = (c, w) => {
  const p = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  p.setAttribute('fill', 'none'); p.setAttribute('stroke', c); p.setAttribute('stroke-width', w);
  svg.append(p); return p;
};
const circ = mk(D.col[0], D.lw), arm = mk(D.col[1], D.lw), pen = mk(D.col[2], D.lw * 1.5);
const chain = (ts, s) => {
  let x = 0, y = 0;
  return ts.map(([f, re, im]) => {
    const a = 2 * Math.PI * f * s;
    x += re * Math.cos(a) - im * Math.sin(a); y += re * Math.sin(a) + im * Math.cos(a);
    return [x, y];
  });
};
for (const tr of D.tr) tr.pts = Array.from({ length: tr.m }, (_, i) => chain(tr.t, i / tr.n).at(-1));
const full = regs.map(el => el.getAttribute('d'));
const P = q => q[0].toFixed(1) + ' ' + q[1].toFixed(1), line = ps => 'M' + ps.map(P).join('L');
let t0 = null;
document.onclick = () => t0 = null;
function step(now) {
  if (t0 === null) t0 = now;
  const t = Math.min((now - t0) / 1000 / D.sec, D.len);
  let c = '', a = '', p = '';
  if (U) U.setAttribute('display', t >= D.len ? 'inline' : 'none');
  regs.forEach((el, r) => {
    const on = D.done[r] <= t;
    el.setAttribute('display', on ? 'inline' : 'none');
    if (D.keep && on && el.k !== 1) { el.setAttribute('d', full[r]); el.k = 1; }
  });
  for (const tr of D.tr) {
    if (tr.a <= t && t < tr.a + tr.d) {
      const ph = (t - tr.a) / tr.d, ch = chain(tr.t, ph * tr.s);
      for (let j = 1; j < ch.length; j++) {
        const [x, y] = ch[j - 1], r = Math.hypot(tr.t[j][1], tr.t[j][2]);
        if (r > D.lw) c += `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`;
        a += 'M' + P(ch[j - 1]) + 'L' + P(ch[j]);
      }
      const tail = line(tr.pts.slice(0, Math.floor(ph * tr.m)).concat([ch.at(-1)]));
      if (D.keep) {
        const el = regs[tr.r];
        el.setAttribute('display', 'inline'); el.setAttribute('d', tail); el.k = 0;
      } else p += tail;
    } else if (tr.a + tr.d <= t && D.done[tr.r] > t) p += line(tr.pts) + (tr.s === 1 ? 'Z' : '');
  }
  circ.setAttribute('d', c); arm.setAttribute('d', a); pen.setAttribute('d', p);
  requestAnimationFrame(step);
}
requestAnimationFrame(step);
"##;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::build;
    use crate::quant::Quant;
    use crate::trace::Region;

    fn anim() -> Anim {
        let l: Vec<_> = (0..64)
            .map(|i| {
                let a = i as f64 / 64.0 * std::f64::consts::TAU;
                (50.0 + 20.0 * a.cos(), 50.0 + 20.0 * a.sin())
            })
            .collect();
        let q = Quant { w: 100, h: 100, pal: vec![[200, 0, 0], [0, 0, 200]], lab: vec![] };
        let regs = [Region { px: vec![], color: 0, area: 2, loops: vec![l.clone()] }, Region { px: vec![], color: 1, area: 1, loops: vec![l] }];
        build(&q, &regs, 16, 8)
    }

    #[test]
    fn page_has_regions() {
        let s = page(&anim(), 3.0);
        assert_eq!(s.matches(r#"class="r""#).count(), 2);
        assert_eq!(s.matches(r#"display="none""#).count(), 2);
        assert!(s.contains(r#""len":1"#) && s.contains("requestAnimationFrame"));
    }

    #[test]
    fn base64() {
        assert_eq!((b64(b"Man"), b64(b"Ma"), b64(b"M")), ("TWFu".into(), "TWE=".into(), "TQ==".into()));
    }

    #[test]
    fn static_svg() {
        let s = svg(&anim(), false);
        assert!(s.starts_with("<svg") && s.ends_with("</svg>"));
        assert!(s.contains("#c80000") && s.contains("#0000c8"));
        assert!(!s.contains("display"));
    }
}
