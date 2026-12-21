//! 路标的图钉（照 Diorama 的 PinArt：深色描边、左上亮右下暗的一圈、图标外面一圈白边），按像素算出来放进图集。
//! 贴图名：map/pin/<图标>/<颜色>（立着的）、map/badge/<图标>/<颜色>（圆牌）、map/icon/<图标>、map/frame/<边框>。

use assets::Rgba;

/// 图标（文件名, 中文）。空 = 不用图标，钉上写名字的第一个字。
pub const ICONS: [(&str, &str); 11] =
    [("", "无"), ("home", "家"), ("bed", "床"), ("farm", "农田"), ("mine", "矿"), ("animals", "动物"), ("villagers", "村庄"), ("storage", "仓库"), ("treasure", "宝物"), ("portal", "传送门"), ("danger", "危险")];
/// 死亡点用的图标名（不在可选的里面）。
pub const DEATH: &str = "death";
const INK: u32 = 0x10_1418;
const DEATH_FACE: u32 = 0x2B_2D31;
const WHITE: u32 = 0xF6_F6F6;
/// 图钉头下面的尖有多长。
pub const TIP: u32 = 6;

const HEADSTONE: [&str; 7] = ["..gWg..", ".gWWWg.", ".WgdgW.", ".WWWWW.", ".WgdgW.", "ggggggg", "gWWWWWg"];

fn icon(name: &str) -> Option<Rgba> {
    macro_rules! png {
        ($($n:literal),*) => { match name { $($n => Some(&include_bytes!(concat!("../../data/map/", $n, ".png"))[..]),)* _ => None } };
    }
    let b = png!("home", "bed", "farm", "mine", "animals", "villagers", "storage", "treasure", "portal", "danger");
    assets::decode_png(b?).ok()
}

/// 头有多大（像素）。
pub fn head(icon: &str) -> u32 {
    if icon.is_empty() || icon == DEATH { 15 } else { 21 }
}

struct Img {
    w: i32,
    h: i32,
    px: Vec<[u8; 4]>,
}

type Mask = Vec<bool>;

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

fn mix(c: u32, to: f32, t: f32) -> u32 {
    rgb(c).iter().fold(0, |a, &v| a << 8 | (v as f32 + (to - v as f32) * t) as u32)
}

impl Img {
    fn mask(&self, f: impl Fn(f32, f32) -> bool) -> Mask {
        (0..self.w * self.h).map(|i| f((i % self.w) as f32 + 0.5, (i / self.w) as f32 + 0.5)).collect()
    }

    fn put(&mut self, m: &Mask, c: u32, a: f32) {
        let [r, g, b] = rgb(c);
        for (p, _) in self.px.iter_mut().zip(m).filter(|p| *p.1) {
            *p = [r, g, b, (a * 255.0) as u8];
        }
    }

    fn at(&self, m: &Mask, i: usize, dx: i32, dy: i32) -> bool {
        let (x, y) = (i as i32 % self.w + dx, i as i32 / self.w + dy);
        x >= 0 && y >= 0 && x < self.w && y < self.h && m[(y * self.w + x) as usize]
    }

    /// 深色描边、里面上色、左上亮右下暗的一圈。
    fn face(&mut self, m: &Mask, c: u32) {
        let near = |s: &Self, m: &Mask, i: usize| [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().all(|d| s.at(m, i, d.0, d.1));
        let inside: Mask = (0..m.len()).map(|i| m[i] && near(self, m, i)).collect();
        let ring: Mask = (0..m.len()).map(|i| m[i] && !inside[i]).collect();
        let edge = |s: &Self, i: usize, d: i32| inside[i] && (s.at(&ring, i, 0, d) || s.at(&ring, i, d, 0));
        let top: Mask = (0..m.len()).map(|i| edge(self, i, -1) && !edge(self, i, 1)).collect();
        let low: Mask = (0..m.len()).map(|i| edge(self, i, 1) && !edge(self, i, -1)).collect();
        self.put(&ring, INK, 0.94);
        self.put(&inside, c, 1.0);
        self.put(&top, mix(c, 255.0, 0.35), 1.0);
        self.put(&low, mix(c, 0.0, 0.25), 1.0);
    }

    /// 图标贴在 (cx, cy) 正中，外面一圈白边。
    fn sticker(&mut self, t: &Rgba, cx: f32, cy: f32, edge: bool) {
        let (ix, iy) = ((cx - t.width as f32 / 2.0).round() as i32, (cy - t.height as f32 / 2.0).round() as i32);
        let get = |x: i32, y: i32| {
            let (u, v) = (x - ix, y - iy);
            (u >= 0 && v >= 0 && u < t.width as i32 && v < t.height as i32).then(|| ((v as u32 * t.width + u as u32) * 4) as usize).map(|i| [t.pixels[i], t.pixels[i + 1], t.pixels[i + 2], t.pixels[i + 3]]).filter(|p| p[3] >= 128)
        };
        for y in 0..self.h {
            for x in 0..self.w {
                let i = (y * self.w + x) as usize;
                if let Some(p) = get(x, y) {
                    self.px[i] = [p[0], p[1], p[2], 255];
                } else if edge && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|d| get(x + d.0, y + d.1).is_some()) {
                    let [r, g, b] = rgb(WHITE);
                    self.px[i] = [r, g, b, 255];
                }
            }
        }
    }
}

fn headstone() -> Rgba {
    let px = HEADSTONE.iter().flat_map(|r| r.bytes()).flat_map(|c| match c {
        b'W' => [0xC2, 0xC2, 0xD1, 255],
        b'g' => [0x7E, 0x7E, 0x8F, 255],
        b'd' => [0x60, 0x60, 0x70, 255],
        _ => [0; 4],
    });
    Rgba { width: 7, height: 7, pixels: px.collect() }
}

pub fn picture(name: &str) -> Option<Rgba> {
    let mut it = name.split('/');
    let (kind, what) = (it.next()?, it.next()?);
    match kind {
        "icon" => return icon(what),
        "frame" => {
            let b: &[u8] = if what == "classic" { include_bytes!("../../data/map/classic_square.png") } else { include_bytes!("../../data/map/minecraft_square.png") };
            return assets::decode_png(b).ok();
        }
        _ => {}
    }
    let color = u32::from_str_radix(it.next()?, 16).ok()?;
    let death = what == DEATH;
    let d = head(what) as f32;
    let standing = kind == "pin";
    let (pad, tail) = if standing { (2.0, TIP as f32 + 3.0) } else { (0.0, 0.0) };
    let (w, h) = (d + pad * 2.0, d + tail);
    let mut img = Img { w: w as i32, h: h as i32, px: vec![[0; 4]; (w * h) as usize] };
    let (cx, r, ay) = (w / 2.0, d / 2.0, d + TIP as f32);
    if standing {
        let m = img.mask(|x, y| ((x - cx) / (d * 0.26 + 0.6)).powi(2) + ((y - ay + 0.5) / 1.3).powi(2) <= 1.0);
        img.put(&m, 0, 0.28);
    }
    let m = img.mask(|x, y| {
        // 尖：从 0.75 高处的两侧收到最下面一点
        let t = (y - d * 0.75) / (ay - d * 0.75);
        (x - cx).powi(2) + (y - r).powi(2) <= r * r || standing && (0.0..=1.0).contains(&t) && (x - cx).abs() <= (d * 0.32 * (1.0 - t)).max(0.5)
    });
    img.face(&m, if death { DEATH_FACE } else { color });
    if death {
        img.sticker(&headstone(), cx, r, false);
    } else if let Some(t) = icon(what) {
        img.sticker(&t, cx, r, true);
    }
    Some(Rgba { width: img.w as u32, height: img.h as u32, pixels: img.px.concat() })
}

/// 浅色的牌子上写深色字（Diorama 的规则）。
pub fn ink(c: u32) -> u32 {
    let [r, g, b] = rgb(c).map(|v| v as f32);
    if 0.299 * r + 0.587 * g + 0.114 * b > 160.0 { 0xFF10_1418 } else { 0xFFFF_FFFF }
}
