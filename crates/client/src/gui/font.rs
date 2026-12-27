//! 原版字体（原版交互参考 第 8 章）：
//! - 顺序：space（空格 advance 4）→ include/default 三张位图（nonlatin_european、accented、ascii）→ unifont（中文）；
//! - 位图：格子 = 图宽/每行字数 × 图高/行数；pixelScale = height(默认 8)/格高；实际宽 = 最右一列有像素的列号 + 1；
//!   advance = (int)(0.5 + 实际宽 × pixelScale) + 1；画整格，top = 7 − ascent；阴影偏移 1；
//! - unifont（.hex）：16 像素高画成 8，宽 = right − left + 1（CJK 固定 0..15），advance = 宽/2 + 1；阴影偏移 0.5；
//! - 阴影色 = RGB × 0.25（截断），先画阴影再画字；行高 9。

use std::collections::HashMap;

use super::atlas::{Atlas, Rect};
use super::canvas::{Canvas, argb};

#[derive(Clone, Copy)]
struct Glyph {
    rect: Option<Rect>,
    /// 画出来的大小（GUI 像素）和顶边。
    w: f32,
    h: f32,
    top: f32,
    advance: f32,
    shadow: f32,
    /// 粗体时多画一遍错开多少（位图、空格 1，unifont 0.5）。
    bold: f32,
}

struct BitmapProvider {
    img: assets::Rgba,
    chars: HashMap<char, (u32, u32)>,
    cell_w: u32,
    cell_h: u32,
    height: f32,
    ascent: f32,
}

/// 放进图集：原来的格子大小一样就改写它。
fn put(atlas: &mut Atlas, old: Option<Rect>, w: u32, h: u32, px: Vec<u8>) -> Rect {
    match old {
        Some(r) if (r.w, r.h) == (w, h) => {
            atlas.update(r, px);
            r
        }
        _ => atlas.add_raw(w, h, px),
    }
}

pub struct Font {
    bitmaps: Vec<BitmapProvider>,
    /// unifont：码点 → 位图行（每行 u32，左对齐）、宽（位）。
    hex: HashMap<u32, (Vec<u32>, u32)>,
    overrides: Vec<(u32, u32, u32, u32)>,
    cache: HashMap<char, Glyph>,
    /// Minecraft.UNIFORM_FONT（空格 + unifont，没有位图）的字形。
    ucache: HashMap<char, Glyph>,
    /// 换资源包以前画过的字占着的格子，重画时接着用。
    reuse: HashMap<char, Rect>,
}

impl Font {
    /// 重读位图字的图（换资源包）；字形的定义和 unifont 不从包里来，不重读。大小没变的字还用图集里原来的格子。
    pub fn reload(&mut self, jar: &mut assets::Jar) {
        self.bitmaps = Self::bitmaps(jar);
        let drawn = std::mem::take(&mut self.cache);
        self.reuse.extend(drawn.into_iter().filter_map(|(c, g)| Some((c, g.rect?))));
    }

    fn bitmaps(jar: &mut assets::Jar) -> Vec<BitmapProvider> {
        let mut bitmaps = Vec::new();
        if let Ok(b) = jar.read("assets/minecraft/font/include/default.json")
            && let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b)
        {
            for p in v.get("providers").and_then(|p| p.as_array()).into_iter().flatten() {
                if p.get("type").and_then(|t| t.as_str()) != Some("bitmap") {
                    continue;
                }
                let file = p.get("file").and_then(|f| f.as_str()).unwrap_or("").trim_start_matches("minecraft:");
                let name = file.trim_end_matches(".png");
                let Ok(img) = jar.texture(name) else { continue };
                let rows: Vec<Vec<char>> = p.get("chars").and_then(|c| c.as_array()).into_iter().flatten().filter_map(|r| r.as_str()).map(|r| r.chars().collect()).collect();
                if rows.is_empty() || rows[0].is_empty() {
                    continue;
                }
                let cell_w = img.width / rows[0].len() as u32;
                let cell_h = img.height / rows.len() as u32;
                let mut chars = HashMap::new();
                for (j, r) in rows.iter().enumerate() {
                    for (i, &c) in r.iter().enumerate() {
                        if c != '\0' {
                            chars.entry(c).or_insert((i as u32, j as u32));
                        }
                    }
                }
                let height = p.get("height").and_then(|h| h.as_f64()).unwrap_or(8.0) as f32;
                let ascent = p.get("ascent").and_then(|h| h.as_f64()).unwrap_or(7.0) as f32;
                bitmaps.push(BitmapProvider { img, chars, cell_w, cell_h, height, ascent });
            }
        }
        bitmaps
    }

    pub fn load(jar: &mut assets::Jar, index: Option<&assets::AssetIndex>) -> Self {
        let bitmaps = Self::bitmaps(jar);
        let mut hex = HashMap::new();
        let mut overrides = Vec::new();
        if let Some(idx) = index {
            if let Some(v) = idx.read("minecraft/font/include/unifont.json").and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
                for p in v.get("providers").and_then(|p| p.as_array()).into_iter().flatten() {
                    // 日文补丁只在“日文字形”选项打开时用，这里跳过
                    if p.get("filter").and_then(|f| f.get("jp")).and_then(|j| j.as_bool()) == Some(true) {
                        continue;
                    }
                    for o in p.get("size_overrides").and_then(|o| o.as_array()).into_iter().flatten() {
                        let ch = |k: &str| o.get(k).and_then(|s| s.as_str()).and_then(|s| s.chars().next()).map(|c| c as u32).unwrap_or(0);
                        let n = |k: &str| o.get(k).and_then(|s| s.as_u64()).unwrap_or(0) as u32;
                        overrides.push((ch("from"), ch("to"), n("left"), n("right")));
                    }
                }
            }
            if let Some(zip) = idx.read("minecraft/font/unifont.zip")
                && let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(zip))
            {
                let names: Vec<String> = z.file_names().map(|s| s.to_string()).collect();
                for n in names.iter().filter(|n| n.ends_with(".hex")) {
                    let mut s = String::new();
                    if let Ok(mut f) = z.by_name(n) {
                        use std::io::Read;
                        let _ = f.read_to_string(&mut s);
                    }
                    for line in s.lines() {
                        let Some((cp, data)) = line.split_once(':') else { continue };
                        let Ok(cp) = u32::from_str_radix(cp, 16) else { continue };
                        let bits = data.len() as u32 * 4 / 16;
                        if bits == 0 || !matches!(bits, 8 | 16 | 24 | 32) {
                            continue;
                        }
                        let per = (bits / 4) as usize;
                        let mut rows = Vec::with_capacity(16);
                        for r in 0..16 {
                            let Some(h) = data.get(r * per..(r + 1) * per) else { break };
                            let v = u32::from_str_radix(h, 16).unwrap_or(0);
                            rows.push(v << (32 - bits));
                        }
                        hex.insert(cp, (rows, bits));
                    }
                }
            }
        }
        Self { bitmaps, hex, overrides, cache: HashMap::new(), ucache: HashMap::new(), reuse: HashMap::new() }
    }

    pub fn load_empty() -> Self {
        Self { bitmaps: Vec::new(), hex: HashMap::new(), overrides: Vec::new(), cache: HashMap::new(), ucache: HashMap::new(), reuse: HashMap::new() }
    }

    fn glyph(&mut self, c: char, atlas: &mut Atlas) -> Glyph {
        if let Some(g) = self.cache.get(&c) {
            return *g;
        }
        let g = self.make(c, atlas, false);
        self.cache.insert(c, g);
        g
    }

    fn glyph_as(&mut self, c: char, atlas: &mut Atlas, uniform: bool) -> Glyph {
        if !uniform {
            return self.glyph(c, atlas);
        }
        if let Some(g) = self.ucache.get(&c) {
            return *g;
        }
        let g = self.make(c, atlas, true);
        self.ucache.insert(c, g);
        g
    }

    fn make(&mut self, c: char, atlas: &mut Atlas, uniform: bool) -> Glyph {
        if c == ' ' {
            return Glyph { rect: None, w: 0.0, h: 0.0, top: 0.0, advance: 4.0, shadow: 1.0, bold: 1.0 };
        }
        if c == '\u{200c}' {
            return Glyph { rect: None, w: 0.0, h: 0.0, top: 0.0, advance: 0.0, shadow: 1.0, bold: 1.0 };
        }
        let reuse = if uniform { None } else { self.reuse.remove(&c) };
        for b in self.bitmaps.iter().filter(|_| !uniform) {
            let Some(&(ci, cj)) = b.chars.get(&c) else { continue };
            let (x0, y0) = (ci * b.cell_w, cj * b.cell_h);
            let mut px = vec![0u8; (b.cell_w * b.cell_h * 4) as usize];
            let mut actual = 0;
            for y in 0..b.cell_h {
                for x in 0..b.cell_w {
                    let p = b.img.get(x0 + x, y0 + y);
                    let d = ((y * b.cell_w + x) * 4) as usize;
                    // 原版字体贴图是白字：按 alpha 画白色
                    px[d..d + 4].copy_from_slice(&[255, 255, 255, p[3]]);
                    if p[3] != 0 {
                        actual = actual.max(x + 1);
                    }
                }
            }
            let scale = b.height / b.cell_h as f32;
            let advance = ((0.5 + actual as f32 * scale) as i32 + 1) as f32;
            let rect = put(atlas, reuse, b.cell_w, b.cell_h, px);
            let top = 7.0 - b.ascent;
            return Glyph { rect: Some(rect), w: b.cell_w as f32 * scale, h: b.cell_h as f32 * scale, top, advance, shadow: 1.0, bold: 1.0 };
        }
        let cp = c as u32;
        if let Some((rows, bits)) = self.hex.get(&cp) {
            let (left, right) = match self.overrides.iter().find(|o| cp >= o.0 && cp <= o.1) {
                Some(o) => (o.2, o.3),
                None => {
                    let all = rows.iter().fold(0u32, |a, r| a | r);
                    if all == 0 { (0, bits / 2 - 1) } else { (all.leading_zeros(), 31 - all.trailing_zeros()) }
                }
            };
            let w = right.saturating_sub(left) + 1;
            let mut px = vec![0u8; (w * 16 * 4) as usize];
            for (y, r) in rows.iter().enumerate() {
                for x in 0..w {
                    if (r >> (31 - (left + x))) & 1 != 0 {
                        let d = ((y as u32 * w + x) * 4) as usize;
                        px[d..d + 4].copy_from_slice(&[255; 4]);
                    }
                }
            }
            let rect = put(atlas, reuse, w, 16, px);
            return Glyph { rect: Some(rect), w: w as f32 / 2.0, h: 8.0, top: 0.0, advance: (w / 2 + 1) as f32, shadow: 0.5, bold: 0.5 };
        }
        // 缺字：5×8 空心框
        let mut px = vec![0u8; 5 * 8 * 4];
        for y in 0..8 {
            for x in 0..5 {
                if x == 0 || x == 4 || y == 0 || y == 7 {
                    let d = (y * 5 + x) * 4;
                    px[d..d + 4].copy_from_slice(&[255; 4]);
                }
            }
        }
        let rect = put(atlas, reuse, 5, 8, px);
        Glyph { rect: Some(rect), w: 5.0, h: 8.0, top: 0.0, advance: 6.0, shadow: 1.0, bold: 1.0 }
    }

    /// Font.width：advance 之和向上取整。
    pub fn width(&mut self, s: &str, atlas: &mut Atlas) -> f32 {
        let w: f32 = s.chars().map(|c| self.glyph(c, atlas).advance).sum();
        w.ceil()
    }

    /// 粗体 + 下划线的小标题（每个字画两遍、错开 1 像素，advance + 1）。x = 中心。
    pub fn draw_header(&mut self, cv: &mut Canvas, atlas: &mut Atlas, s: &str, x: f32, y: f32, color: u32) {
        let w: f32 = s.chars().map(|c| self.glyph(c, atlas).advance + 1.0).sum::<f32>().ceil();
        let x0 = x - (w / 2.0).floor();
        let dark = (color & 0xFF00_0000) | 0x3F_3F3F;
        cv.fill(x0, y + 9.0, x0 + w + 1.0, y + 10.0, dark);
        let mut cx = x0;
        let mut b = [0u8; 4];
        for c in s.chars() {
            let t = c.encode_utf8(&mut b);
            self.draw(cv, atlas, t, cx + 1.0, y, color, true);
            self.draw(cv, atlas, t, cx, y, color, false);
            cx += self.glyph(c, atlas).advance + 1.0;
        }
        cv.fill(x0 - 1.0, y + 8.0, x0 + w, y + 9.0, color);
    }

    /// 画一行字（ARGB 颜色）。shadow = 是否带阴影。
    pub fn draw(&mut self, cv: &mut Canvas, atlas: &mut Atlas, s: &str, x: f32, y: f32, color: u32, shadow: bool) {
        self.draw_as(cv, atlas, s, x, y, color, shadow, false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_as(&mut self, cv: &mut Canvas, atlas: &mut Atlas, s: &str, x: f32, y: f32, color: u32, shadow: bool, italic: bool) {
        let shadow_c = {
            let a = color & 0xFF00_0000;
            let sc = |sh: u32| ((((color >> sh) & 255) as f32 * 0.25) as u32) << sh;
            a | sc(16) | sc(8) | sc(0)
        };
        let glyphs: Vec<Glyph> = s.chars().map(|c| self.glyph(c, atlas)).collect();
        let pass = |cv: &mut Canvas, col: u32, off: bool| {
            let mut cx = x;
            for g in &glyphs {
                if let Some(r) = g.rect {
                    let o = if off { g.shadow } else { 0.0 };
                    let c4 = argb(col);
                    let s = cv.scale;
                    let (x0, y0) = ((cx + o) * s, (y + g.top + o) * s);
                    if italic {
                        cv.slant = [(1.0 - 0.25 * g.top) * s, (1.0 - 0.25 * (g.top + g.h)) * s];
                    }
                    cv.quad_px(x0, y0, x0 + g.w * s, y0 + g.h * s, r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32, c4);
                }
                cx += g.advance;
            }
        };
        if shadow {
            pass(cv, shadow_c, true);
        }
        pass(cv, color, false);
        cv.slant = [0.0; 2];
    }

    /// 带 § 格式码的一行有多宽（StringSplitter.stringWidth：格式码不占宽，粗体每个字多 bold，最后向上取整）。uniform = 只用 unifont。
    pub fn width_fmt(&mut self, s: &str, atlas: &mut Atlas, uniform: bool) -> f32 {
        let mut w = 0.0;
        for (c, st) in styled(s, 0) {
            let g = self.glyph_as(c, atlas, uniform);
            w += g.advance + if st.bold { g.bold } else { 0.0 };
        }
        w.ceil()
    }

    /// 带 § 格式码的一行（StringDecomposer.iterateFormatted + Font.StringRenderOutput）：颜色码换色并清掉别的格式，
    /// §l 粗体（错开 bold 再画一遍）、§o 斜体、§n 下划线、§m 删除线、§r 回到开头的样子。
    #[allow(clippy::too_many_arguments)]
    pub fn draw_fmt(&mut self, cv: &mut Canvas, atlas: &mut Atlas, s: &str, x: f32, y: f32, color: u32, shadow: bool, uniform: bool) {
        let chars = styled(s, color);
        let glyphs: Vec<Glyph> = chars.iter().map(|&(c, _)| self.glyph_as(c, atlas, uniform)).collect();
        let dim = |col: u32| {
            let sc = |sh: u32| ((((col >> sh) & 255) as f32 * 0.25) as u32) << sh;
            (col & 0xFF00_0000) | sc(16) | sc(8) | sc(0)
        };
        let pass = |cv: &mut Canvas, off: bool| {
            let mut cx = x;
            for (g, &(_, st)) in glyphs.iter().zip(&chars) {
                let col = if off { dim(st.color) } else { st.color };
                let o = if off { g.shadow } else { 0.0 };
                let s = cv.scale;
                if let Some(r) = g.rect {
                    if st.italic {
                        cv.slant = [(1.0 - 0.25 * g.top) * s, (1.0 - 0.25 * (g.top + g.h)) * s];
                    }
                    let passes = [0.0, g.bold];
                    for b in &passes[..if st.bold { 2 } else { 1 }] {
                        let (x0, y0) = ((cx + o + b) * s, (y + g.top + o) * s);
                        cv.quad_px(x0, y0, x0 + g.w * s, y0 + g.h * s, r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32, argb(col));
                    }
                    cv.slant = [0.0; 2];
                }
                let adv = g.advance + if st.bold { g.bold } else { 0.0 };
                if st.strike {
                    cv.fill(cx + o - 1.0, y + o + 3.5, cx + o + adv, y + o + 4.5, col);
                }
                if st.under {
                    cv.fill(cx + o - 1.0, y + o + 8.0, cx + o + adv, y + o + 9.0, col);
                }
                cx += adv;
            }
        };
        if shadow {
            pass(cv, true);
        }
        pass(cv, false);
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Style {
    pub color: u32,
    pub bold: bool,
    pub italic: bool,
    pub under: bool,
    pub strike: bool,
}

/// 读掉 `§` 后面的一个码，`codes` 换成还管着后面的那些；返回这个码，写到一半的是 None。
pub(crate) fn take_code(it: &mut std::str::Chars, codes: &mut String) -> Option<String> {
    let k = it.next()?;
    let mut code = format!("§{k}");
    if k == '#' {
        code.extend(it.by_ref().take(6));
    }
    match k {
        'l' | 'o' | 'n' | 'm' | 'k' => codes.push_str(&code),
        'r' => codes.clear(),
        _ => codes.clone_from(&code),
    }
    Some(code)
}

/// 每一行开头补上前面几行还没完的码。
pub(crate) fn carry<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut codes = String::new();
    let one = |l: &str| {
        let out = format!("{codes}{l}");
        let mut it = l.chars();
        while let Some(c) = it.next() {
            if c == '§' {
                take_code(&mut it, &mut codes);
            }
        }
        out
    };
    lines.map(one).collect()
}

/// 拆成 (字, 样子)。颜色码（0-9a-f）= 换色、清掉别的格式；r = 回到开头。
pub(crate) fn styled(s: &str, base: u32) -> Vec<(char, Style)> {
    const RGB: [u32; 16] = [0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF, 0x55FF55, 0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF];
    let start = Style { color: base, ..Style::default() };
    let mut st = start;
    let mut out = Vec::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '§' {
            out.push((c, st));
            continue;
        }
        let Some(k) = it.next() else { break };
        // §#RRGGBB = 任意颜色（Style.withColor(TextColor.fromRgb)）
        if k == '#' {
            let hex: String = it.clone().take(6).collect();
            if hex.len() == 6 && let Ok(v) = u32::from_str_radix(&hex, 16) {
                it.nth(5);
                st = Style { color: (base & 0xFF00_0000) | v, ..Style::default() };
            }
            continue;
        }
        match k.to_ascii_lowercase() {
            d @ ('0'..='9' | 'a'..='f') => st = Style { color: (base & 0xFF00_0000) | RGB[d.to_digit(16).unwrap() as usize], ..Style::default() },
            'l' => st.bold = true,
            'o' => st.italic = true,
            'n' => st.under = true,
            'm' => st.strike = true,
            'r' => st = start,
            _ => {}
        }
    }
    out
}
