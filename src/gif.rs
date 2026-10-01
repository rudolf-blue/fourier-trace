use crate::Rgb;
use std::io::{self, Write};

pub struct Gif<W: Write> {
    w: W,
    width: u16,
    height: u16,
    bits: u8,
    dict: Dict,
}

// palette index bits for n colours
pub fn bits(n: usize) -> u8 {
    n.max(2).next_power_of_two().trailing_zeros() as u8
}

impl<W: Write> Gif<W> {
    pub fn new(mut w: W, width: u16, height: u16, pal: &[Rgb]) -> io::Result<Self> {
        let bits = bits(pal.len());
        w.write_all(b"GIF89a")?;
        w.write_all(&width.to_le_bytes())?;
        w.write_all(&height.to_le_bytes())?;
        w.write_all(&[0x80 | (bits - 1) << 4 | (bits - 1), 0, 0])?;
        for i in 0..1usize << bits {
            w.write_all(pal.get(i).unwrap_or(&[0, 0, 0]))?;
        }
        w.write_all(&[0x21, 0xFF, 11])?;
        w.write_all(b"NETSCAPE2.0")?;
        w.write_all(&[3, 1, 0, 0, 0])?;
        Ok(Gif { w, width, height, bits, dict: Dict::new() })
    }

    pub fn frame(&mut self, px: &[u8], delay: u16) -> io::Result<()> {
        let b = image(px, delay, [0, 0, self.width, self.height], None, self.bits, &mut self.dict);
        self.raw(&b)
    }

    pub fn raw(&mut self, b: &[u8]) -> io::Result<()> {
        self.w.write_all(b)
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.w.write_all(&[0x3B])?;
        self.w.flush()
    }
}

pub fn image(px: &[u8], delay: u16, r: [u16; 4], trans: Option<u8>, bits: u8, dict: &mut Dict) -> Vec<u8> {
    let d = delay.to_le_bytes();
    let flags = if trans.is_some() { 5 } else { 4 };
    let mut o = vec![0x21, 0xF9, 4, flags, d[0], d[1], trans.unwrap_or(0), 0, 0x2C];
    for v in r {
        o.extend(v.to_le_bytes());
    }
    let min = bits.max(2);
    o.extend([0, min]);
    for c in lzw(px, min, dict).chunks(255) {
        o.push(c.len() as u8);
        o.extend(c);
    }
    o.push(0);
    o
}

// lsb-first bit packer
struct Bits {
    out: Vec<u8>,
    acc: u32,
    n: u32,
}

impl Bits {
    fn put(&mut self, c: u16, size: u32) {
        self.acc |= (c as u32) << self.n;
        self.n += size;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }
}

pub struct Dict {
    e: Vec<u32>,
    gen: u32,
}

impl Default for Dict {
    fn default() -> Self {
        Dict::new()
    }
}

impl Dict {
    pub fn new() -> Dict {
        Dict { e: vec![0; 4096 * 256], gen: 1 }
    }

    fn get(&self, i: usize) -> u16 {
        if self.e[i] >> 16 == self.gen { self.e[i] as u16 } else { 0 }
    }

    fn clear(&mut self) {
        self.gen += 1;
        if self.gen == 1 << 16 {
            self.e.fill(0);
            self.gen = 1;
        }
    }
}

fn lzw(px: &[u8], min: u8, dict: &mut Dict) -> Vec<u8> {
    let clear = 1u16 << min;
    if px.is_empty() {
        let mut b = Bits { out: vec![], acc: 0, n: 0 };
        b.put(clear, min as u32 + 1);
        b.put(clear + 1, min as u32 + 1);
        if b.n > 0 {
            b.out.push(b.acc as u8);
        }
        return b.out;
    }
    let mut b = Bits { out: vec![], acc: 0, n: 0 };
    dict.clear();
    let (mut size, mut next) = (min as u32 + 1, clear + 2);
    b.put(clear, size);
    let mut cur = px[0] as u16;
    for &p in &px[1..] {
        let k = cur as usize * 256 + p as usize;
        let c = dict.get(k);
        if c != 0 {
            cur = c;
            continue;
        }
        b.put(cur, size);
        if next == 4096 {
            b.put(clear, size);
            dict.clear();
            size = min as u32 + 1;
            next = clear + 2;
        } else {
            dict.e[k] = dict.gen << 16 | next as u32;
            if next == 1 << size {
                size += 1;
            }
            next += 1;
        }
        cur = p as u16;
    }
    b.put(cur, size);
    b.put(clear + 1, size);
    if b.n > 0 {
        b.out.push(b.acc as u8);
    }
    b.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut r = 12345u32;
        let px: Vec<u8> = (0..200 * 150)
            .map(|_| {
                r ^= r << 13;
                r ^= r >> 17;
                r ^= r << 5;
                (r % 13) as u8
            })
            .collect();
        let flat = vec![3u8; 200 * 150];
        let pal: Vec<Rgb> = (0..13u8).map(|i| [i * 10, 0, 255 - i * 10]).collect();
        let mut buf = vec![];
        let mut g = Gif::new(&mut buf, 200, 150, &pal).unwrap();
        g.frame(&px, 4).unwrap();
        g.frame(&flat, 4).unwrap();
        g.finish().unwrap();
        let mut o = ::gif::DecodeOptions::new();
        o.set_color_output(::gif::ColorOutput::Indexed);
        let mut d = o.read_info(&buf[..]).unwrap();
        assert_eq!(&d.global_palette().unwrap()[..6], &[0, 0, 255, 10, 0, 245]);
        assert_eq!(d.read_next_frame().unwrap().unwrap().buffer.to_vec(), px);
        assert_eq!(d.read_next_frame().unwrap().unwrap().buffer.to_vec(), flat);
        assert!(d.read_next_frame().unwrap().is_none());
    }

    #[test]
    fn two_color() {
        let px: Vec<u8> = (0..64).map(|i| (i % 2) as u8).collect();
        let mut buf = vec![];
        let mut g = Gif::new(&mut buf, 8, 8, &[[0; 3], [255; 3]]).unwrap();
        g.frame(&px, 10).unwrap();
        g.finish().unwrap();
        let mut o = ::gif::DecodeOptions::new();
        o.set_color_output(::gif::ColorOutput::Indexed);
        let mut d = o.read_info(&buf[..]).unwrap();
        assert_eq!(d.read_next_frame().unwrap().unwrap().buffer.to_vec(), px);
    }
}
