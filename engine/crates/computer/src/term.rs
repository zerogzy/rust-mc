//! 终端（core.terminal.Terminal + Palette）：字、字色、底色三层，每格一个字节。

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Colour 枚举的默认颜色，下标 = 枚举顺序（BLACK..WHITE）。
pub const DEFAULT_PALETTE: [u32; 16] = [0x111111, 0xcc4c4c, 0x57A64E, 0x7f664c, 0x3366cc, 0xb266e5, 0x4c99b2, 0x999999, 0x4c4c4c, 0xf2b2cc, 0x7fcc19, 0xdede6c, 0x99b2f2, 0xe57fd8, 0xf2b233, 0xf0f0f0];

#[derive(Clone, Debug, PartialEq)]
pub struct Term {
    pub w: usize,
    pub h: usize,
    pub cx: i32,
    pub cy: i32,
    pub blink: bool,
    /// 当前字色、底色（0..15，0 = 白、15 = 黑）。
    pub fg: u8,
    pub bg: u8,
    pub text: Vec<u8>,
    pub fgs: Vec<u8>,
    pub bgs: Vec<u8>,
    /// 调色板（下标 = Colour 枚举顺序；画的时候用 palette[15 − 十六进制数字]），各分量 0..1。
    pub palette: [[f64; 3]; 16],
}

/// Colour.getR / Palette.decodeRGB8：按 float 除（和原版一样的精度）。
pub fn rgb(c: u32) -> [f64; 3] {
    [(((c >> 16) & 255) as f32 / 255.0) as f64, (((c >> 8) & 255) as f32 / 255.0) as f64, ((c & 255) as f32 / 255.0) as f64]
}

/// 字符 → 颜色编号（Terminal.getColour）。
pub fn colour_of(c: u8, def: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        b'A'..=b'F' => c - b'A' + 10,
        _ => 15 - def,
    }
}

impl Term {
    pub fn new(w: usize, h: usize) -> Self {
        let n = w * h;
        Self { w, h, cx: 0, cy: 0, blink: false, fg: 0, bg: 15, text: vec![b' '; n], fgs: vec![HEX[0]; n], bgs: vec![HEX[15]; n], palette: DEFAULT_PALETTE.map(rgb) }
    }

    pub fn reset(&mut self) {
        self.fg = 0;
        self.bg = 15;
        self.cx = 0;
        self.cy = 0;
        self.blink = false;
        self.clear();
        self.palette = DEFAULT_PALETTE.map(rgb);
    }

    fn row(&self, y: i32) -> Option<std::ops::Range<usize>> {
        (y >= 0 && (y as usize) < self.h).then(|| y as usize * self.w..(y as usize + 1) * self.w)
    }

    /// TextBuffer.write(text, start)：从 x 开始写，超出两头的丢掉。
    fn put(line: &mut [u8], s: &[u8], x: i32) {
        let w = line.len() as i32;
        for (i, &b) in s.iter().enumerate() {
            let p = x + i as i32;
            if p >= w {
                break;
            }
            if p >= 0 {
                line[p as usize] = b;
            }
        }
    }

    pub fn write(&mut self, s: &[u8]) {
        let Some(r) = self.row(self.cy) else { return };
        let x = self.cx;
        Self::put(&mut self.text[r.clone()], s, x);
        let (fc, bc) = (HEX[self.fg as usize], HEX[self.bg as usize]);
        let w = self.w as i32;
        let (a, b) = (x.max(0), (x + s.len() as i32).min(w));
        for i in a..b {
            self.fgs[r.start + i as usize] = fc;
            self.bgs[r.start + i as usize] = bc;
        }
    }

    pub fn blit(&mut self, s: &[u8], f: &[u8], b: &[u8]) {
        let Some(r) = self.row(self.cy) else { return };
        let x = self.cx;
        Self::put(&mut self.text[r.clone()], s, x);
        Self::put(&mut self.fgs[r.clone()], f, x);
        Self::put(&mut self.bgs[r], b, x);
    }

    pub fn scroll(&mut self, dy: i32) {
        if dy == 0 {
            return;
        }
        let (w, h) = (self.w, self.h as i32);
        let (fc, bc) = (HEX[self.fg as usize], HEX[self.bg as usize]);
        let mut t = vec![b' '; self.text.len()];
        let mut f = vec![fc; self.text.len()];
        let mut b = vec![bc; self.text.len()];
        for y in 0..h {
            let old = y + dy;
            if (0..h).contains(&old) {
                let (d, s) = (y as usize * w, old as usize * w);
                t[d..d + w].copy_from_slice(&self.text[s..s + w]);
                f[d..d + w].copy_from_slice(&self.fgs[s..s + w]);
                b[d..d + w].copy_from_slice(&self.bgs[s..s + w]);
            }
        }
        self.text = t;
        self.fgs = f;
        self.bgs = b;
    }

    pub fn clear(&mut self) {
        self.text.fill(b' ');
        self.fgs.fill(HEX[self.fg as usize]);
        self.bgs.fill(HEX[self.bg as usize]);
    }

    pub fn clear_line(&mut self) {
        let Some(r) = self.row(self.cy) else { return };
        self.text[r.clone()].fill(b' ');
        self.fgs[r.clone()].fill(HEX[self.fg as usize]);
        self.bgs[r].fill(HEX[self.bg as usize]);
    }

    /// 画出来的颜色（Palette.getRenderColours），0xRRGGBB。
    pub fn render_colour(&self, i: u8) -> u32 {
        let [r, g, b] = self.palette[i as usize & 15];
        let c = |v: f64| (v * 255.0) as i64 as u32 & 255;
        c(r) << 16 | c(g) << 8 | c(b)
    }

    /// 光标在屏幕里并且在闪（Computer.isBlinking 的后半）。
    pub fn cursor_visible(&self) -> bool {
        self.blink && self.cx >= 0 && (self.cx as usize) < self.w && self.cy >= 0 && (self.cy as usize) < self.h
    }
}

/// UnicodeCellCodec：中日韩等常用区段编成两个字节（第一个 128..241）。
pub const RANGES: [(u32, u32); 12] = [(19968, 40959), (13312, 19903), (12288, 12351), (8192, 8303), (65280, 65519), (63744, 64255), (12800, 13055), (12736, 12783), (12544, 12591), (12704, 12735), (12352, 12447), (12448, 12543)];

pub fn encode_point(c: u32) -> Option<[u8; 2]> {
    let mut off = 0;
    for (a, b) in RANGES {
        if (a..=b).contains(&c) {
            let i = off + c - a;
            let first = 128 + (i >> 8);
            return (first <= 241).then_some([first as u8, (i & 255) as u8]);
        }
        off += b - a + 1;
    }
    None
}

pub fn decode_pair(first: u8, second: u8) -> Option<char> {
    if !(128..=241).contains(&first) {
        return None;
    }
    let mut i = ((first as u32 - 128) << 8) | second as u32;
    for (a, b) in RANGES {
        let n = b - a + 1;
        if i < n {
            return char::from_u32(a + i);
        }
        i -= n;
    }
    None
}
