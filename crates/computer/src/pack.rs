//! string.pack / string.unpack / string.packsize（Lua 5.3 的格式；Cobalt 有，官方 5.2 没有）。

enum Opt {
    Int { size: usize, signed: bool },
    Float(usize),
    Fixed(usize),
    Str(usize),
    Zstr,
    Pad,
    PadAlign,
    Nop,
}

struct Fmt<'a> {
    s: &'a [u8],
    i: usize,
    little: bool,
    maxalign: usize,
}

impl<'a> Fmt<'a> {
    fn num(&mut self, def: usize) -> usize {
        if self.i < self.s.len() && self.s[self.i].is_ascii_digit() {
            let mut n = 0usize;
            while self.i < self.s.len() && self.s[self.i].is_ascii_digit() && n < 100_000_000 {
                n = n * 10 + (self.s[self.i] - b'0') as usize;
                self.i += 1;
            }
            n
        } else {
            def
        }
    }

    fn lim(&mut self, def: usize) -> Result<usize, String> {
        let n = self.num(def);
        if !(1..=16).contains(&n) {
            return Err(format!("integral size ({n}) out of limits [1,16]"));
        }
        Ok(n)
    }

    /// 下一个选项和它的大小。
    fn next(&mut self) -> Result<Option<(Opt, usize)>, String> {
        let Some(&c) = self.s.get(self.i) else { return Ok(None) };
        self.i += 1;
        Ok(Some(match c {
            b'b' => (Opt::Int { size: 1, signed: true }, 1),
            b'B' => (Opt::Int { size: 1, signed: false }, 1),
            b'h' => (Opt::Int { size: 2, signed: true }, 2),
            b'H' => (Opt::Int { size: 2, signed: false }, 2),
            b'l' | b'j' => (Opt::Int { size: 8, signed: true }, 8),
            b'L' | b'J' | b'T' => (Opt::Int { size: 8, signed: false }, 8),
            b'f' => (Opt::Float(4), 4),
            b'd' | b'n' => (Opt::Float(8), 8),
            b'i' => {
                let n = self.lim(4)?;
                (Opt::Int { size: n, signed: true }, n)
            }
            b'I' => {
                let n = self.lim(4)?;
                (Opt::Int { size: n, signed: false }, n)
            }
            b's' => {
                let n = self.lim(8)?;
                (Opt::Str(n), n)
            }
            b'c' => {
                let had = self.s.get(self.i).is_some_and(|c| c.is_ascii_digit());
                let n = self.num(0);
                if !had {
                    return Err("missing size for format option 'c'".into());
                }
                (Opt::Fixed(n), n)
            }
            b'z' => (Opt::Zstr, 0),
            b'x' => (Opt::Pad, 1),
            b'X' => (Opt::PadAlign, 0),
            b' ' => (Opt::Nop, 0),
            b'<' | b'=' => {
                self.little = true;
                (Opt::Nop, 0)
            }
            b'>' => {
                self.little = false;
                (Opt::Nop, 0)
            }
            b'!' => {
                self.maxalign = self.lim(8)?;
                (Opt::Nop, 0)
            }
            c => return Err(format!("invalid format option '{}'", c as char)),
        }))
    }

    /// 选项前面要补几个字节（对齐）。
    fn align(&mut self, opt: &Opt, size: usize, total: usize) -> Result<usize, String> {
        let mut a = size;
        if let Opt::PadAlign = opt {
            let save = self.i;
            match self.next()? {
                Some((Opt::Int { size, .. }, _)) | Some((Opt::Float(size), _)) => a = size,
                Some((Opt::Str(n), _)) => a = n,
                _ => return Err("invalid next option for option 'X'".into()),
            }
            self.i = save + 1;
            if a == 0 {
                return Err("invalid next option for option 'X'".into());
            }
        } else if !matches!(opt, Opt::Int { .. } | Opt::Float(_)) {
            return Ok(0);
        }
        let a = a.min(self.maxalign);
        if a <= 1 {
            return Ok(0);
        }
        if a & (a - 1) != 0 {
            return Err("format asks for alignment not power of 2".into());
        }
        Ok((a - (total & (a - 1))) & (a - 1))
    }
}

fn int_bytes(v: i128, size: usize, little: bool) -> Vec<u8> {
    let mut b: Vec<u8> = (0..size).map(|i| if i < 16 { (v >> (8 * i)) as u8 } else if v < 0 { 0xff } else { 0 }).collect();
    if !little {
        b.reverse();
    }
    b
}

/// 打包；值是数字（f64）或字符串。
pub enum Arg<'a> {
    Num(f64),
    Str(&'a [u8]),
    Other(&'static str),
}

pub fn pack(fmt: &[u8], args: &[Arg]) -> Result<Vec<u8>, String> {
    let mut f = Fmt { s: fmt, i: 0, little: true, maxalign: 1 };
    let mut out = Vec::new();
    let mut ai = 0;
    let bad = |ai: usize, exp: &str, got: &str| format!("bad argument #{} to 'pack' ({exp} expected, got {got})", ai + 2);
    while let Some((opt, size)) = f.next()? {
        let pad = f.align(&opt, size, out.len())?;
        out.extend(std::iter::repeat_n(0u8, pad));
        match opt {
            Opt::Int { size, signed } => {
                let v = match args.get(ai) {
                    Some(Arg::Num(x)) => *x,
                    Some(Arg::Str(s)) => std::str::from_utf8(s).ok().and_then(|s| s.trim().parse::<f64>().ok()).ok_or_else(|| bad(ai, "number", "string"))?,
                    Some(Arg::Other(t)) => return Err(bad(ai, "number", t)),
                    None => return Err(bad(ai, "number", "no value")),
                };
                if v.fract() != 0.0 || !v.is_finite() {
                    return Err(format!("bad argument #{} to 'pack' (number has no integer representation)", ai + 2));
                }
                let v = v as i128;
                if size < 8 {
                    let lim = 1i128 << (size * 8 - 1);
                    let ok = if signed { -lim <= v && v < lim } else { -lim <= v && v < lim * 2 };
                    if !ok {
                        return Err(format!("bad argument #{} to 'pack' ({} overflow)", ai + 2, if signed { "integer" } else { "unsigned" }));
                    }
                }
                out.extend(int_bytes(v, size, f.little));
                ai += 1;
            }
            Opt::Float(size) => {
                let v = match args.get(ai) {
                    Some(Arg::Num(x)) => *x,
                    Some(Arg::Other(t)) => return Err(bad(ai, "number", t)),
                    Some(Arg::Str(_)) => return Err(bad(ai, "number", "string")),
                    None => return Err(bad(ai, "number", "no value")),
                };
                let mut b = if size == 4 { (v as f32).to_le_bytes().to_vec() } else { v.to_le_bytes().to_vec() };
                if !f.little {
                    b.reverse();
                }
                out.extend(b);
                ai += 1;
            }
            Opt::Fixed(n) => {
                let s = match args.get(ai) {
                    Some(Arg::Str(s)) => *s,
                    Some(Arg::Other(t)) => return Err(bad(ai, "string", t)),
                    _ => return Err(bad(ai, "string", "no value")),
                };
                if s.len() > n {
                    return Err(format!("bad argument #{} to 'pack' (string longer than given size)", ai + 2));
                }
                out.extend_from_slice(s);
                out.extend(std::iter::repeat_n(0u8, n - s.len()));
                ai += 1;
            }
            Opt::Str(n) => {
                let s = match args.get(ai) {
                    Some(Arg::Str(s)) => *s,
                    Some(Arg::Other(t)) => return Err(bad(ai, "string", t)),
                    _ => return Err(bad(ai, "string", "no value")),
                };
                if n < 8 && s.len() as u128 >= 1u128 << (n * 8) {
                    return Err(format!("bad argument #{} to 'pack' (string length does not fit in given size)", ai + 2));
                }
                out.extend(int_bytes(s.len() as i128, n, f.little));
                out.extend_from_slice(s);
                ai += 1;
            }
            Opt::Zstr => {
                let s = match args.get(ai) {
                    Some(Arg::Str(s)) => *s,
                    Some(Arg::Other(t)) => return Err(bad(ai, "string", t)),
                    _ => return Err(bad(ai, "string", "no value")),
                };
                if s.contains(&0) {
                    return Err(format!("bad argument #{} to 'pack' (string contains zeros)", ai + 2));
                }
                out.extend_from_slice(s);
                out.push(0);
                ai += 1;
            }
            Opt::Pad => out.push(0),
            Opt::PadAlign | Opt::Nop => {}
        }
    }
    Ok(out)
}

pub fn packsize(fmt: &[u8]) -> Result<usize, String> {
    let mut f = Fmt { s: fmt, i: 0, little: true, maxalign: 1 };
    let mut total = 0usize;
    while let Some((opt, size)) = f.next()? {
        total += f.align(&opt, size, total)?;
        match opt {
            Opt::Str(_) | Opt::Zstr => return Err("bad argument #1 to 'packsize' (variable-length format)".into()),
            _ => total += size,
        }
    }
    Ok(total)
}

pub enum Got {
    Num(f64),
    Str(Vec<u8>),
}

/// 解包；返回值和下一个位置（1 起）。
pub fn unpack(fmt: &[u8], data: &[u8], init: i64) -> Result<(Vec<Got>, usize), String> {
    let mut f = Fmt { s: fmt, i: 0, little: true, maxalign: 1 };
    let len = data.len() as i64;
    let start = if init < 0 { (len + init).max(0) } else { (init - 1).max(0) };
    if start > len {
        return Err("bad argument #3 to 'unpack' (initial position out of string)".into());
    }
    let mut pos = start as usize;
    let mut out = Vec::new();
    let short = || "bad argument #2 to 'unpack' (data string too short)".to_string();
    while let Some((opt, size)) = f.next()? {
        let pad = f.align(&opt, size, pos)?;
        if pos + pad + size > data.len() && !matches!(opt, Opt::Nop | Opt::PadAlign) {
            return Err(short());
        }
        pos += pad;
        match opt {
            Opt::Int { size, signed } => {
                let mut b = data[pos..pos + size].to_vec();
                if !f.little {
                    b.reverse();
                }
                let mut v: i128 = 0;
                for (i, &x) in b.iter().enumerate().take(16) {
                    v |= (x as i128) << (8 * i);
                }
                if signed && size < 16 && b[size - 1] & 0x80 != 0 {
                    v -= 1i128 << (size * 8);
                }
                out.push(Got::Num(v as f64));
            }
            Opt::Float(size) => {
                let mut b = data[pos..pos + size].to_vec();
                if !f.little {
                    b.reverse();
                }
                out.push(Got::Num(if size == 4 { f32::from_le_bytes(b.try_into().unwrap()) as f64 } else { f64::from_le_bytes(b.try_into().unwrap()) }));
            }
            Opt::Fixed(n) => out.push(Got::Str(data[pos..pos + n].to_vec())),
            Opt::Str(n) => {
                let mut b = data[pos..pos + n].to_vec();
                if !f.little {
                    b.reverse();
                }
                let mut l: u128 = 0;
                for (i, &x) in b.iter().enumerate().take(16) {
                    l |= (x as u128) << (8 * i);
                }
                if pos as u128 + n as u128 + l > data.len() as u128 {
                    return Err(short());
                }
                let l = l as usize;
                out.push(Got::Str(data[pos + n..pos + n + l].to_vec()));
                pos += l;
            }
            Opt::Zstr => {
                let e = data[pos..].iter().position(|&c| c == 0).ok_or("bad argument #2 to 'unpack' (unfinished string for format 'z')")?;
                out.push(Got::Str(data[pos..pos + e].to_vec()));
                pos += e + 1;
            }
            Opt::Pad | Opt::PadAlign | Opt::Nop => {}
        }
        pos += size;
    }
    Ok((out, pos + 1))
}
