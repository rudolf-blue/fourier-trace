use crate::quant::{comps, from_oklab, oklab, Quant};
use crate::{Pt, Rgb};
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub col: Rgb,
    pub fill: bool,
    pub nz: bool,
    pub paths: Vec<(Vec<Pt>, bool)>,
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn vectorize(q: &Quant, img: &[Rgb]) -> String {
    let (id, n) = comps(&q.lab, q.w, q.h);
    let mut px = vec![vec![]; n];
    for (i, &c) in id.iter().enumerate() {
        px[c as usize].push(i);
    }
    px.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let shapes: Vec<Shape> = px
        .iter()
        .map(|ps| {
            let c = id[ps[0]];
            let paths = edge_loops(ps, &id, c, q.w, q.h).into_iter().map(|l| (l.iter().map(|p| (p.0 as f64, p.1 as f64)).collect(), true)).collect();
            let s = ps.iter().fold([0f64; 3], |s, &i| {
                let o = oklab(img[i]);
                [0, 1, 2].map(|j| s[j] + o[j] as f64)
            });
            Shape { nz: false, col: from_oklab(s.map(|v| (v / ps.len() as f64) as f32)), fill: true, paths }
        })
        .collect();
    svg(q.w, q.h, None, &shapes, "", 1.0, false)
}

pub fn svg(w: usize, h: usize, bg: Option<Rgb>, shapes: &[Shape], extra: &str, sw: f64, curves: bool) -> String {
    let mut s = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}">"#);
    if let Some(c) = bg {
        write!(s, r#"<rect id="bg" width="100%" height="100%" fill="{}"/>"#, hex(c)).unwrap();
    }
    s.push_str(r#"<g fill-rule="evenodd" stroke-linejoin="round" stroke-width="0.5">"#);
    for sh in shapes {
        let mut pen = Pen { d: String::new(), cur: (0.0, 0.0), start: (0.0, 0.0) };
        for (l, closed) in &sh.paths {
            if curves {
                curve(&mut pen, l, *closed);
            } else if let Some((&p, rest)) = l.split_first() {
                pen.m(p);
                for &q in rest {
                    pen.to('l', &[q]);
                }
            }
            if *closed {
                pen.z();
            }
        }
        let (c, d) = (hex(sh.col), pen.d);
        if sh.fill {
            let nz = if sh.nz { r#" fill-rule="nonzero""# } else { "" };
            write!(s, r#"<path fill="{c}" stroke="{c}"{nz} d="{d}"{extra}/>"#).unwrap();
        } else {
            write!(s, r#"<path fill="none" stroke="{c}" stroke-width="{sw}" d="{d}"{extra}/>"#).unwrap();
        }
    }
    s + "</g></svg>"
}

struct Pen {
    d: String,
    cur: Pt,
    start: Pt,
}

fn round(p: Pt) -> Pt {
    ((p.0 * 100.0).round() / 100.0, (p.1 * 100.0).round() / 100.0)
}

impl Pen {
    fn n(&mut self, v: f64) {
        let t = format!("{}", (v * 100.0).round() / 100.0);
        let t = if let Some(r) = t.strip_prefix("0.") { format!(".{r}") } else if let Some(r) = t.strip_prefix("-0.") { format!("-.{r}") } else { t };
        if !t.starts_with('-') && !self.d.ends_with(|c: char| c.is_ascii_alphabetic()) {
            self.d.push(' ');
        }
        self.d.push_str(&t);
    }

    fn m(&mut self, p: Pt) {
        let p = round(p);
        self.d.push('M');
        self.n(p.0);
        self.n(p.1);
        (self.cur, self.start) = (p, p);
    }

    fn to(&mut self, c: char, ps: &[Pt]) {
        self.d.push(c);
        let b = self.cur;
        for &p in ps {
            let p = round(p);
            self.n(p.0 - b.0);
            self.n(p.1 - b.1);
            self.cur = p;
        }
    }

    fn z(&mut self) {
        self.d.push('z');
        self.cur = self.start;
    }
}

fn curve(pen: &mut Pen, l: &[Pt], closed: bool) {
    let mut v: Vec<(Pt, bool)> = vec![];
    for &p in l {
        match v.last_mut() {
            Some(q) if q.0 == p => q.1 = true,
            _ => v.push((p, false)),
        }
    }
    if closed && v.len() > 1 && v[0].0 == v[v.len() - 1].0 {
        let h = v.pop().unwrap().1;
        v[0].1 |= h;
    }
    let mid = |a: Pt, b: Pt| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let n = v.len();
    if n < 2 {
        if let Some(&(p, _)) = v.first() {
            pen.m(p);
        }
        return;
    }
    if closed && !v.iter().any(|x| x.1) {
        pen.m(mid(v[n - 1].0, v[0].0));
        for i in 0..n {
            pen.to('q', &[v[i].0, mid(v[i].0, v[(i + 1) % n].0)]);
        }
        return;
    }
    if closed {
        let k = v.iter().position(|x| x.1).unwrap();
        v.rotate_left(k);
        v.push(v[0]);
    } else {
        v[0].1 = true;
        v[n - 1].1 = true;
    }
    pen.m(v[0].0);
    let (mut run, mut from) = (vec![], v[0].0);
    for &(p, hard) in &v[1..] {
        if !hard {
            run.push(p);
            continue;
        }
        if let Some(&first) = run.first() {
            pen.to('l', &[mid(from, first)]);
            for i in 0..run.len() {
                pen.to('q', &[run[i], mid(run[i], *run.get(i + 1).unwrap_or(&p))]);
            }
        }
        pen.to('l', &[p]);
        run.clear();
        from = p;
    }
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let css = attr_raw(tag, "style").and_then(|st| st.split(';').find_map(|kv| kv.split_once(':').filter(|(k, _)| k.trim() == name).map(|(_, v)| v.trim())));
    css.or_else(|| attr_raw(tag, name))
}

fn attr_raw<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(i) = tag[from..].find(name).map(|i| i + from) {
        from = i + name.len();
        let v = tag[from..].trim_start().strip_prefix('=').map(str::trim_start);
        if let (true, Some(q @ ('"' | '\''))) = (i == 0 || tag[..i].ends_with(char::is_whitespace), v.and_then(|v| v.chars().next())) {
            return v?[1..].split(q).next();
        }
    }
    None
}

type Paint = Option<Option<Rgb>>;

fn paint(v: &str, grads: &HashMap<String, Rgb>) -> Paint {
    let v = v.trim();
    let named = [
        ("black", [0, 0, 0]), ("white", [255; 3]), ("red", [255, 0, 0]), ("green", [0, 128, 0]), ("lime", [0, 255, 0]),
        ("blue", [0, 0, 255]), ("yellow", [255, 255, 0]), ("orange", [255, 165, 0]), ("purple", [128, 0, 128]),
        ("gray", [128; 3]), ("grey", [128; 3]), ("silver", [192; 3]), ("navy", [0, 0, 128]), ("teal", [0, 128, 128]),
        ("maroon", [128, 0, 0]), ("pink", [255, 192, 203]), ("brown", [165, 42, 42]), ("currentcolor", [0, 0, 0]),
        ("gold", [255, 215, 0]), ("cyan", [0, 255, 255]), ("aqua", [0, 255, 255]), ("magenta", [255, 0, 255]), ("fuchsia", [255, 0, 255]),
        ("olive", [128, 128, 0]), ("violet", [238, 130, 238]), ("indigo", [75, 0, 130]), ("crimson", [220, 20, 60]),
        ("coral", [255, 127, 80]), ("salmon", [250, 128, 114]), ("tomato", [255, 99, 71]), ("skyblue", [135, 206, 235]),
    ];
    if v == "none" || v == "transparent" {
        return Some(None);
    }
    if let Some(id) = v.strip_prefix("url(#").and_then(|r| r.split(')').next()) {
        return Some(Some(grads.get(id).copied().unwrap_or([128; 3])));
    }
    if let Some(r) = v.strip_prefix("rgb(").or_else(|| v.strip_prefix("rgba(")).and_then(|r| r.strip_suffix(')')) {
        let c: Vec<u8> = r.split([',', ' ', '/']).filter(|x| !x.is_empty()).take(3).filter_map(|x| x.trim_end_matches('%').parse::<f64>().ok().map(|n| (if x.ends_with('%') { n * 255.0 / 100.0 } else { n }).round().clamp(0.0, 255.0) as u8)).collect();
        return <[u8; 3]>::try_from(c).ok().map(Some);
    }
    if let Some(&(_, c)) = named.iter().find(|(n, _)| v.eq_ignore_ascii_case(n)) {
        return Some(Some(c));
    }
    let h = v.strip_prefix('#')?;
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(Some(match h.len() {
        6 => [(n >> 16) as u8, (n >> 8) as u8, n as u8],
        3 => [(n >> 8 & 15) as u8 * 17, (n >> 4 & 15) as u8 * 17, (n & 15) as u8 * 17],
        _ => return None,
    }))
}

type Mat = [f64; 6];

fn mul(m: Mat, n: Mat) -> Mat {
    [m[0] * n[0] + m[2] * n[1], m[1] * n[0] + m[3] * n[1], m[0] * n[2] + m[2] * n[3], m[1] * n[2] + m[3] * n[3], m[0] * n[4] + m[2] * n[5] + m[4], m[1] * n[4] + m[3] * n[5] + m[5]]
}

fn transform(v: &str) -> Mat {
    let mut m = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    for part in v.split(')') {
        let Some((name, args)) = part.split_once('(') else { continue };
        let a: Vec<f64> = tokens(args).iter().filter_map(|x| x.parse::<f64>().ok()).filter(|v| v.is_finite()).collect();
        let g = |i: usize, d: f64| a.get(i).copied().unwrap_or(d);
        let (sn, cs) = g(0, 0.0).to_radians().sin_cos();
        let n = match name.trim() {
            "matrix" if a.len() == 6 => [a[0], a[1], a[2], a[3], a[4], a[5]],
            "translate" => [1.0, 0.0, 0.0, 1.0, g(0, 0.0), g(1, 0.0)],
            "scale" => [g(0, 1.0), 0.0, 0.0, g(1, g(0, 1.0)), 0.0, 0.0],
            "rotate" => {
                let (x, y) = (g(1, 0.0), g(2, 0.0));
                mul(mul([1.0, 0.0, 0.0, 1.0, x, y], [cs, sn, -sn, cs, 0.0, 0.0]), [1.0, 0.0, 0.0, 1.0, -x, -y])
            }
            "skewX" => [1.0, 0.0, g(0, 0.0).to_radians().tan(), 1.0, 0.0, 0.0],
            "skewY" => [1.0, g(0, 0.0).to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            _ => continue,
        };
        m = mul(m, n);
    }
    m
}

// an element as path data
fn outline(name: &str, tag: &str, vp: Pt) -> Option<String> {
    let n = |k: &str| {
        let v = attr(tag, k)?.trim_end_matches("px");
        let pc = if matches!(k, "x" | "width" | "cx" | "rx" | "x1" | "x2") { vp.0 } else { vp.1 } / 100.0;
        v.strip_suffix('%').map_or(v.parse::<f64>().ok(), |p| p.parse::<f64>().ok().map(|p| p * pc))
    };
    let n = |k: &str| n(k).unwrap_or(0.0);
    Some(match name {
        "path" => attr(tag, "d")?.to_string(),
        "rect" => format!("M{} {}h{}v{}h{}Z", n("x"), n("y"), n("width"), n("height"), -n("width")),
        "circle" | "ellipse" => {
            let (rx, ry) = if name == "circle" { (n("r"), n("r")) } else { (n("rx"), n("ry")) };
            let (x, y) = (n("cx"), n("cy"));
            format!("M{} {y}A{rx} {ry} 0 1 0 {} {y}A{rx} {ry} 0 1 0 {} {y}Z", x - rx, x + rx, x - rx)
        }
        "line" => format!("M{} {}L{} {}", n("x1"), n("y1"), n("x2"), n("y2")),
        "polygon" | "polyline" => format!("M{}{}", attr(tag, "points")?, if name == "polygon" { "Z" } else { "" }),
        _ => return None,
    })
}

pub fn parse(s: &str) -> Result<(usize, usize, Vec<Shape>), String> {
    if s.rfind('<') > s.rfind('>') {
        return Err("svg: the file is cut off".into());
    }
    let root = s.split("<svg").nth(1).ok_or("svg: no <svg>")?;
    let root = root.split('>').next().unwrap_or("");
    let vb: Vec<f64> = match attr_raw(root, "viewBox") {
        Some(v) => tokens(v).iter().filter_map(|x| x.parse::<f64>().ok()).filter(|v| v.is_finite()).collect(),
        None => vec![0.0, 0.0, attr_raw(root, "width").and_then(|v| v.trim_end_matches("px").parse().ok()).unwrap_or(0.0), attr_raw(root, "height").and_then(|v| v.trim_end_matches("px").parse().ok()).unwrap_or(0.0)],
    };
    if vb.len() != 4 || vb[2] < 1.0 || vb[3] < 1.0 {
        return Err("svg: needs a viewBox or width and height".into());
    }
    // first stop colour of each gradient
    let mut grads = HashMap::new();
    let mut grad = None;
    for t in s.split('<').skip(1).map(|t| t.split('>').next().unwrap_or("")) {
        if t.starts_with("linearGradient") || t.starts_with("radialGradient") {
            grad = attr_raw(t, "id").map(str::to_string);
        } else if let (true, Some(id)) = (t.starts_with("stop"), &grad) {
            // a stop with no colour is black
            if let Some(c) = attr(t, "stop-color").map_or(Some(Some([0; 3])), |v| paint(v, &HashMap::new())).flatten() {
                grads.entry(id.clone()).or_insert(c);
            }
        }
    }
    let mut ids = HashMap::new();
    for (i, _) in s.match_indices('<') {
        if let Some(id) = attr_raw(s[i + 1..].split('>').next().unwrap_or(""), "id") {
            ids.insert(id.to_string(), element(s, i));
        }
    }
    let mut out = vec![];
    walk(s, ([1.0, 0.0, 0.0, 1.0, -vb[0], -vb[1]], None, None, true), &grads, &ids, (vb[2], vb[3]), &mut out, 0)?;
    Ok((vb[2].ceil() as usize, vb[3].ceil() as usize, out))
}

fn element(s: &str, i: usize) -> &str {
    let t = s[i + 1..].split('>').next().unwrap_or("");
    let name = t.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
    let end = |k: usize, u: &str| (k + u.len() + 2).min(s.len());
    if t.ends_with('/') || name.is_empty() {
        return &s[i..end(i, t)];
    }
    let mut depth = 0;
    for (k, _) in s[i + 1..].match_indices('<').map(|(k, c)| (k + i + 1, c)) {
        let u = s[k + 1..].split('>').next().unwrap_or("");
        if u.strip_prefix('/').map(str::trim) == Some(name) {
            if depth == 0 {
                return &s[i..end(k, u)];
            }
            depth -= 1;
        } else if u.split(|c: char| c.is_whitespace() || c == '/').next() == Some(name) && !u.ends_with('/') {
            depth += 1;
        }
    }
    &s[i..]
}

fn walk(s: &str, base: (Mat, Paint, Paint, bool), grads: &HashMap<String, Rgb>, ids: &HashMap<String, &str>, vp: Pt, out: &mut Vec<Shape>, depth: usize) -> Result<(), String> {
    let mut stack = vec![base];
    let mut skip = 0;
    for t in s.split('<').skip(1) {
        let t = t.split('>').next().unwrap_or("");
        let open = !t.ends_with('/');
        if let Some(n) = t.strip_prefix('/').map(str::trim) {
            if matches!(n, "defs" | "clipPath" | "mask" | "symbol" | "pattern" | "marker" | "linearGradient" | "radialGradient") {
                skip -= 1;
            } else if matches!(n, "g" | "svg" | "a") && stack.len() > 1 && skip == 0 {
                stack.pop();
            }
            continue;
        }
        let name = t.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        if matches!(name, "defs" | "clipPath" | "mask" | "symbol" | "pattern" | "marker" | "linearGradient" | "radialGradient") {
            skip += open as i32;
            continue;
        }
        if skip > 0 || name.starts_with(['?', '!']) {
            continue;
        }
        let (pm, pf, ps, pn) = stack[stack.len() - 1];
        let nz = attr(t, "fill-rule").map_or(pn, |v| v != "evenodd");
        let m = attr(t, "transform").map_or(pm, |v| mul(pm, transform(v)));
        let (fill, stroke) = (attr(t, "fill").and_then(|v| paint(v, grads)).or(pf), attr(t, "stroke").and_then(|v| paint(v, grads)).or(ps));
        if matches!(name, "g" | "svg" | "a") {
            if open && name != "svg" {
                stack.push((m, fill, stroke, nz));
            } else if open {
                (stack[0].1, stack[0].2, stack[0].3) = (fill, stroke, nz);
            }
            continue;
        }
        if name == "use" {
            let href = attr_raw(t, "href").or_else(|| attr_raw(t, "xlink:href")).and_then(|h| h.strip_prefix('#'));
            if let (Some(src), true) = (href.and_then(|h| ids.get(h)), depth < 8) {
                let n = |k: &str| attr(t, k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                let src = match src.strip_prefix("<symbol") {
                    Some(r) => r.split_once('>').map_or("", |x| x.1).rsplit_once("</symbol").map_or("", |x| x.0),
                    None => src,
                };
                walk(src, (mul(m, [1.0, 0.0, 0.0, 1.0, n("x"), n("y")]), fill, stroke, nz), grads, ids, vp, out, depth + 1)?;
            }
            continue;
        }
        // our own background
        if attr_raw(t, "id") == Some("bg") {
            continue;
        }
        let Some(d) = outline(name, t, vp) else { continue };
        let (col, filled) = match (fill.unwrap_or(Some([0; 3])), stroke.flatten()) {
            (Some(c), _) => (c, true),
            (None, Some(c)) => (c, false),
            _ => continue,
        };
        let paths = path(&d, (0.0, 0.0))?.into_iter().map(|(l, c)| (l.into_iter().map(|p| (m[0] * p.0 + m[2] * p.1 + m[4], m[1] * p.0 + m[3] * p.1 + m[5])).collect::<Vec<Pt>>(), c)).filter(|(l, _)| l.iter().any(|p| *p != l[0])).collect::<Vec<_>>();
        if !paths.is_empty() {
            out.push(Shape { col, fill: filled, nz, paths });
        }
    }
    Ok(())
}

fn tokens(d: &str) -> Vec<String> {
    let mut toks = vec![];
    let mut num = String::new();
    for ch in d.chars() {
        let exp = |c: char| c == 'e' || c == 'E';
        let cut = ch.is_ascii_alphabetic() && !exp(ch) || ch == '-' && !num.ends_with(exp) || ch == '.' && num.contains('.') || ch == ' ' || ch == ',' || ch.is_whitespace();
        if cut && !num.is_empty() {
            toks.push(std::mem::take(&mut num));
        }
        if ch.is_ascii_alphabetic() && !exp(ch) {
            toks.push(ch.to_string());
        } else if !(ch == ' ' || ch == ',' || ch.is_whitespace()) {
            num.push(ch);
        }
    }
    if !num.is_empty() {
        toks.push(num);
    }
    toks
}

fn path(d: &str, o: Pt) -> Result<Vec<(Vec<Pt>, bool)>, String> {
    let mut t = tokens(d);
    t.reverse();
    let bad = || format!("svg: bad path near {d:.40}");
    let num = |t: &mut Vec<String>| t.pop().and_then(|x| x.parse::<f64>().ok()).filter(|v| v.is_finite()).ok_or_else(bad);
    let flag = |t: &mut Vec<String>| {
        let x = t.pop().ok_or_else(bad)?;
        if x.len() > 1 {
            t.push(x[1..].to_string());
        }
        Ok::<bool, String>(x.starts_with('1'))
    };
    let (mut out, mut cur, mut p, mut start, mut cmd, mut ctl) = (vec![], vec![], (0.0, 0.0), (0.0, 0.0), 'M', None::<(char, Pt)>);
    while let Some(x) = t.last() {
        if let Some(c) = x.chars().next().filter(|c| c.is_ascii_alphabetic()) {
            cmd = c;
            t.pop();
            if c == 'Z' || c == 'z' {
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), true));
                }
                p = start;
                continue;
            }
        }
        let b = if cmd.is_ascii_lowercase() { p } else { (0.0, 0.0) };
        let pt = |t: &mut Vec<String>| Ok::<Pt, String>((b.0 + num(t)?, b.1 + num(t)?));
        let u = cmd.to_ascii_uppercase();
        // reflect the last control point for S and T
        let refl = |k: char| match ctl {
            Some((c, q)) if c == k => (2.0 * p.0 - q.0, 2.0 * p.1 - q.1),
            _ => p,
        };
        let mut pts = vec![];
        let end = match u {
            'M' | 'L' => pt(&mut t)?,
            'H' => (b.0 + num(&mut t)?, p.1),
            'V' => (p.0, b.1 + num(&mut t)?),
            'C' | 'S' => {
                let c1 = if u == 'C' { pt(&mut t)? } else { refl('C') };
                let (c2, e) = (pt(&mut t)?, pt(&mut t)?);
                for i in 1..8 {
                    let s = i as f64 / 8.0;
                    let k = [(1.0 - s).powi(3), 3.0 * s * (1.0 - s).powi(2), 3.0 * s * s * (1.0 - s), s.powi(3)];
                    pts.push((k[0] * p.0 + k[1] * c1.0 + k[2] * c2.0 + k[3] * e.0, k[0] * p.1 + k[1] * c1.1 + k[2] * c2.1 + k[3] * e.1));
                }
                ctl = Some(('C', c2));
                e
            }
            'Q' | 'T' => {
                let c = if u == 'Q' { pt(&mut t)? } else { refl('Q') };
                let e = pt(&mut t)?;
                for i in 1..8 {
                    let s = i as f64 / 8.0;
                    let k = [(1.0 - s) * (1.0 - s), 2.0 * s * (1.0 - s), s * s];
                    pts.push((k[0] * p.0 + k[1] * c.0 + k[2] * e.0, k[0] * p.1 + k[1] * c.1 + k[2] * e.1));
                }
                ctl = Some(('Q', c));
                e
            }
            'A' => {
                let (rx, ry, rot) = (num(&mut t)?.abs(), num(&mut t)?.abs(), num(&mut t)?.to_radians());
                let (large, sweep) = (flag(&mut t)?, flag(&mut t)?);
                let e = pt(&mut t)?;
                pts = arc(p, e, rx, ry, rot, large, sweep);
                pts.pop();
                e
            }
            c => return Err(format!("svg: unknown path command {c}")),
        };
        if !matches!(u, 'C' | 'S' | 'Q' | 'T') {
            ctl = None;
        }
        if u == 'M' {
            if !cur.is_empty() {
                out.push((std::mem::take(&mut cur), false));
            }
            start = end;
            cmd = if cmd == 'm' { 'l' } else { 'L' };
        }
        cur.extend(pts.into_iter().chain([end]).map(|q| (q.0 - o.0, q.1 - o.1)));
        p = end;
    }
    if !cur.is_empty() {
        out.push((cur, false));
    }
    Ok(out)
}

fn arc(a: Pt, b: Pt, mut rx: f64, mut ry: f64, rot: f64, large: bool, sweep: bool) -> Vec<Pt> {
    if rx == 0.0 || ry == 0.0 || a == b {
        return vec![b];
    }
    let (sn, cs) = rot.sin_cos();
    let (dx, dy) = ((a.0 - b.0) / 2.0, (a.1 - b.1) / 2.0);
    let (x1, y1) = (cs * dx + sn * dy, -sn * dx + cs * dy);
    let l = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if l > 1.0 {
        (rx, ry) = (rx * l.sqrt(), ry * l.sqrt());
    }
    let n = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let co = (n / (rx * rx * y1 * y1 + ry * ry * x1 * x1)).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cx1, cy1) = (co * rx * y1 / ry, -co * ry * x1 / rx);
    let (cx, cy) = (cs * cx1 - sn * cy1 + (a.0 + b.0) / 2.0, sn * cx1 + cs * cy1 + (a.1 + b.1) / 2.0);
    let ang = |u: Pt, v: Pt| (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1);
    let (u, v) = (((x1 - cx1) / rx, (y1 - cy1) / ry), ((-x1 - cx1) / rx, (-y1 - cy1) / ry));
    let t1 = ang((1.0, 0.0), u);
    let mut dt = ang(u, v);
    if !sweep && dt > 0.0 {
        dt -= std::f64::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f64::consts::TAU;
    }
    let k = (dt.abs() / (std::f64::consts::PI / 16.0)).ceil().max(1.0) as usize;
    let mut out: Vec<Pt> = (1..k)
        .map(|i| {
            let t = t1 + dt * i as f64 / k as f64;
            (cx + rx * cs * t.cos() - ry * sn * t.sin(), cy + rx * sn * t.cos() + ry * cs * t.sin())
        })
        .collect();
    out.push(b);
    out
}

pub fn smooth(shapes: &mut [Shape], w: usize, h: usize) {
    let key = |p: Pt| ((p.0 * 1024.0).round() as i64, (p.1 * 1024.0).round() as i64);
    let mut ix: HashMap<(i64, i64), u32> = HashMap::new();
    let mut pos: Vec<Pt> = vec![];
    let mut ks: Vec<Vec<(Vec<u32>, bool)>> = vec![];
    for sh in shapes.iter() {
        let mut v = vec![];
        for (l, closed) in &sh.paths {
            let mut k = Vec::with_capacity(l.len());
            for &p in l {
                k.push(*ix.entry(key(p)).or_insert_with(|| {
                    pos.push(p);
                    pos.len() as u32 - 1
                }));
            }
            v.push((k, *closed));
        }
        ks.push(v);
    }
    let (w, h) = (w as f64, h as f64);
    relax(&ks, &mut pos, w, h);
    // one shared midpoint per edge
    let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
    for (l, closed) in ks.iter_mut().flatten() {
        let n = l.len();
        let mut v = Vec::with_capacity(2 * n);
        for i in 0..n {
            v.push(l[i]);
            if *closed || i + 1 < n {
                let (a, b) = (l[i], l[(i + 1) % n]);
                v.push(*mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    let (p, q) = (pos[a as usize], pos[b as usize]);
                    pos.push(((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0));
                    pos.len() as u32 - 1
                }));
            }
        }
        *l = v;
    }
    relax(&ks, &mut pos, w, h);
    let nb = graph(&ks, pos.len());
    let keep = thin(&nb, &pos, 0.3);
    for (sh, k) in shapes.iter_mut().zip(&ks) {
        sh.paths = k
            .iter()
            .map(|(l, c)| {
                let mut v = vec![];
                for &i in l.iter().filter(|&&i| keep[i as usize]) {
                    let p = pos[i as usize];
                    v.push(p);
                    // image corners are hard too
                    if nb[i as usize].len() != 2 || (p.0 <= 0.0 || p.0 >= w) && (p.1 <= 0.0 || p.1 >= h) {
                        v.push(p);
                    }
                }
                (v, *c)
            })
            .collect();
    }
}

fn graph(ks: &[Vec<(Vec<u32>, bool)>], n: usize) -> Vec<Vec<u32>> {
    let mut nb: Vec<Vec<u32>> = vec![vec![]; n];
    for (l, closed) in ks.iter().flatten() {
        let n = l.len();
        for i in 0..n {
            if *closed || i + 1 < n {
                let (a, b) = (l[i], l[(i + 1) % n]);
                if a != b && !nb[a as usize].contains(&b) {
                    nb[a as usize].push(b);
                    nb[b as usize].push(a);
                }
            }
        }
    }
    nb
}

fn thin(nb: &[Vec<u32>], pos: &[Pt], tol: f64) -> Vec<bool> {
    let mut keep: Vec<bool> = nb.iter().map(|n| n.len() != 2).collect();
    let mut seen = vec![false; nb.len()];
    let dp = |c: &[u32], keep: &mut Vec<bool>| {
        let mut st = vec![(0, c.len() - 1)];
        while let Some((i, j)) = st.pop() {
            let (a, b) = (pos[c[i] as usize], pos[c[j] as usize]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l = dx.hypot(dy);
            let d = |p: Pt| if l > 0.0 { ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / l } else { (p.0 - a.0).hypot(p.1 - a.1) };
            if let Some((k, dk)) = (i + 1..j).map(|k| (k, d(pos[c[k] as usize]))).max_by(|x, y| x.1.total_cmp(&y.1)) {
                if dk > tol {
                    keep[c[k] as usize] = true;
                    st.extend([(i, k), (k, j)]);
                }
            }
        }
    };
    let ends: Vec<usize> = (0..nb.len()).filter(|&v| keep[v]).collect();
    let loops: Vec<usize> = (0..nb.len()).collect();
    for (pass, list) in [ends, loops].into_iter().enumerate() {
        for s in list {
            if nb[s].is_empty() || pass == 1 && seen[s] {
                continue;
            }
            keep[s] = true;
            seen[s] = true;
            for &u in &nb[s] {
                if seen[u as usize] && !keep[u as usize] {
                    continue;
                }
                let (mut c, mut prev, mut cur) = (vec![s as u32, u], s as u32, u);
                while !keep[cur as usize] {
                    seen[cur as usize] = true;
                    let Some(&nx) = nb[cur as usize].iter().find(|&&x| x != prev) else { break };
                    (prev, cur) = (cur, nx);
                    c.push(cur);
                }
                dp(&c, &mut keep);
            }
        }
    }
    keep
}

fn relax(ks: &[Vec<(Vec<u32>, bool)>], pos: &mut [Pt], w: f64, h: f64) {
    let nb = graph(ks, pos.len());
    let mut next = pos.to_vec();
    for k in [0.5, -0.53].repeat(4) {
        for (v, ns) in nb.iter().enumerate() {
            if ns.len() < 2 {
                continue;
            }
            let p = pos[v];
            let m = ns.iter().fold((0.0, 0.0), |s, &q| (s.0 + pos[q as usize].0, s.1 + pos[q as usize].1));
            let (mx, my) = (m.0 / ns.len() as f64, m.1 / ns.len() as f64);
            let fx = p.0 <= 0.0 || p.0 >= w;
            let fy = p.1 <= 0.0 || p.1 >= h;
            next[v] = (if fx { p.0 } else { p.0 + k * (mx - p.0) }, if fy { p.1 } else { p.1 + k * (my - p.1) });
        }
        pos.copy_from_slice(&next);
    }
}

fn edge_loops(ps: &[usize], id: &[u32], c: u32, w: usize, h: usize) -> Vec<Vec<(i32, i32)>> {
    let inside = |x: i32, y: i32| x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && id[y as usize * w + x as usize] == c;
    let mut out_e: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    for &i in ps {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        for (nx, ny, a, b) in [
            (x, y - 1, (x, y), (x + 1, y)),
            (x + 1, y, (x + 1, y), (x + 1, y + 1)),
            (x, y + 1, (x + 1, y + 1), (x, y + 1)),
            (x - 1, y, (x, y + 1), (x, y)),
        ] {
            if !inside(nx, ny) {
                out_e.entry(a).or_default().push(b);
            }
        }
    }
    let mut starts: Vec<_> = out_e.keys().copied().collect();
    starts.sort();
    let mut loops = vec![];
    for s in starts {
        while let Some(first) = out_e.get_mut(&s).and_then(|v| v.pop()) {
            let mut l = vec![s];
            let (mut prev, mut cur) = (s, first);
            while cur != s {
                l.push(cur);
                let d = (cur.0 - prev.0, cur.1 - prev.1);
                let r = (cur.0 - d.1, cur.1 + d.0);
                let v = out_e.get_mut(&cur).unwrap();
                let k = v.iter().position(|&e| e == r).unwrap_or(0);
                prev = cur;
                cur = v.swap_remove(k);
            }
            loops.push(l);
        }
    }
    loops
}

fn dist(a: Pt, b: Pt) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

pub fn perim(l: &[Pt]) -> f64 {
    (0..l.len()).map(|i| dist(l[i], l[(i + 1) % l.len()])).sum()
}

pub fn resample(l: &[Pt], m: usize) -> Vec<Pt> {
    let n = l.len();
    let seg: Vec<f64> = (0..n).map(|i| dist(l[i], l[(i + 1) % n])).collect();
    let tot: f64 = seg.iter().sum();
    let (mut i, mut acc) = (0, 0.0);
    let mut out = Vec::with_capacity(m);
    for k in 0..m {
        let t = tot * k as f64 / m as f64;
        while i + 1 < n && acc + seg[i] < t {
            acc += seg[i];
            i += 1;
        }
        let f = if seg[i] > 0.0 { (t - acc) / seg[i] } else { 0.0 };
        let (a, b) = (l[i], l[(i + 1) % n]);
        out.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(l: &[Pt]) -> f64 {
        (0..l.len())
            .map(|i| {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum::<f64>()
            / 2.0
    }

    fn square() -> Quant {
        let lab = (0..400)
            .map(|i| {
                let (x, y) = (i % 20, i / 20);
                u8::from((5..15).contains(&x) && (5..15).contains(&y))
            })
            .collect();
        Quant { w: 20, h: 20, pal: vec![[0; 3], [255; 3]], lab }
    }

    fn shapes(q: &Quant) -> Vec<Shape> {
        let px: Vec<Rgb> = q.lab.iter().map(|&l| q.pal[l as usize]).collect();
        let (w, h, mut s) = parse(&vectorize(q, &px)).unwrap();
        smooth(&mut s, w, h);
        s
    }

    #[test]
    fn square_and_hole() {
        let rs = shapes(&square());
        assert_eq!(rs.len(), 2);
        assert_eq!(rs[0].col, [0; 3]);
        let mut a: Vec<f64> = rs[0].paths.iter().map(|l| area(&l.0)).collect();
        a.sort_by(f64::total_cmp);
        assert!((a[0] + 100.0).abs() < 4.0 && (a[1] - 400.0).abs() < 1e-9, "{a:?}");
        assert!((area(&rs[1].paths[0].0) - 100.0).abs() < 4.0);
    }

    #[test]
    fn own_average_colour() {
        let q = Quant { w: 4, h: 2, pal: vec![[0; 3]], lab: vec![0; 8] };
        let px = [[10, 20, 30], [30, 40, 50]].repeat(4);
        let (_, _, s) = parse(&vectorize(&q, &px)).unwrap();
        assert_eq!(s[0].col, [20, 30, 40]);
    }

    #[test]
    fn tiny_kept() {
        let mut q = square();
        q.lab = vec![0; 400];
        q.lab[0] = 1;
        assert_eq!(shapes(&q).len(), 2);
    }

    #[test]
    fn svg_round_trip() {
        let f = vec![Shape { nz: false, col: [1, 2, 3], fill: true, paths: vec![(vec![(0.0, 0.0), (2.5, 0.0), (2.5, 1.0)], true)] }];
        assert_eq!(parse(&svg(4, 3, Some([0; 3]), &f, "", 1.0, false)).unwrap(), (4, 3, f));
        let l = vec![Shape { nz: false, col: [9, 9, 9], fill: false, paths: vec![(vec![(1.0, 1.0), (3.0, 2.0)], false)] }];
        assert_eq!(parse(&svg(4, 3, None, &l, "", 1.0, false)).unwrap(), (4, 3, l));
    }

    #[test]
    fn real_world_svg() {
        let s = r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="50">
          <defs><linearGradient id="g"><stop offset="0"/></linearGradient><path id="hid" d="M0 0L9 9"/></defs>
          <g transform="translate(10,5)" style="fill:#ff0000"><rect x="0" y="0" width="10" height="4"/>
            <g transform="scale(2)"><circle cx="5" cy="5" r="1" fill="blue"/></g></g>
          <polygon points="0,40 5,45 0,50" fill="url(#g)"/><path d="M0 0L5 5" fill="none" stroke="rgb(0,255,0)"/></svg>"##;
        let (w, h, sh) = parse(s).unwrap();
        assert_eq!((w, h, sh.len()), (100, 50, 4));
        assert_eq!((sh[3].col, sh[3].fill), ([0, 255, 0], false));
        assert_eq!((sh[0].col, sh[0].paths[0].0[2]), ([255, 0, 0], (20.0, 9.0)));
        let xs: Vec<f64> = sh[1].paths[0].0.iter().map(|p| p.0).collect();
        assert_eq!(sh[1].col, [0, 0, 255]);
        assert!((xs.iter().cloned().fold(f64::MAX, f64::min) - 18.0).abs() < 1e-6 && (xs.iter().cloned().fold(0.0, f64::max) - 22.0).abs() < 1e-6);
        assert_eq!(sh[2].col, [0; 3]);
        let g = r##"<svg viewBox="0 0 9 9"><linearGradient id="a"><stop stop-color="#123456"/></linearGradient><rect width="4" height="4" fill="url(#a)"/></svg>"##;
        assert_eq!(parse(g).unwrap().2[0].col, [0x12, 0x34, 0x56]);
    }

    #[test]
    fn odd_numbers_and_colours() {
        let one = |d: &str| parse(&format!(r##"<svg viewBox="0 0 99 99"><path fill="#fff" d="{d}"/></svg>"##));
        assert_eq!(one("M1E1 2e0L3 4").unwrap().2[0].paths[0].0[0], (10.0, 2.0));
        assert!(one("M0 0Linf 4").is_err() && one("M0 0LNaN 4").is_err());
        assert_eq!(parse(r#"<svg viewBox="0 0 9 9"><rect width="10""#).err().as_deref(), Some("svg: the file is cut off"));
        assert_eq!(paint("rgb(100%, 50%, 0%)", &HashMap::new()), Some(Some([255, 128, 0])));
        let g = r##"<svg viewBox="0 0 9 9"><linearGradient id="a"><stop offset="0"/></linearGradient><rect width="4" height="4" fill="url(#a)"/></svg>"##;
        assert_eq!(parse(g).unwrap().2[0].col, [0; 3]);
        let hm = HashMap::new();
        assert_eq!((paint("rgb(0)", &hm), paint("rgb(255 0 0)", &hm), paint("rgba(0,0,255,.5)", &hm)), (None, Some(Some([255, 0, 0])), Some(Some([0, 0, 255]))));
        let (w, _, sh) = parse(r##"<svg viewBox = "0 0 50 20"><rect id="bg" width="100%" height="100%"/><rect width = "50%" height="100%" fill="red"/></svg>"##).unwrap();
        assert_eq!((w, sh.len(), sh[0].paths[0].0[2]), (50, 1, (25.0, 20.0)));
        let (_, _, sh) = parse(r##"<svg viewBox="0 0 9 9"><path d="M0 0h1v1z"/><g fill-rule="evenodd"><path d="M0 0h1v1z"/></g></svg>"##).unwrap();
        assert_eq!((sh[0].nz, sh[1].nz), (true, false));
        let (_, _, back) = parse(&svg(9, 9, None, &sh, "", 0.5, false)).unwrap();
        assert_eq!((back[0].nz, back[1].nz), (true, false));
    }

    #[test]
    fn use_and_symbols() {
        let s = r##"<svg viewBox="0 0 99 99"><defs><rect id="r" width="2" height="2"/><symbol id="s"><circle cx="1" cy="1" r="1"/></symbol></defs>
          <use href="#r" x="10" y="20" fill="red"/><g transform="translate(5,0)"><use xlink:href="#s" x="40"/></g><use href="#r"/></svg>"##;
        let (_, _, sh) = parse(s).unwrap();
        assert_eq!(sh.len(), 3);
        assert_eq!((sh[0].col, sh[0].paths[0].0[0]), ([255, 0, 0], (10.0, 20.0)));
        let x = sh[1].paths[0].0.iter().map(|p| p.0).fold(f64::MAX, f64::min);
        assert!((x - 45.0).abs() < 1e-9, "{x}");
        assert_eq!((sh[2].col, sh[2].paths[0].0[0]), ([0; 3], (0.0, 0.0)));
    }

    #[test]
    fn path_commands() {
        let (_, _, s) = parse(r##"<svg viewBox="0 0 9 9"><path fill="#fff" d="M1 1h2v2H1z m4 0 l1-1"/></svg>"##).unwrap();
        assert_eq!(s[0].paths, vec![(vec![(1.0, 1.0), (3.0, 1.0), (3.0, 3.0), (1.0, 3.0)], true), (vec![(5.0, 1.0), (6.0, 0.0)], false)]);
        assert!(parse(r##"<svg viewBox="0 0 9 9"><path fill="#fff" d="M0 0X1 1"/></svg>"##).is_err());
    }

    #[test]
    fn curves_flatten() {
        let one = |d: &str| parse(&format!(r##"<svg viewBox="0 0 99 99"><path fill="#fff" d="{d}"/></svg>"##)).unwrap().2[0].paths[0].0.clone();
        let c = one("M0 0C0 10 10 10 10 0");
        assert_eq!((c.len(), c[8]), (9, (10.0, 0.0)));
        assert!((c[4].1 - 7.5).abs() < 1e-9);
        assert_eq!(one("M0 0C0 10 10 10 10 0S20-10 20 0").len(), 17);
        assert_eq!(*one("m1 1q1 1 2 0t2 0").last().unwrap(), (5.0, 1.0));
        let a = one("M0 0A5 5 0 0 1 10 0");
        assert!(a.iter().any(|p| (p.0 - 5.0).abs() < 1e-6 && (p.1 + 5.0).abs() < 1e-6), "{a:?}");
        assert_eq!(*a.last().unwrap(), (10.0, 0.0));
        // packed arc flags and ".5.5"
        assert_eq!(*one("M0 0a5 5 0 0110 0").last().unwrap(), (10.0, 0.0));
        assert_eq!(one("M.5.5L1 1")[0], (0.5, 0.5));
    }

    fn inside(ls: &[(Vec<Pt>, bool)], p: Pt) -> bool {
        let mut n = false;
        for (l, _) in ls {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                    n = !n;
                }
            }
        }
        n
    }

    #[test]
    fn shapes_tile() {
        let mut r = 7u32;
        let lab = (0..30 * 20)
            .map(|_| {
                r = r.wrapping_mul(1103515245).wrapping_add(12345);
                (r >> 16) as u8 % 3
            })
            .collect();
        let rs = shapes(&Quant { w: 30, h: 20, pal: vec![[0; 3], [1; 3], [2; 3]], lab });
        for i in 0..30 * 20 * 9 {
            let p = ((i % 90) as f64 / 3.0 + 0.17, (i / 90) as f64 / 3.0 + 0.11);
            let n = rs.iter().filter(|g| inside(&g.paths, p)).count();
            assert_eq!(n, 1, "{p:?}");
        }
    }

    #[test]
    fn diagonal_touch() {
        let mut q = square();
        q.lab = vec![0; 400];
        for (x, y) in [(4, 4), (5, 4), (4, 5), (5, 5), (6, 6), (7, 6), (6, 7), (7, 7)] {
            q.lab[y * 20 + x] = 1;
        }
        let ones: Vec<_> = shapes(&q).into_iter().filter(|r| r.col == [255; 3]).collect();
        assert_eq!(ones.len(), 2);
        assert!(ones.iter().all(|r| r.paths.len() == 1 && (area(&r.paths[0].0) - 4.0).abs() < 1.0));
    }
}
