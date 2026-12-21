//! 沉浸工程的工程师手册：blusunrize.lib.manual 的 ManualScreen / ManualEntry / TextSplitter / ClickableList / 各种按钮，
//! 加上 IEManualInstance（颜色、unifont、链接写法）和 IE 的特殊元素（配方、物品、图片、表格、多方块）。
//! 目录、正文（配置值已填）、配方摆放、多方块结构由导出工具算好写在 data/ie_manual.json；物品名、分页（要量字宽）、动态表在这里算。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use glam::{IVec3, Mat4, Quat, Vec3};
use serde_json::Value;
use world::BlockId;
use world::blocks::reg;
use world::visual::{Look, qflag, visuals};

use crate::blockitem;
use crate::gui::Gui;
use crate::gui::atlas::Rect;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::{Edit, Reply};
use crate::gui::raster::{self, V};
use crate::gui::screen::{stack_lines, tooltip};
use crate::guns::ui::{In, Out};
use crate::inventory::{Inventory, Stack};

const TEX: &str = "ie/gui/manual";
const X_SIZE: i32 = 186;
const Y_SIZE: i32 = 198;
/// ManualInstance.pageWidth / pageHeight（IEManualInstance 构造时给的 120、148），一行 9 像素。
const PAGE_W: i32 = 120;
const PAGE_H: i32 = 148;
const LINE: i32 = 9;
/// IEManualInstance 的颜色（badEyesight 关着）。
const TITLE: u32 = 0xFF00_0000 | 16220212;
const TEXT: u32 = 0xFF00_0000 | 5592405;
const HIGHLIGHT: u32 = 0xFF00_0000 | 13926474;
const PAGENUM: u32 = 0xFF00_0000 | 10260860;
/// ManualElementCrafting / IECrafting 每格底下的灰框（862348902）。
const SLOT_BG: u32 = 0x3366_6666;

// ---------------- 数据 ----------------

struct Node {
    name: String,
    leaf: bool,
    parent: Option<usize>,
    kids: Vec<usize>,
}

struct Raw {
    title: String,
    sub: String,
    text: String,
    els: Vec<Value>,
}

struct Entry {
    raw: Raw,
    built: Option<Built>,
}

/// ManualEntry.ensureInitialized 之后的东西。
struct Built {
    pages: Vec<PageText>,
    by_anchor: HashMap<String, i32>,
    /// hasAnchor：正文里的 <&锚点> 和 start。
    anchors: HashSet<String>,
    links: Vec<LinkDef>,
    els: Vec<Elem>,
}

struct PageText {
    lines: Vec<Vec<Tok>>,
    special: Option<usize>,
}

/// SplitResult.Token：一段字，或者某个链接的一截。
#[derive(Clone)]
struct Tok {
    text: String,
    link: Option<usize>,
}

impl Tok {
    fn plain(s: &str) -> Self {
        Self { text: s.into(), link: None }
    }
    fn with(&self, s: String) -> Self {
        Self { text: s, link: self.link }
    }
    fn is_ws(&self) -> bool {
        self.text.chars().next().is_some_and(java_ws)
    }
}

/// links.Link：目标条目（None = 本篇）、锚点、往后几页。
struct LinkDef {
    target: Option<String>,
    anchor: String,
    offset: i32,
}

enum Elem {
    Rec { ie: bool, px: i32, rows: Vec<RecRow>, page: Vec<usize> },
    Items(Items),
    Img { imgs: Vec<(String, i32, i32, i32, i32)>, size: i32 },
    Table { rows: Vec<[String; 2]>, off: Vec<i32>, height: i32 },
    Mb(Box<Mb>),
}

struct RecRow {
    nav: Option<i32>,
    pages: Vec<RecPage>,
}

struct RecPage {
    ar: [i32; 2],
    st: Vec<PStack>,
}

/// PositionedItemStack：一格里轮流显示的几样东西，右下角的数（IE 配方的 amount）。
struct PStack {
    x: i32,
    y: i32,
    list: Vec<Stack>,
    label: String,
}

impl PStack {
    /// getStackAtCurrentTime：每秒换一样。
    fn now(&self) -> Option<Stack> {
        if self.list.is_empty() {
            return None;
        }
        let s = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Some(self.list[(s % self.list.len() as u64) as usize])
    }
}

/// ManualElementItem 的排法。
struct Items {
    stacks: Vec<Stack>,
    scale: f32,
    lines: i32,
    long: i32,
    short: i32,
    combined: i32,
    last: i32,
    y_off: i32,
}

impl Items {
    fn new(stacks: Vec<Stack>) -> Self {
        let n = stacks.len() as i32;
        let scale = if n > 6 {
            1.0
        } else if n > 5 {
            1.25
        } else if n > 4 {
            1.5
        } else {
            1.75
        };
        let long0 = (8.0 / scale) as i32;
        let short0 = long0 - 1;
        let comb0 = long0 + short0;
        let lines = n / comb0 * 2 + n % comb0 / long0 + i32::from(n % comb0 % long0 > 0);
        let avg = if lines > 0 { n as f32 / lines as f32 } else { 0.0 };
        let (long, short) = (avg.ceil() as i32, avg.floor() as i32);
        // 原版这里用的是前面的局部变量（8/scale 算出来的长短行）
        let combined = long0 + short0;
        let rest = n % combined;
        let last = if rest == long {
            long
        } else if rest == 0 {
            short
        } else if long > 0 {
            rest % long
        } else {
            0
        };
        Self { stacks, scale, lines, long, short, combined, last, y_off: lines * (18.0 * scale) as i32 }
    }
}

/// ManualElementMultiblock + MultiblockRenderInfo。
struct Mb {
    scale: f32,
    blocks: HashMap<IVec3, BlockId>,
    /// structureLength（x）、structureHeight（y）、structureWidth（z）。
    l: i32,
    h: i32,
    w: i32,
    trigger: IVec3,
    mats: Vec<(String, u32, Option<String>)>,
    /// 成形后的样子：(成形方块, 偏移, 绕 y 转几度)；空 = canRenderFormedStructure 是 false。
    formed: Vec<(String, IVec3, f32)>,
    trans: [f32; 2],
    diag: f32,
    y_off: i32,
    tick: bool,
    completed: bool,
    rot: Mat4,
    show_layer: i32,
    index: i32,
    max_index: i32,
    last_step: Option<Instant>,
    /// 画好的图：(边长像素, 图集里的位置)；上次画的时候的状态。
    img: Option<(u32, Rect)>,
    drawn: Option<(i32, [f32; 16], bool, u32)>,
}

impl Mb {
    fn new(v: &Value) -> Self {
        let mut blocks = HashMap::new();
        let (mut l, mut h, mut w) = (0, 0, 0);
        for b in v["blocks"].as_array().into_iter().flatten() {
            let p = IVec3::new(b[0].as_i64().unwrap_or(0) as i32, b[1].as_i64().unwrap_or(0) as i32, b[2].as_i64().unwrap_or(0) as i32);
            let id = b[3].as_str().and_then(world::id_of).unwrap_or(world::AIR);
            h = h.max(p.y + 1);
            w = w.max(p.z + 1);
            l = l.max(p.x + 1);
            blocks.insert(p, id);
        }
        let t = &v["trigger"];
        let trigger = IVec3::new(t[0].as_i64().unwrap_or(-1) as i32, t[1].as_i64().unwrap_or(-1) as i32, t[2].as_i64().unwrap_or(-1) as i32);
        let mats = v["mats"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| (m[0].as_str().unwrap_or("").to_string(), m[1].as_u64().unwrap_or(1) as u32, m.get(2).and_then(|k| k.as_str()).map(String::from)))
            .collect();
        let formed = v["formed"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| {
                let o = &f[1];
                (f[0].as_str().unwrap_or("").to_string(), IVec3::new(o[0].as_i64().unwrap_or(0) as i32, o[1].as_i64().unwrap_or(0) as i32, o[2].as_i64().unwrap_or(0) as i32), f[2].as_f64().unwrap_or(0.0) as f32)
            })
            .collect();
        let scale = v["scale"].as_f64().unwrap_or(12.0) as f32;
        let diag = ((h * h + w * w + l * l) as f32).sqrt();
        let trans = [60.0 + w as f32 / 2.0, 35.0 + diag / 2.0];
        let max_index = h * l * w;
        Self {
            scale,
            blocks,
            l,
            h,
            w,
            trigger,
            mats,
            formed,
            trans,
            diag,
            y_off: (trans[1] + scale * diag / 2.0) as i32,
            tick: true,
            completed: false,
            rot: Mat4::from_quat(Quat::from_rotation_x(25f32.to_radians())) * Mat4::from_quat(Quat::from_rotation_y((-45f32).to_radians())),
            show_layer: -1,
            index: max_index,
            max_index,
            last_step: None,
            img: None,
            drawn: None,
        }
    }

    fn set_show_layer(&mut self, layer: i32) {
        self.show_layer = layer;
        if layer < 0 {
            self.index = self.max_index;
        } else {
            self.index = (layer + 1) * self.l * self.w - 1;
        }
    }

    fn empty(&self, i: i32) -> bool {
        let lw = self.l * self.w;
        let (y, r) = (i / lw, i % lw);
        !self.blocks.contains_key(&IVec3::new(r / self.w, y, r % self.w))
    }

    fn step(&mut self) {
        if self.max_index <= 0 {
            return;
        }
        let start = self.index;
        loop {
            self.index += 1;
            if self.index >= self.max_index {
                self.index = 0;
            }
            if !(self.empty(self.index) && self.index != start) {
                break;
            }
        }
    }

    fn shown(&self, p: IVec3) -> bool {
        p.z + self.w * (p.x + self.l * p.y) <= self.index
    }

    /// 结构投影后不会超出以 trans 为中心、这么大半径的圆（手册坐标）。
    fn half(&self) -> f32 {
        (self.scale * self.diag / 2.0).ceil() + 1.0
    }

    /// 画成一张方图（k = 手册的界面缩放）。
    fn raster(&self, g: &Gui, k: f32) -> (u32, Vec<u8>) {
        let half = self.half();
        let side = (half * 2.0 * k).ceil() as u32;
        let mut cv = raster::Canvas::new(side, side);
        let root = Mat4::from_scale(Vec3::new(k, k, 1.0))
            * Mat4::from_translation(Vec3::new(half, half, 0.0))
            * Mat4::from_scale(Vec3::new(self.scale, -self.scale, 1.0))
            * self.rot
            * Mat4::from_rotation_y(FRAC_PI_2)
            * Mat4::from_translation(Vec3::new(self.l as f32 / -2.0, self.h as f32 / -2.0, self.w as f32 / -2.0));
        let mut glass: Vec<(u32, [V; 4])> = Vec::new();
        if self.completed && !self.formed.is_empty() {
            // UnionMBManualData / BasicClientProperties.renderFormedStructure：成形后的整个模型（这里按零件逐格画）
            formed_quads(g, &mut cv, &mut glass, root, &self.formed);
        } else {
            for (&p, &id) in &self.blocks {
                if id == world::AIR || !self.shown(p) {
                    continue;
                }
                let m = root * Mat4::from_translation(p.as_vec3());
                // 触发方块叠一层红（OverlayTexture.pack(0, true)）
                let tint = if p == self.trigger { [1.0, 0.698, 0.698] } else { [1.0; 3] };
                block_quads(id, p, |q| put_quad(g, &mut cv, &mut glass, m, q, tint));
            }
        }
        finish_glass(g, &mut cv, glass);
        (side, cv.px)
    }
}

/// 画一个四边形：背面不画，半透明的先收着最后从远到近画。
fn put_quad(g: &Gui, cv: &mut raster::Canvas, glass: &mut Vec<(u32, [V; 4])>, m: Mat4, q: &world::visual::Quad, tint: [f32; 3]) {
    let nm = glam::Mat3::from_mat4(m).inverse().transpose();
    if (nm * Vec3::from(q.normal())).normalize_or_zero().z <= 1e-4 {
        return;
    }
    let t = q.tint_rgb();
    let c = [t[0] * tint[0], t[1] * tint[1], t[2] * tint[2]];
    let vs: [V; 4] = std::array::from_fn(|i| {
        let p = m.transform_point3(q.pos[i].into());
        V { x: p.x, y: p.y, z: p.z, u: q.uv[i][0], v: q.uv[i][1], c }
    });
    if q.flags & qflag::TRANSLUCENT != 0 {
        glass.push((q.layer, vs));
    } else if let Some(tex) = g.icons.texture(q.layer) {
        cv.quad(&tex, vs, false);
    }
}

fn finish_glass(g: &Gui, cv: &mut raster::Canvas, mut glass: Vec<(u32, [V; 4])>) {
    let z = |v: &[V; 4]| v.iter().map(|v| v.z).sum::<f32>();
    glass.sort_by(|a, b| z(&a.1).total_cmp(&z(&b.1)));
    for (layer, vs) in &glass {
        if let Some(t) = g.icons.texture(*layer) {
            cv.quad(&t, *vs, true);
        }
    }
}

/// 成形后的样子：(成形方块, 偏移, 绕 y 转几度) 逐个按零件画（root = 结构坐标 → 图里像素）。
fn formed_quads(g: &Gui, cv: &mut raster::Canvas, glass: &mut Vec<(u32, [V; 4])>, root: Mat4, formed: &[(String, IVec3, f32)]) {
    for (name, off, deg) in formed {
        let Some(t) = sim::tech::multiblock::find(name) else { continue };
        let base = root * Mat4::from_translation(off.as_vec3() + 0.5) * Mat4::from_rotation_y(deg.to_radians()) * Mat4::from_translation(Vec3::splat(-0.5));
        for (p, id) in sim::tech::multiblock::formed(t) {
            let m = base * Mat4::from_translation(p.as_vec3());
            block_quads(id, p, |q| put_quad(g, cv, glass, m, q, [1.0; 3]));
        }
        // 斗轮没有拆分模型：BucketWheelMultiblock 的整体模型绕中心转 −90°
        if name == "bucket_wheel"
            && let Some(look) = world::tech::model_alt("ie/dyn/bucket_wheel").and_then(|a| visuals().alts.get(a))
        {
            let m = base * Mat4::from_translation(t.master.as_vec3() + Vec3::new(0.5, 0.0, 0.5)) * Mat4::from_rotation_y(-FRAC_PI_2) * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5));
            for q in blockitem::quads(look) {
                put_quad(g, cv, glass, m, q, [1.0; 3]);
            }
        }
    }
}

/// 投影仪界面的预览：成形后的多方块画成一张 side×side 的图（root = 结构坐标 → 图里像素）。
pub fn raster_formed(g: &Gui, side: u32, root: Mat4, formed: &[(String, IVec3, f32)]) -> Vec<u8> {
    let mut cv = raster::Canvas::new(side, side);
    let mut glass = Vec::new();
    formed_quads(g, &mut cv, &mut glass, root, formed);
    finish_glass(g, &mut cv, glass);
    cv.px
}

/// 一个方块状态的四边形（和 live.rs block_with 一样的取法；没有方块模型的用它的物品模型）。
fn block_quads(id: BlockId, seed: IVec3, mut f: impl FnMut(&'static world::visual::Quad)) {
    let v = visuals();
    match v.look(id) {
        Look::Parts { .. } => v.pick_models(id, seed.x, seed.y, seed.z, |k| {
            for e in &v.models[k as usize] {
                f(&v.quads[e.quad as usize]);
            }
        }),
        Look::Branch => {}
        _ => {
            if let Some(look) = v.item(reg().block(id).base) {
                for q in blockitem::quads(look) {
                    f(q);
                }
            }
        }
    }
}

// ---------------- 分页（TextSplitter） ----------------

/// Character.isWhitespace（不间断空格不算）。
fn java_ws(c: char) -> bool {
    (c.is_whitespace() && !matches!(c, '\u{A0}' | '\u{2007}' | '\u{202F}' | '\u{85}')) || ('\u{1C}'..='\u{1F}').contains(&c)
}

/// String.trim：两头去掉 ≤ 空格的字。
fn jtrim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// EntryWithLinks.splitWhitespace。
fn split_ws(s: &str) -> Vec<String> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let first = c[i];
        let mut here = String::from(first);
        i += 1;
        while i < c.len() {
            let a = should_split(first, c[i]);
            if a & 1 != 0 {
                here.push(c[i]);
                i += 1;
            }
            if a & 2 != 0 || a & 1 == 0 {
                break;
            }
        }
        out.push(here);
    }
    out
}

fn should_split(start: char, here: char) -> u8 {
    let mut ret = 1;
    if java_ws(start) ^ java_ws(here) {
        ret = 2;
    } else if java_ws(here) {
        if (start == '\n' && here == '\r') || (start == '\r' && here == '\n') {
            ret = 3;
        } else if here == '\r' || here == '\n' || start == '\r' || start == '\n' {
            ret = 2;
        }
    }
    if here == '<' {
        ret = 2;
    }
    if start == '<' {
        ret = 1;
        if here == '>' {
            ret |= 2;
        }
    }
    ret
}

fn is_linebreak(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c == '\n' || c == '\r')
}

/// 字宽（unifont，算格式码）；换行、<br>、<np> 不占宽。
fn width(g: &mut Gui, s: &str) -> i32 {
    if is_linebreak(s) || s == "<br>" || s == "<np>" {
        return 0;
    }
    g.font.width_fmt(s, &mut g.atlas, true) as i32
}

#[derive(PartialEq, Clone, Copy)]
enum Viab {
    No,
    Yes,
    Alone,
}

struct LineData {
    first: usize,
    new_page: bool,
    overflow: Tok,
}

struct Line {
    line: Vec<Tok>,
    next: Option<LineData>,
    anchors: Vec<String>,
}

/// Line 的构造：下一行开头带上这一行末尾还开着的格式码（getFormattingAtEnd）。
fn line_with(tokens: Vec<(Tok, i32)>, first: usize, new_page: bool, anchors: Vec<String>, overflow: Tok) -> Line {
    let fmt = formatting_at_end(&tokens);
    let overflow = overflow.with(fmt + &overflow.text);
    Line { line: tokens.into_iter().map(|t| t.0).collect(), next: Some(LineData { first, new_page, overflow }), anchors }
}

fn formatting_at_end(tokens: &[(Tok, i32)]) -> String {
    let mut ret: Vec<char> = Vec::new();
    for (t, _) in tokens {
        let c: Vec<char> = t.text.chars().collect();
        for i in 0..c.len() {
            if c[i] != '§' || i + 1 >= c.len() {
                continue;
            }
            let k = c[i + 1].to_ascii_lowercase();
            if !"0123456789abcdefklmnor".contains(k) {
                continue;
            }
            // 颜色码和 §r 不算“格式”，会清掉前面的
            if !"klmno".contains(k) {
                ret.clear();
            }
            if k != 'r' {
                ret.retain(|&x| x != k);
                ret.push(k);
            }
        }
    }
    ret.iter().map(|k| format!("§{k}")).collect()
}

struct Splitter<'a> {
    by_anchor: &'a HashMap<String, BTreeMap<i32, usize>>,
    px: &'a [i32],
}

impl Splitter<'_> {
    fn elements(&self, anchor: &str) -> Option<&BTreeMap<i32, usize>> {
        self.by_anchor.get(anchor)
    }

    fn no_colliding(&self, new: &[String], page: i32, pba: &HashMap<String, i32>) -> bool {
        let mut set = HashSet::new();
        for a in new {
            for &o in self.elements(a).into_iter().flat_map(|m| m.keys()) {
                if !set.insert(o + page) {
                    return false;
                }
            }
        }
        for (a, &p) in pba {
            for &o in self.elements(a).into_iter().flat_map(|m| m.keys()) {
                if !set.insert(o + p) {
                    return false;
                }
            }
        }
        true
    }

    fn find(&self, pba: &HashMap<String, i32>, page: i32, new: &[String]) -> Option<usize> {
        for a in new {
            if let Some(&e) = self.elements(a).and_then(|m| m.get(&0)) {
                return Some(e);
            }
        }
        for (a, &p) in pba {
            if let Some(&e) = self.elements(a).and_then(|m| m.get(&(page - p))) {
                return Some(e);
            }
        }
        None
    }

    fn lines_on(&self, el: Option<usize>) -> i32 {
        let px = PAGE_H - el.map_or(0, |e| self.px[e]);
        px.div_euclid(LINE)
    }

    fn split(&self, g: &mut Gui, words: &[(Tok, i32)]) -> (Vec<Vec<Vec<Tok>>>, HashMap<String, i32>, HashMap<i32, usize>) {
        let mut entry: Vec<Vec<Vec<Tok>>> = Vec::new();
        let mut pba: HashMap<String, i32> = HashMap::from([("start".to_string(), 0)]);
        let mut top = Some(LineData { first: 0, new_page: false, overflow: Tok::plain("") });
        // 原版元素太高放不下时会一直空转；这里到 500 页为止
        while let Some(t) = top.take() {
            if entry.len() > 500 {
                break;
            }
            let np = entry.len() as i32;
            let (lines, anchors, next) = self.page(g, t, words, np, &pba);
            for a in anchors {
                pba.insert(a, np);
            }
            entry.push(lines);
            top = next;
        }
        for page in &mut entry {
            for line in page {
                for t in line {
                    t.text = t.text.replace('\u{A0}', " ");
                }
            }
        }
        let mut special = HashMap::new();
        let mut max = 0;
        for (a, &p) in &pba {
            for (&o, &e) in self.elements(a).into_iter().flatten() {
                special.insert(p + o, e);
                max = max.max(p + o);
            }
        }
        while entry.len() as i32 <= max {
            entry.push(Vec::new());
        }
        (entry, pba, special)
    }

    fn page(&self, g: &mut Gui, top: LineData, words: &[(Tok, i32)], np: i32, pba: &HashMap<String, i32>) -> (Vec<Vec<Tok>>, Vec<String>, Option<LineData>) {
        let mut page: Vec<Vec<Tok>> = Vec::new();
        let mut ov = Some(top);
        let mut on_page: Vec<String> = Vec::new();
        let get_lines = |anchors: &[String]| self.lines_on(self.find(pba, np, anchors));
        while (page.len() as i32) < get_lines(&on_page) {
            let Some(cur) = ov.take() else { break };
            let viab = |anchors: &[String], page_len: usize| {
                let with: Vec<String> = on_page.iter().chain(anchors).cloned().collect();
                if !self.no_colliding(&with, np, pba) {
                    Viab::No
                } else if page_len as i32 + 1 > get_lines(&with) {
                    Viab::Alone
                } else {
                    Viab::Yes
                }
            };
            let len = page.len();
            let next = self.line(g, &cur, &|a| viab(a, len), words);
            let v = viab(&next.anchors, len);
            if v == Viab::Alone && !page.is_empty() || v == Viab::No {
                ov = Some(cur);
                break;
            }
            on_page.extend(next.anchors);
            if !page.is_empty() || !next.line.is_empty() {
                page.push(next.line);
            }
            ov = next.next;
            if ov.as_ref().is_some_and(|o| o.new_page) {
                break;
            }
        }
        while page.last().is_some_and(|l| l.iter().all(|t| jtrim(&t.text).is_empty())) {
            page.pop();
        }
        (page, on_page, ov)
    }

    fn line(&self, g: &mut Gui, last: &LineData, viab: &dyn Fn(&[String]) -> Viab, words: &[(Tok, i32)]) -> Line {
        let mut pos = last.first;
        let mut anchors: Vec<String> = Vec::new();
        let mut toks: Vec<(Tok, i32)> = Vec::new();
        let mut cur = 0;
        if !last.overflow.text.is_empty() {
            let w = width(g, &last.overflow.text);
            toks.push((last.overflow.clone(), w));
            cur = w;
        }
        while pos < words.len() && (cur == 0 || cur + words[pos].1 <= PAGE_W) {
            let (t, w) = &words[pos];
            if t.text == "<np>" {
                return line_with(toks, pos + 1, true, anchors, Tok::plain(""));
            }
            if is_linebreak(&t.text) {
                return line_with(toks, pos + 1, false, anchors, Tok::plain(""));
            }
            if t.text.starts_with("<&") && t.text.ends_with('>') && t.text.len() >= 3 {
                let a = t.text[2..t.text.len() - 1].to_string();
                let mut with = anchors.clone();
                with.push(a.clone());
                let allowed = viab(&with);
                if allowed == Viab::Alone && cur == 0 && anchors.is_empty() {
                    return line_with(Vec::new(), pos + 1, true, vec![a], Tok::plain(""));
                }
                if allowed != Viab::Yes {
                    return line_with(toks, pos, true, anchors, Tok::plain(""));
                }
                anchors.push(a);
            } else if !t.is_ws() || cur != 0 {
                toks.push((t.clone(), *w));
                cur += w;
            }
            pos += 1;
        }
        cur = remove_end_ws(g, &mut toks, cur);
        if cur > PAGE_W
            && let Some((last_t, last_w)) = toks.last().cloned()
        {
            let trim_to = PAGE_W - (cur - last_w);
            let mut up = String::new();
            for c in last_t.text.chars() {
                if width(g, &up) >= trim_to {
                    break;
                }
                up.push(c);
            }
            let rest = last_t.text[up.len()..].to_string();
            let overflow = last_t.with(rest);
            *toks.last_mut().unwrap() = (last_t.with(up), trim_to);
            return line_with(toks, pos, false, anchors, overflow);
        }
        if pos < words.len() {
            line_with(toks, pos, false, anchors, Tok::plain(""))
        } else {
            Line { line: toks.into_iter().map(|t| t.0).collect(), next: None, anchors }
        }
    }
}

/// removeEndWhitespace：去掉行尾的空白，最后一段去掉尾巴上的空白（格式码挪到最后）。返回的宽度不算最后一段变短的部分（原版如此）。
fn remove_end_ws(g: &mut Gui, toks: &mut Vec<(Tok, i32)>, mut total: i32) -> i32 {
    while toks.last().is_some_and(|t| t.0.is_ws()) {
        total -= toks.pop().unwrap().1;
    }
    if let Some((t, _)) = toks.last().cloned() {
        let mut new = jtrim(&t.text).to_string();
        let mut post = String::new();
        loop {
            let c: Vec<char> = new.chars().collect();
            if c.len() < 2 || c[c.len() - 2] != '§' {
                break;
            }
            let tail: String = c[c.len() - 2..].iter().collect();
            post.insert_str(0, &tail);
            new = jtrim(&c[..c.len() - 2].iter().collect::<String>()).to_string();
        }
        new += &post;
        if new != t.text {
            let w = width(g, &new);
            *toks.last_mut().unwrap() = (t.with(new), w);
        }
    }
    total
}

/// links.Link 的构造：文字在空格后面断开，每截前面加 §o§n，最后一截后面加 §r。
fn link_parts(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        cur.push(c);
        if c == ' ' {
            parts.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() || parts.is_empty() {
        parts.push(cur);
    }
    let mut out: Vec<String> = parts.into_iter().map(|p| format!("§o§n{p}")).collect();
    if let Some(l) = out.last_mut() {
        l.push_str("§r");
    }
    out
}

/// 手册里的物品名：blueprint#类别 = 那张蓝图。
fn stack_of(name: &str) -> Option<Stack> {
    match name.strip_prefix("blueprint#") {
        Some(cat) => sim::tech::workbench::blueprint(cat),
        None => Stack::named(name, 1),
    }
}

fn entry_name(target: &str) -> &str {
    target.strip_prefix("immersiveengineering:").unwrap_or(target)
}

/// font.split：按宽度折行（空格处优先断）。
fn wrap(g: &mut Gui, s: &str, w: i32) -> Vec<String> {
    let mut out = Vec::new();
    let mut line = String::new();
    for c in s.chars() {
        line.push(c);
        if width(g, &line) > w && line.chars().count() > 1 {
            let cut = match line.rfind(' ') {
                Some(i) if i > 0 && c != ' ' => i,
                _ => line.len() - c.len_utf8(),
            };
            let rest = line[cut..].trim_start().to_string();
            line.truncate(cut);
            out.push(std::mem::replace(&mut line, rest));
        }
    }
    if !line.is_empty() || out.is_empty() {
        out.push(line);
    }
    out
}

impl Entry {
    /// ManualEntry.initBasic + ensureInitialized。
    fn build(&mut self, g: &mut Gui) {
        if self.built.is_some() {
            return;
        }
        // 正文里 \u{1}物品\u{2} 换成物品名
        let mut text = String::new();
        let mut rest = self.raw.text.replace("<br>", "\n");
        while let Some(i) = rest.find('\u{1}') {
            text.push_str(&rest[..i]);
            let after = &rest[i + 1..];
            let j = after.find('\u{2}').unwrap_or(after.len());
            let name = &after[..j];
            // #键 = 语言键（沉浸原油油藏页的流体名）
            match name.strip_prefix('#') {
                Some(k) => text.push_str(&g.tr(k)),
                None => text.push_str(&reg().item(name).map_or_else(|| name.to_string(), |id| g.item_name(id))),
            }
            rest = after.get(j + 1..).unwrap_or("").to_string();
        }
        text.push_str(&rest);
        // EntryWithLinks
        let mut links = Vec::new();
        let mut words: Vec<(Tok, i32)> = Vec::new();
        let mut anchors = HashSet::from(["start".to_string()]);
        for t in split_ws(&text) {
            if t.starts_with("<link") && t.ends_with('>') {
                let seg: Vec<&str> = t[..t.len() - 1].split(';').collect();
                if seg.len() < 3 {
                    break;
                }
                let target = (seg[1] != "this").then(|| entry_name(seg[1]).to_string());
                let a = seg.get(3).copied().unwrap_or("start");
                let (anchor, offset) = match a.split_once('+') {
                    Some((x, o)) => (x.to_string(), o.parse().unwrap_or(0)),
                    None => (a.to_string(), 0),
                };
                links.push(LinkDef { target, anchor, offset });
                for p in link_parts(seg[2]) {
                    let w = width(g, &p);
                    words.push((Tok { text: p, link: Some(links.len() - 1) }, w));
                }
            } else {
                if t.starts_with("<&") && t.ends_with('>') && t.len() >= 3 {
                    anchors.insert(t[2..t.len() - 1].to_string());
                }
                let w = width(g, &t);
                words.push((Tok { text: t, link: None }, w));
            }
        }
        let els: Vec<Elem> = self.raw.els.iter().map(|v| elem(g, v)).collect();
        let px: Vec<i32> = els.iter().map(pixels).collect();
        let mut by_anchor: HashMap<String, BTreeMap<i32, usize>> = HashMap::from([("start".to_string(), BTreeMap::new())]);
        for (i, v) in self.raw.els.iter().enumerate() {
            let a = v["a"].as_str().unwrap_or("start").to_string();
            let o = v["o"].as_i64().unwrap_or(0) as i32;
            by_anchor.entry(a).or_default().insert(o, i);
        }
        let sp = Splitter { by_anchor: &by_anchor, px: &px };
        let (pages, pba, special) = sp.split(g, &words);
        let pages = pages.into_iter().enumerate().map(|(i, lines)| PageText { lines, special: special.get(&(i as i32)).copied() }).collect();
        self.built = Some(Built { pages, by_anchor: pba, anchors, links, els });
    }
}

/// 特殊元素（导出工具给的样子 → 能画的东西）。
fn elem(g: &mut Gui, v: &Value) -> Elem {
    let stacks = |l: &Value| -> Vec<Stack> { l.as_array().into_iter().flatten().filter_map(|n| n.as_str().and_then(stack_of)).collect() };
    match v["k"].as_str().unwrap_or("") {
        "rec" => {
            let rows: Vec<RecRow> = v["rows"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| RecRow {
                    nav: r["nav"].as_i64().map(|n| n as i32),
                    pages: r["pages"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|p| RecPage {
                            ar: [p["ar"][0].as_i64().unwrap_or(0) as i32, p["ar"][1].as_i64().unwrap_or(0) as i32],
                            st: p["st"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|s| PStack { x: s[0].as_i64().unwrap_or(0) as i32, y: s[1].as_i64().unwrap_or(0) as i32, list: stacks(&s[2]), label: s[3].as_str().unwrap_or("").to_string() })
                                .collect(),
                        })
                        .collect(),
                })
                .collect();
            let n = rows.len();
            Elem::Rec { ie: v["ie"].as_bool().unwrap_or(false), px: v["px"].as_i64().unwrap_or(0) as i32, rows, page: vec![0; n] }
        }
        "items" => Elem::Items(Items::new(stacks(&v["items"]))),
        "img" => {
            let imgs: Vec<(String, i32, i32, i32, i32)> = v["imgs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|i| (i[0].as_str().unwrap_or("").to_string(), i[1].as_i64().unwrap_or(0) as i32, i[2].as_i64().unwrap_or(0) as i32, i[3].as_i64().unwrap_or(0) as i32, i[4].as_i64().unwrap_or(0) as i32))
                .collect();
            let size = imgs.iter().map(|i| i.4 + 5).sum();
            Elem::Img { imgs, size }
        }
        // ManualElementTable 直接给的行（沉浸原油火炬塔能烧的液体）：#键 = 语言键
        "table" if v["plain"].is_array() => {
            let cell = |g: &mut Gui, c: &Value| {
                let t = c.as_str().unwrap_or("");
                t.strip_prefix('#').map_or_else(|| t.to_string(), |k| g.tr(k))
            };
            let rows: Vec<[String; 2]> = v["plain"].as_array().into_iter().flatten().map(|r| [cell(g, &r[0]), cell(g, &r[1])]).collect();
            let bar = rows.iter().map(|r| width(g, &r[0])).max().unwrap_or(0).max(0);
            let off = vec![bar + 8];
            let mut height = 0;
            for r in &rows {
                let w = (PAGE_W - off[0]).max(10);
                height += wrap(g, &r[1], w).len() as i32 * (LINE + 1);
            }
            Elem::Table { rows, off, height }
        }
        "table" => {
            // IEManual.formatToTable_ItemIntMap：按名字排（TreeMap，同名后来的算）、再按数值稳定排序，“数值 单位”
            let unit = v["unit"].as_str().unwrap_or("");
            let rev = v["rev"].as_bool().unwrap_or(false);
            let mut map: BTreeMap<String, i64> = BTreeMap::new();
            for r in v["rows"].as_array().into_iter().flatten() {
                let n = r[1].as_str().unwrap_or("");
                // 咱们没有的方块（下界的）不列：原版只列存在的 ThermoelectricSource
                let name = if r[0] == "i" {
                    let Some(id) = reg().item(n) else { continue };
                    g.item_name(id)
                } else {
                    g.tr(n)
                };
                map.insert(name, r[2].as_i64().unwrap_or(0));
            }
            let mut list: Vec<(String, i64)> = map.into_iter().collect();
            if rev {
                list.reverse();
            }
            list.sort_by_key(|e| e.1);
            let rows: Vec<[String; 2]> = list.into_iter().map(|(n, v)| [n, format!("{v} {unit}")]).collect();
            // recalculateLayout：一根竖线，第二列从最宽的名字后 8 像素开始
            let bar = rows.iter().map(|r| width(g, &r[0])).max().unwrap_or(0).max(0);
            let off = vec![bar + 8];
            let mut height = 0;
            for r in &rows {
                let w = (PAGE_W - off[0]).max(10);
                height += wrap(g, &r[1], w).len() as i32 * (LINE + 1);
            }
            Elem::Table { rows, off, height }
        }
        "mb" => Elem::Mb(Box::new(Mb::new(v))),
        _ => Elem::Img { imgs: Vec::new(), size: 0 },
    }
}

fn pixels(e: &Elem) -> i32 {
    match e {
        Elem::Rec { px, .. } => *px,
        Elem::Items(i) => i.y_off,
        Elem::Img { size, .. } => *size,
        Elem::Table { height, .. } => *height,
        Elem::Mb(m) => m.y_off,
    }
}

/// isAbove：除了表格都在字上面。
fn above(e: &Elem) -> bool {
    !matches!(e, Elem::Table { .. })
}

// ---------------- 界面 ----------------

/// ClickableList。
#[derive(Default)]
struct List {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    per_page: usize,
    nodes: Vec<usize>,
    titles: Vec<String>,
    offset: usize,
    max_offset: usize,
    visible: bool,
}

impl List {
    fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h, per_page: ((h - 8) / LINE) as usize, visible: true, ..Self::default() }
    }

    fn over(&self, mx: f32, my: f32) -> bool {
        self.visible && mx >= self.x as f32 && my >= self.y as f32 && mx < (self.x + self.w) as f32 && my < (self.y + self.h) as f32
    }

    fn selected(&self, mx: f32, my: f32) -> Option<usize> {
        if !self.over(mx, my) {
            return None;
        }
        let i = ((my - self.y as f32) / LINE as f32).floor() as usize;
        (i < self.per_page.min(self.nodes.len())).then(|| self.nodes.get(self.offset + i).copied()).flatten()
    }
}

#[derive(Clone)]
enum Act {
    Back,
    RecPrev(usize, usize),
    RecNext(usize, usize),
    Play(usize),
    Up(usize),
    Down(usize),
    Formed(usize),
}

#[derive(Clone)]
enum Kind {
    /// GuiButtonManualLink：同一个链接的几截一起亮。
    Link { group: usize, to: Option<(String, String, i32)>, text: String },
    /// GuiButtonManualNavigation。
    Nav { ty: i32, act: Act },
}

#[derive(Clone)]
struct Btn {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    kind: Kind,
}

impl Btn {
    fn nav(x: i32, y: i32, w: i32, h: i32, ty: i32, act: Act) -> Self {
        let (w, h) = if ty >= 4 { (10, 10) } else { (w.min(if ty < 2 { 16 } else { 10 }), h.min(if ty < 2 { 10 } else { 16 })) };
        Self { x, y, w, h, kind: Kind::Nav { ty, act } }
    }

    fn over(&self, mx: f32, my: f32) -> bool {
        mx >= self.x as f32 && my >= self.y as f32 && mx < (self.x + self.w) as f32 && my < (self.y + self.h) as f32
    }
}

pub struct Manual {
    nodes: Vec<Node>,
    leaf_of: HashMap<String, usize>,
    cats: HashMap<String, String>,
    entries: HashMap<String, Entry>,
    links: HashMap<String, (String, String, i32)>,
    cur: usize,
    page: usize,
    /// previousSelectedEntry：(条目, 锚点, 往后几页)。
    prev: Vec<(String, String, i32)>,
    /// 手册自己的界面缩放、屏幕在手册坐标下多大、左上角。
    k: u32,
    size: (i32, i32),
    left: i32,
    top: i32,
    inited: bool,
    buttons: Vec<Btn>,
    back: Option<Btn>,
    list: List,
    sugg: List,
    search: Option<Edit>,
    last_click: Option<[f32; 2]>,
    last_drag: Option<[f32; 2]>,
    down: bool,
    highlighted: Option<Stack>,
    tips: Vec<(Vec<(String, u32)>, f32, f32, bool)>,
    field: Option<[f32; 4]>,
    test: Option<(String, String)>,
}

impl Manual {
    pub fn new() -> Self {
        let j: Value = serde_json::from_str(include_str!("../data/ie_manual.json")).expect("ie_manual.json 坏了");
        let mut nodes = vec![Node { name: "manual".into(), leaf: false, parent: None, kids: Vec::new() }];
        let mut leaf_of = HashMap::new();
        fn add(nodes: &mut Vec<Node>, leaf_of: &mut HashMap<String, usize>, parent: usize, list: &Value) {
            for n in list.as_array().into_iter().flatten() {
                let i = nodes.len();
                if let Some(e) = n["e"].as_str() {
                    nodes.push(Node { name: e.into(), leaf: true, parent: Some(parent), kids: Vec::new() });
                    leaf_of.insert(e.to_string(), i);
                    nodes[parent].kids.push(i);
                } else if let Some(c) = n["c"].as_str() {
                    nodes.push(Node { name: c.into(), leaf: false, parent: Some(parent), kids: Vec::new() });
                    nodes[parent].kids.push(i);
                    add(nodes, leaf_of, i, &n["k"]);
                }
            }
        }
        add(&mut nodes, &mut leaf_of, 0, &j["tree"]);
        let cats = j["cats"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect();
        let entries = j["entries"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| {
                let raw = Raw {
                    title: v["t"].as_str().unwrap_or("").into(),
                    sub: v["s"].as_str().unwrap_or("").into(),
                    text: v["x"].as_str().unwrap_or("").into(),
                    els: v["e"].as_array().cloned().unwrap_or_default(),
                };
                (k.clone(), Entry { raw, built: None })
            })
            .collect();
        let links = j["links"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), (v[0].as_str().unwrap_or("").to_string(), v[1].as_str().unwrap_or("start").to_string(), v[2].as_i64().unwrap_or(0) as i32)))
            .collect();
        Self {
            nodes,
            leaf_of,
            cats,
            entries,
            links,
            cur: 0,
            page: 0,
            prev: Vec::new(),
            k: 1,
            size: (0, 0),
            left: 0,
            top: 0,
            inited: false,
            buttons: Vec::new(),
            back: None,
            list: List::default(),
            sugg: List::default(),
            search: None,
            last_click: None,
            last_drag: None,
            down: false,
            highlighted: None,
            tips: Vec::new(),
            field: None,
            test: None,
        }
    }

    /// 截图用：直接翻到某篇的某页（页可以写锚点名）；formed = 多方块显示成形后的样子，still = 不动、显示全部。
    pub fn open_at(&mut self, entry: &str, page: &str, flags: &str) {
        if let Some(&n) = self.leaf_of.get(entry) {
            self.cur = n;
            self.page = page.parse().unwrap_or(0);
            self.inited = false;
            self.test = Some((page.to_string(), flags.to_string()));
        }
    }

    /// 重新打开（ManualScreen.lastActiveManual 再 init 一次）。
    pub fn reopen(&mut self) {
        self.inited = false;
        self.last_click = None;
        self.last_drag = None;
    }

    fn title(&self, n: usize) -> String {
        let node = &self.nodes[n];
        if node.leaf { self.entries.get(&node.name).map_or_else(String::new, |e| e.raw.title.clone()) } else { self.cats.get(&node.name).cloned().unwrap_or_else(|| node.name.clone()) }
    }

    fn cur_entry(&self) -> Option<&str> {
        let n = &self.nodes[self.cur];
        n.leaf.then_some(n.name.as_str())
    }

    fn built(&mut self, g: &mut Gui, name: &str) -> Option<&mut Built> {
        let e = self.entries.get_mut(name)?;
        e.build(g);
        e.built.as_mut()
    }

    /// showNodeInList：分类里至少有一篇。
    fn shown(&self, n: usize) -> bool {
        let node = &self.nodes[n];
        node.leaf || node.kids.iter().any(|&k| self.shown(k))
    }

    /// ManualInstance.getGuiRescale + Window.calculateScale(…, true)：手册固定用 4 倍（太小的窗口往下降，单数往上取双数）。
    fn layout(&mut self, g: &Gui) {
        let (pw, ph) = ((g.size.0 * g.scale as f32).round() as u32, (g.size.1 * g.scale as f32).round() as u32);
        let calc = |max: u32| {
            let mut i = 1;
            while i != max && i < pw && i < ph && pw / (i + 1) >= 320 && ph / (i + 1) >= 240 {
                i += 1;
            }
            if i % 2 != 0 { i + 1 } else { i }
        };
        let k = calc(4.min(calc(0)));
        let size = (pw.div_ceil(k) as i32, ph.div_ceil(k) as i32);
        if k != self.k || size != self.size {
            self.inited = false;
        }
        self.k = k;
        self.size = size;
        self.left = (size.0 - X_SIZE) / 2;
        self.top = (size.1 - Y_SIZE) / 2;
        let f = k as f32 / g.scale as f32;
        self.field = Some([(self.left + 166) as f32 * f, (self.top + 78) as f32 * f, 120.0 * f, 12.0 * f]);
    }

    fn mouse(&self, g: &Gui) -> (f32, f32) {
        let f = g.scale as f32 / self.k as f32;
        ((g.mouse.0 * f).floor(), (g.mouse.1 * f).floor())
    }

    /// ManualScreen.init。
    fn init(&mut self, g: &mut Gui) {
        self.inited = true;
        self.buttons.clear();
        self.search = None;
        let (x, y) = (self.left + 32, self.top + 28);
        if let (Some((page, flags)), Some(name)) = (self.test.take(), self.cur_entry().map(String::from))
            && let Some(b) = self.built(g, &name)
        {
            let page = match page.parse::<usize>() {
                Ok(p) => p,
                Err(_) => b.by_anchor.get(&page).copied().unwrap_or(0).max(0) as usize,
            };
            if let Some(Elem::Mb(m)) = b.pages.get(page).and_then(|p| p.special).and_then(|e| b.els.get_mut(e)) {
                m.tick = !flags.contains("still") && !flags.contains("formed");
                m.completed = flags.contains("formed");
            }
            self.page = page;
        }
        if let Some(name) = self.cur_entry().map(String::from) {
            self.add_buttons(g, &name, x, y);
            self.list = List::default();
            self.sugg = List::default();
        } else {
            let kids: Vec<usize> = self.nodes[self.cur].kids.iter().copied().filter(|&k| self.shown(k)).collect();
            self.list = List::new(self.left + 40, self.top + 20, 100, 168);
            self.set_entries(true, kids);
            self.sugg = List::new(self.left + 180, self.top + 138, 100, 80);
            self.set_entries(false, Vec::new());
            self.sugg.visible = false;
            let mut e = Edit::new("", 17);
            e.color = 0xFFFF_FFFF;
            self.search = Some(e);
        }
        self.back = self.nodes[self.cur].parent.map(|_| Btn::nav(self.left + 24, self.top + 10, 10, 10, 0, Act::Back));
    }

    fn set_entries(&mut self, main: bool, nodes: Vec<usize>) {
        let titles: Vec<String> = nodes.iter().map(|&n| self.title(n)).collect();
        let l = if main { &mut self.list } else { &mut self.sugg };
        l.max_offset = titles.len().saturating_sub(l.per_page);
        l.h = LINE * l.per_page.min(titles.len()) as i32;
        l.nodes = nodes;
        l.titles = titles;
    }

    /// ManualEntry.addButtons：链接按钮 + 特殊元素的按钮。
    fn add_buttons(&mut self, g: &mut Gui, name: &str, x: i32, y: i32) {
        let page = self.page;
        let Some(b) = self.built(g, name) else { return };
        let Some(p) = b.pages.get(page) else { return };
        let special_px = p.special.map_or(0, |e| pixels(&b.els[e]));
        // ManualUtils.addLinkButtons
        let mut parts: Vec<(usize, i32, i32, i32, String)> = Vec::new();
        let lines: Vec<Vec<Tok>> = p.lines.clone();
        let special = p.special;
        let link_defs: Vec<(Option<String>, String, i32)> = b.links.iter().map(|l| (l.target.clone(), l.anchor.clone(), l.offset)).collect();
        for (li, line) in lines.iter().enumerate() {
            let mut upto = String::new();
            for t in line {
                if let Some(l) = t.link {
                    let bx = width(g, &upto);
                    let bw = width(g, &t.text);
                    parts.push((l, x + bx, y + special_px + li as i32 * LINE, bw, t.text.clone()));
                }
                upto.push_str(&t.text);
            }
        }
        let mut targets: HashMap<usize, Option<(String, String, i32)>> = HashMap::new();
        for &(l, ..) in &parts {
            if targets.contains_key(&l) {
                continue;
            }
            let (t, a, o) = &link_defs[l];
            let target = t.clone().unwrap_or_else(|| name.to_string());
            let ok = self.built(g, &target).is_some_and(|b| b.anchors.contains(a));
            targets.insert(l, ok.then(|| (target, a.clone(), *o)));
        }
        for (l, bx, by, bw, text) in parts {
            self.buttons.push(Btn { x: bx, y: by, w: bw, h: (LINE as f32 * 1.5) as i32, kind: Kind::Link { group: l, to: targets[&l].clone(), text } });
        }
        // 特殊元素的 onOpened
        let Some(e) = special else { return };
        let Some(b) = self.built(g, name) else { return };
        let mut add = Vec::new();
        match &b.els[e] {
            Elem::Rec { rows, .. } => {
                for (i, r) in rows.iter().enumerate() {
                    if let (Some(n), true) = (r.nav, r.pages.len() > 1) {
                        add.push(Btn::nav(x - 2, y + n, 8, 10, 0, Act::RecPrev(e, i)));
                        add.push(Btn::nav(x + 122 - 16, y + n, 8, 10, 1, Act::RecNext(e, i)));
                    }
                }
            }
            Elem::Mb(m) => {
                let f = !m.formed.is_empty();
                let ty = m.trans[1] as i32;
                add.push(Btn::nav(x + 4, y + ty - if f { 11 } else { 5 }, 10, 10, 4, Act::Play(e)));
                if m.h > 1 {
                    add.push(Btn::nav(x + 4, y + ty - if f { 14 } else { 8 } - 16, 10, 16, 3, Act::Up(e)));
                    add.push(Btn::nav(x + 4, y + ty + if f { 14 } else { 8 }, 10, 16, 2, Act::Down(e)));
                }
                if f {
                    add.push(Btn::nav(x + 4, y + ty + 1, 10, 10, 6, Act::Formed(e)));
                }
            }
            _ => {}
        }
        self.buttons.extend(add);
    }

    fn page_count(&mut self, g: &mut Gui, name: &str) -> usize {
        self.built(g, name).map_or(1, |b| b.pages.len().max(1))
    }

    /// ManualLink.getPage。
    fn link_page(&mut self, g: &mut Gui, to: &(String, String, i32)) -> usize {
        let Some(b) = self.built(g, &to.0) else { return 0 };
        let p = b.by_anchor.get(&to.1).copied().unwrap_or(0) + to.2;
        p.clamp(0, b.pages.len() as i32 - 1).max(0) as usize
    }

    /// ManualLink.changePage。
    fn change_page(&mut self, g: &mut Gui, to: (String, String, i32), push: bool) {
        if push && let Some(c) = self.cur_entry() {
            self.prev.push((c.to_string(), "start".into(), self.page as i32));
        }
        if let Some(&n) = self.leaf_of.get(&to.0) {
            self.cur = n;
        }
        self.page = self.link_page(g, &to);
        self.init(g);
    }

    fn link_tip(&mut self, g: &mut Gui, to: &Option<(String, String, i32)>) -> String {
        match to {
            Some(t) => {
                let page = self.link_page(g, t);
                let title = self.entries.get(&t.0).map_or("", |e| e.raw.title.as_str()).to_string();
                format!("§6  -> {title}, {}", page + 1)
            }
            None => "Invalid link".into(),
        }
    }

    fn go_back(&mut self, g: &mut Gui) {
        if self.nodes[self.cur].leaf
            && let Some(p) = self.prev.pop()
        {
            self.change_page(g, p, false);
        } else if let Some(s) = self.nodes[self.cur].parent {
            self.cur = s;
        }
    }

    /// updateSearch。
    fn update_search(&mut self, g: &mut Gui) {
        let Some(s) = self.search.as_ref().map(|e| e.text()) else { return };
        if jtrim(&s).is_empty() {
            self.sugg.visible = false;
            self.init(g);
            return;
        }
        let search = s.to_lowercase();
        let mut headers = Vec::new();
        let mut spell = Vec::new();
        let mut order = Vec::new();
        fn walk(m: &Manual, n: usize, out: &mut Vec<usize>) {
            out.push(n);
            for &k in &m.nodes[n].kids {
                walk(m, k, out);
            }
        }
        walk(self, 0, &mut order);
        for n in order {
            if !self.shown(n) {
                continue;
            }
            if self.title(n).to_lowercase().contains(&search) {
                headers.push(n);
            } else {
                spell.push(n);
            }
        }
        let mut corr: Vec<(i32, usize)> = spell.iter().filter_map(|&n| {
            let t = self.title(n);
            let d = spelling_distance(&search, &t);
            (!jtrim(&t).is_empty() && d < 4).then_some((d, n))
        }).collect();
        corr.sort_by_key(|c| c.0);
        let mut corr: Vec<usize> = corr.into_iter().map(|c| c.1).collect();
        for &n in &spell {
            if corr.contains(&n) || !self.nodes[n].leaf {
                continue;
            }
            let name = self.nodes[n].name.clone();
            if self.list_for_search(g, &name, &search) {
                headers.push(n);
                corr.push(n);
                break;
            }
        }
        self.set_entries(true, headers);
        if !corr.is_empty() {
            self.set_entries(false, corr.clone());
        }
        self.sugg.visible = !corr.is_empty();
    }

    /// ManualEntry.listForSearch：物品元素、IE 配方里有名字带这个词的东西。
    fn list_for_search(&mut self, g: &mut Gui, name: &str, search: &str) -> bool {
        let Some(e) = self.entries.get_mut(name) else { return false };
        e.build(g);
        let Some(b) = e.built.as_ref() else { return false };
        let mut ids: Vec<BlockId> = Vec::new();
        for el in &b.els {
            match el {
                Elem::Items(i) => ids.extend(i.stacks.iter().map(|s| s.id)),
                Elem::Rec { ie: true, rows, .. } => ids.extend(rows.iter().flat_map(|r| &r.pages).flat_map(|p| &p.st).flat_map(|s| &s.list).map(|s| s.id)),
                _ => {}
            }
        }
        ids.into_iter().any(|id| g.item_name(id).to_lowercase().contains(search))
    }

    // ---- 输入 ----

    /// 输入法候选框放哪（GUI 坐标，画的时候算好）。
    pub fn typing(&self) -> Option<[f32; 4]> {
        self.search.as_ref().and(self.field)
    }

    pub fn input(&mut self, g: &mut Gui, e: In, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        self.layout(g);
        if !self.inited {
            self.init(g);
        }
        let (mx, my) = self.mouse(g);
        match e {
            In::Move => {
                if self.down {
                    self.drag(g, mx, my);
                }
            }
            In::Up(_) => {
                self.down = false;
                self.last_click = None;
                self.last_drag = None;
            }
            In::Down(b, _) => {
                self.down = true;
                self.click(g, b, mx, my, out);
            }
            In::Wheel(d) => {
                // ClickableList.mouseScrolled（鼠标在列表上）
                for l in [&mut self.list, &mut self.sugg] {
                    if l.over(mx, my) {
                        if d < 0.0 && l.offset < l.max_offset {
                            l.offset += 1;
                        } else if d > 0.0 && l.offset > 0 {
                            l.offset -= 1;
                        }
                        break;
                    }
                }
                if d != 0.0 && let Some(name) = self.cur_entry().map(String::from) {
                    if d > 0.0 && self.page > 0 {
                        self.page -= 1;
                        self.init(g);
                    } else if d < 0.0 && self.page + 1 < self.page_count(g, &name) {
                        self.page += 1;
                        self.init(g);
                    }
                }
            }
            In::Key(code, text, shift, ctrl) => {
                if let Some(s) = self.search.as_mut() {
                    match s.key(code, text, shift, ctrl, paste) {
                        Reply::Ignored => {}
                        Reply::Copy(t) => out.push(Out::Copy(t)),
                        Reply::Cut(t) => {
                            out.push(Out::Copy(t));
                            self.update_search(g);
                        }
                        _ => self.update_search(g),
                    }
                }
            }
            In::Commit(t) => {
                if let Some(s) = self.search.as_mut() {
                    s.insert(t);
                    s.preedit.clear();
                    self.update_search(g);
                }
            }
            In::Preedit(t) => {
                if let Some(s) = self.search.as_mut() {
                    s.preedit = t.into();
                }
            }
            In::Release(_) => {}
        }
    }

    /// mouseClicked。
    fn click(&mut self, g: &mut Gui, b: u16, mx: f32, my: f32, out: &mut Vec<Out>) {
        let (rx, ry) = (mx - self.left as f32, my - self.top as f32);
        if b == 0
            && let Some(name) = self.cur_entry().map(String::from)
        {
            let n = self.page_count(g, &name);
            if self.page > 0 && rx > 32.0 && rx < 49.0 && ry > 179.0 && ry < 189.0 {
                self.page -= 1;
                self.init(g);
                return;
            }
            if self.page + 1 < n && rx > 135.0 && rx < 152.0 && ry > 179.0 && ry < 189.0 {
                self.page += 1;
                self.init(g);
                return;
            }
            if let Some(s) = self.highlighted {
                if let Some(l) = self.links.get(s.name()).cloned() {
                    self.change_page(g, l, true);
                }
                return;
            }
        } else if b == 1 {
            if self.search.as_ref().is_some_and(|s| !s.text().is_empty()) {
                // 清空搜索（下面重新 init 时换一个空的输入框）
            } else {
                self.go_back(g);
                if !self.nodes[self.cur].leaf {
                    self.page = 0;
                }
            }
            self.init(g);
            return;
        }
        self.last_click = Some([rx, ry]);
        if b != 0 {
            return;
        }
        // 子控件（按加入的顺序）：叶子页 = 页面按钮、返回；目录页 = 两个列表、返回
        for main in [true, false] {
            let l = if main { &self.list } else { &self.sugg };
            if let Some(n) = l.selected(mx, my) {
                out.push(Out::Sound("ui.button.click"));
                self.prev.clear();
                self.cur = n;
                self.init(g);
                return;
            }
        }
        let hit = self.buttons.iter().position(|b| b.over(mx, my));
        if let Some(i) = hit {
            out.push(Out::Sound("ui.button.click"));
            let kind = self.buttons[i].kind.clone();
            match kind {
                Kind::Link { to, .. } => {
                    if let Some(t) = to {
                        self.change_page(g, t, true);
                    }
                }
                Kind::Nav { act, .. } => self.press(g, i, act),
            }
            return;
        }
        if self.back.as_ref().is_some_and(|b| b.over(mx, my)) {
            out.push(Out::Sound("ui.button.click"));
            self.press(g, usize::MAX, Act::Back);
        }
    }

    fn elem_mut(&mut self, g: &mut Gui, e: usize) -> Option<&mut Elem> {
        let name = self.cur_entry()?.to_string();
        self.built(g, &name)?.els.get_mut(e)
    }

    fn press(&mut self, g: &mut Gui, i: usize, act: Act) {
        match act {
            Act::Back => {
                self.go_back(g);
                self.page = 0;
                self.init(g);
            }
            Act::RecPrev(e, r) | Act::RecNext(e, r) => {
                let fwd = matches!(act, Act::RecNext(..));
                if let Some(Elem::Rec { rows, page, .. }) = self.elem_mut(g, e) {
                    let n = rows.get(r).map_or(0, |r| r.pages.len());
                    if n > 0 {
                        page[r] = if fwd { (page[r] + 1) % n } else { (page[r] + n - 1) % n };
                    }
                }
            }
            Act::Play(e) => {
                if let Some(Elem::Mb(m)) = self.elem_mut(g, e) {
                    m.tick = !m.tick;
                    m.last_step = None;
                }
                if let Some(Kind::Nav { ty, .. }) = self.buttons.get_mut(i).map(|b| &mut b.kind) {
                    *ty = if *ty == 4 { 5 } else { 4 };
                }
            }
            Act::Up(e) => {
                if let Some(Elem::Mb(m)) = self.elem_mut(g, e) {
                    m.set_show_layer((m.show_layer + 1).min(m.h - 1));
                }
            }
            Act::Down(e) => {
                if let Some(Elem::Mb(m)) = self.elem_mut(g, e) {
                    m.set_show_layer((m.show_layer - 1).max(-1));
                }
            }
            Act::Formed(e) => {
                if let Some(Elem::Mb(m)) = self.elem_mut(g, e) {
                    m.completed = !m.completed;
                }
            }
        }
    }

    /// mouseDragged → ManualElementMultiblock.mouseDragged：按着拖动转结构。
    fn drag(&mut self, g: &mut Gui, mx: f32, my: f32) {
        let Some([cx, cy]) = self.last_click else { return };
        let Some(name) = self.cur_entry().map(String::from) else { return };
        let (rx, ry) = (mx - self.left as f32, my - self.top as f32);
        let [lx, ly] = self.last_drag.unwrap_or([rx, ry]);
        let page = self.page;
        if let Some(b) = self.built(g, &name)
            && let Some(e) = b.pages.get(page).and_then(|p| p.special)
            && let Some(Elem::Mb(m)) = b.els.get_mut(e)
            && (40.0..144.0).contains(&cx)
            && (20.0..164.0).contains(&rx)
            && (30.0..130.0).contains(&cy)
            && (30.0..180.0).contains(&ry)
        {
            let (dx, dy) = (rx - lx, ry - ly);
            let axis = Vec3::new(dy * 0.8, dx * 80.0 / 104.0, 0.0);
            if axis.length_squared() >= 0.001 {
                let r = Mat4::from_quat(Quat::from_axis_angle(axis.normalize(), axis.length().to_radians()));
                m.rot = r * m.rot;
            }
        }
        self.last_drag = Some([rx, ry]);
    }

    // ---- 画 ----

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &Inventory) {
        self.layout(g);
        if !self.inited {
            self.init(g);
        }
        let (mx, my) = self.mouse(g);
        let (old_cs, old_gs, old_size) = (cv.scale, g.scale, g.size);
        cv.scale = self.k as f32;
        g.scale = self.k;
        g.size = (self.size.0 as f32, self.size.1 as f32);
        self.tips.clear();
        self.paint(g, cv, inv, mx, my);
        for (lines, x, y, item) in std::mem::take(&mut self.tips) {
            tooltip(g, cv, &lines, x, y, item);
        }
        cv.scale = old_cs;
        g.scale = old_gs;
        g.size = old_size;
    }

    fn nav_draw(g: &mut Gui, cv: &mut Canvas, b: &Btn, mx: f32, my: f32) {
        let Kind::Nav { ty, .. } = b.kind else { return };
        let (w, h) = (b.w, b.h);
        let u = if ty == 5 {
            46
        } else if ty == 4 || ty == 6 {
            36
        } else {
            (if ty < 2 { 0 } else if ty < 3 { 16 } else { 26 }) + if ty > 1 { 10 - w } else if ty == 1 { 16 - w } else { 0 }
        };
        let v = 216
            + match ty {
                0 => 0,
                1 => 10,
                2 => 16 - h,
                3 => 0,
                4 | 5 => 10,
                _ => 0,
            }
            + if b.over(mx, my) { 20 } else { 0 };
        if let Some(r) = g.tex(TEX) {
            cv.blit_sub(r, b.x as f32, b.y as f32, w as f32, h as f32, u as f32, v as f32, w as f32, h as f32, 0xFFFF_FFFF);
        }
    }

    fn paint(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &Inventory, mx: f32, my: f32) {
        let Some(tex) = g.tex(TEX) else { return };
        let (gl, gt) = (self.left as f32, self.top as f32);
        let blit = |cv: &mut Canvas, x: f32, y: f32, u: f32, v: f32, w: f32, h: f32| cv.blit_sub(tex, x, y, w, h, u, v, w, h, 0xFFFF_FFFF);
        // renderBackground
        blit(cv, gl, gt, 0.0, 0.0, X_SIZE as f32, Y_SIZE as f32);
        if let Some(s) = &self.search {
            let l = s.text().chars().count() as f32 * 6.0;
            if l > 20.0 {
                blit(cv, gl + 166.0, gt + 74.0, 136.0 + (120.0 - l), 238.0, l, 18.0);
            }
            if self.sugg.visible {
                let h = self.sugg.h as f32;
                let w = 76.0;
                blit(cv, gl + 174.0, gt + 100.0, 214.0, 212.0, 16.0, 26.0);
                blit(cv, gl + 174.0, gt + 116.0, 230.0, 212.0, 16.0, 16.0);
                blit(cv, gl + 174.0, gt + 132.0 + h, 230.0, 228.0, 16.0, 10.0);
                blit(cv, gl + 190.0 + w, gt + 116.0, 246.0, 212.0, 10.0, 16.0);
                blit(cv, gl + 190.0 + w, gt + 132.0 + h, 246.0, 228.0, 10.0, 10.0);
                // 中间一行一列拉长（原版逐像素画，效果一样）
                blit_stretch(cv, tex, gl + 174.0, gt + 132.0, 16.0, h, 230.0, 228.0, 16.0, 1.0);
                blit_stretch(cv, tex, gl + 190.0, gt + 132.0, w, h, 246.0, 228.0, 1.0, 1.0);
                blit_stretch(cv, tex, gl + 190.0 + w, gt + 132.0, 10.0, h, 246.0, 228.0, 10.0, 1.0);
                blit_stretch(cv, tex, gl + 190.0, gt + 116.0, w, 16.0, 246.0, 212.0, 1.0, 16.0);
                blit_stretch(cv, tex, gl + 190.0, gt + 132.0 + h, w, 10.0, 246.0, 228.0, 1.0, 10.0);
            }
        }
        // 控件：列表、返回按钮
        if self.search.is_some() {
            self.draw_list(g, cv, true, mx, my);
            if self.sugg.visible {
                self.draw_list(g, cv, false, mx, my);
            }
        }
        if let Some(b) = self.back.clone() {
            Self::nav_draw(g, cv, &b, mx, my);
        }
        let center = gl + (X_SIZE / 2) as f32;
        let centered = |g: &mut Gui, cv: &mut Canvas, s: &str, y: f32, c: u32, shadow: bool| {
            let w = width(g, s) as f32;
            g.font.draw_fmt(cv, &mut g.atlas, s, (center - w / 2.0).floor(), (y - 4.5).floor(), c, shadow, true);
        };
        if let Some(name) = self.cur_entry().map(String::from) {
            let n = self.page_count(g, &name);
            let (rx, ry) = (mx - gl, my - gt);
            let b0 = rx > 32.0 && rx < 49.0 && ry > 179.0 && ry < 189.0;
            let b1 = rx > 135.0 && rx < 152.0 && ry > 179.0 && ry < 189.0;
            if self.page > 0 {
                blit(cv, gl + 32.0, gt + 179.0, 0.0, if b0 { 236.0 } else { 216.0 }, 16.0, 10.0);
            }
            if self.page + 1 < n {
                blit(cv, gl + 136.0, gt + 179.0, 0.0, if b1 { 246.0 } else { 226.0 }, 16.0, 10.0);
            }
            let (title, sub) = self.entries.get(&name).map(|e| (e.raw.title.clone(), e.raw.sub.clone())).unwrap_or_default();
            centered(g, cv, &format!("§l{title}"), gt + 14.0, TITLE, true);
            centered(g, cv, &sub, gt + 22.0, TITLE, true);
            centered(g, cv, &format!("§l{}", self.page + 1), gt + 183.0, PAGENUM, false);
            self.render_page(g, cv, inv, &name, gl + 32.0, gt + 28.0, mx, my);
        } else {
            let t = self.title(self.cur);
            centered(g, cv, &format!("§l{t}"), gt + 12.0, TITLE, true);
        }
        if let Some(s) = self.search.as_mut() {
            s.draw_bare(g, cv, [gl + 166.0 - 4.0, gt + 78.0, 128.0, 8.0], true, "");
            if self.sugg.visible {
                g.font.draw_fmt(cv, &mut g.atlas, "It looks like you meant:", gl + 180.0, gt + 128.0, TEXT, true, true);
            }
        }
        // 页面按钮：链接（指着时这一个链接的几截都亮）、翻配方 / 多方块的按钮
        let hover_group = self.buttons.iter().find(|b| b.over(mx, my)).and_then(|b| if let Kind::Link { group, .. } = b.kind { Some(group) } else { None });
        for b in self.buttons.clone() {
            match &b.kind {
                Kind::Link { group, text, to } => {
                    if Some(*group) == hover_group {
                        g.font.draw_fmt(cv, &mut g.atlas, text, b.x as f32, b.y as f32, HIGHLIGHT, false, true);
                        if b.over(mx, my) {
                            let t = self.link_tip(g, to);
                            self.tips.push((vec![(t, 0xFFFF_FFFF)], mx + 8.0, my + 4.0, false));
                        }
                    }
                }
                Kind::Nav { .. } => Self::nav_draw(g, cv, &b, mx, my),
            }
        }
    }

    fn draw_list(&mut self, g: &mut Gui, cv: &mut Canvas, main: bool, mx: f32, my: f32) {
        let tex = g.tex(TEX);
        let l = if main { &self.list } else { &self.sugg };
        let over = l.over(mx, my);
        let n = l.titles.len();
        for i in 0..l.per_page.min(n) {
            let hov = over && my - l.y as f32 >= (i as i32 * LINE) as f32 && my - (l.y as f32) < ((i as i32 + 1) * LINE) as f32;
            let col = if hov { HIGHLIGHT } else { TEXT };
            let j = (l.offset + i).min(n - 1);
            let (x, y) = (l.x as f32, (l.y + i as i32 * LINE) as f32);
            let cat = !self.nodes[l.nodes[j]].leaf;
            if cat && let Some(r) = tex {
                cv.blit_sub(r, x, y, 5.0, 10.0, 11.0, if hov { 246.0 } else { 226.0 }, 5.0, 10.0, 0xFFFF_FFFF);
            }
            let t = l.titles[j].clone();
            g.font.draw_fmt(cv, &mut g.atlas, &t, x + if cat { 7.0 } else { 0.0 }, y, col, false, true);
        }
        if l.max_offset > 0 {
            let fh = LINE as f32;
            let total = l.max_offset as f32 * fh + l.h as f32;
            let top = l.offset as f32 * fh / total;
            let bottom = (l.offset as f32 * fh + l.h as f32) / total;
            let (ta, ba) = ((top * l.h as f32) as i32 as f32, (bottom * l.h as f32) as i32 as f32);
            let (x, y, w, h) = (l.x as f32, l.y as f32, l.w as f32, l.h as f32);
            cv.fill(x + w, y, x + w + 8.0, y + h, 452_984_832);
            cv.fill(x + w + 1.0, y + ta, x + w + 7.0, y + ba, 671_088_640);
        }
    }

    /// ManualEntry.renderPage。
    #[allow(clippy::too_many_arguments)]
    fn render_page(&mut self, g: &mut Gui, cv: &mut Canvas, inv: &Inventory, name: &str, x: f32, y: f32, mx: f32, my: f32) {
        let page = self.page;
        let k = self.k;
        let Some(b) = self.built(g, name) else { return };
        let Some(p) = b.pages.get(page) else { return };
        let lines: Vec<String> = p.lines.iter().map(|l| l.iter().map(|t| t.text.as_str()).collect()).collect();
        let special = p.special;
        let px = special.map_or(0, |e| pixels(&b.els[e]));
        let mut off_text = 0;
        let mut off_special = (lines.len() as i32 * LINE + 1 + PAGE_H - px) / 2;
        if special.is_none_or(|e| above(&b.els[e])) {
            off_text = px;
            off_special = 0;
        }
        for (i, l) in lines.iter().enumerate() {
            g.font.draw_fmt(cv, &mut g.atlas, l, x, y + (off_text + i as i32 * LINE) as f32, TEXT, false, true);
        }
        self.highlighted = None;
        let Some(e) = special else { return };
        let (rx, ry) = (mx - x, my - y);
        let (ox, oy) = (x, y + off_special as f32);
        let Some(b) = self.entries.get_mut(name).and_then(|e| e.built.as_mut()) else { return };
        let mut hl = None;
        let mut tips = Vec::new();
        match &mut b.els[e] {
            Elem::Rec { ie, rows, page, .. } => {
                for (ri, r) in rows.iter().enumerate() {
                    let Some(pg) = r.pages.get(page[ri]) else { continue };
                    for s in &pg.st {
                        cv.fill(ox + s.x as f32, oy + s.y as f32, ox + s.x as f32 + 16.0, oy + s.y as f32 + 16.0, SLOT_BG);
                    }
                    let _ = ie;
                    if let Some(t) = g.tex(TEX) {
                        cv.blit_sub(t, ox + pg.ar[0] as f32, oy + pg.ar[1] as f32, 16.0, 10.0, 0.0, 226.0, 16.0, 10.0, 0xFFFF_FFFF);
                    }
                    for s in &pg.st {
                        let Some(st) = s.now() else { continue };
                        let (sx, sy) = (ox + s.x as f32, oy + s.y as f32);
                        g.item(cv, st, sx, sy, 0.0);
                        if !s.label.is_empty() {
                            let w = g.text_width(&s.label);
                            g.text(cv, &s.label, sx + 17.0 - w, sy + 9.0, 0xFFFF_FFFF, true);
                        }
                        if rx >= s.x as f32 && rx < s.x as f32 + 16.0 && ry >= s.y as f32 && ry < s.y as f32 + 16.0 {
                            hl = Some(st);
                        }
                    }
                }
            }
            Elem::Items(it) => {
                let n = it.stacks.len() as i32;
                let sc = it.scale;
                let old = cv.xf;
                cv.xf = Some(glam::Affine2::from_scale(glam::Vec2::splat(sc)));
                let step = (18.0 * sc) as i32;
                for line in 0..it.lines {
                    let mut per = if line == it.lines - 1 {
                        it.last
                    } else if line % 2 == 0 {
                        it.long
                    } else {
                        it.short
                    };
                    if line == 0 && per > n {
                        per = n;
                    }
                    let w2 = per * step / 2;
                    for i in 0..per {
                        let item = line / 2 * it.combined + line % 2 * it.long + i;
                        if item >= n {
                            break;
                        }
                        let xx = 60 - w2 + (i as f32 * 18.0 * sc) as i32;
                        let yy = if it.lines < 2 { 4 } else { 0 } + line * step;
                        let s = it.stacks[item as usize];
                        let (ax, ay) = (ox + xx as f32, oy + yy as f32);
                        g.item(cv, Stack { count: 1, ..s }, (ax / sc).floor(), (ay / sc).floor(), 0.0);
                        if rx >= xx as f32 && rx < xx as f32 + 16.0 * sc && ry >= yy as f32 && ry < yy as f32 + 16.0 * sc {
                            hl = Some(s);
                        }
                    }
                }
                cv.xf = old;
            }
            Elem::Img { imgs, .. } => {
                let mut yo = 0.0;
                for (_, _, us, _, vs) in imgs.iter() {
                    let xo = (60 - us / 2) as f32;
                    let (us, vs) = (*us as f32, *vs as f32);
                    cv.gradient(ox + xo - 2.0, oy + yo - 2.0, ox + xo + us + 2.0, oy + yo + vs + 2.0, -1_398_964i32 as u32, -610_215i32 as u32);
                    cv.gradient(ox + xo - 1.0, oy + yo - 1.0, ox + xo + us + 1.0, oy + yo + vs + 1.0, -3_764_666i32 as u32, -4_290_492i32 as u32);
                    yo += vs + 5.0;
                }
                yo = 0.0;
                for (t, u, us, v, vs) in imgs.iter() {
                    let xo = (60 - us / 2) as f32;
                    if let Some(r) = g.tex(t) {
                        // 原版按 256×256 的贴图算 uv
                        let (fx, fy) = (r.w as f32 / 256.0, r.h as f32 / 256.0);
                        cv.blit_sub(r, ox + xo, oy + yo, *us as f32, *vs as f32, *u as f32 * fx, *v as f32 * fy, *us as f32 * fx, *vs as f32 * fy, 0xFFFF_FFFF);
                    }
                    yo += *vs as f32 + 5.0;
                }
            }
            Elem::Table { rows, off, .. } => {
                cv.fill(ox, oy - 2.0, ox + 120.0, oy - 1.0, HIGHLIGHT);
                let mut yo = 0;
                for r in rows.iter() {
                    let mut height = 0;
                    for (j, c) in r.iter().enumerate() {
                        let xx = if j > 0 { off[j - 1] } else { 0 };
                        let w = (PAGE_W - xx).max(10);
                        let ls = wrap(g, c, w);
                        for (i, l) in ls.iter().enumerate() {
                            g.font.draw_fmt(cv, &mut g.atlas, l, ox + xx as f32, oy + (yo + i as i32 * LINE) as f32, TEXT, false, true);
                        }
                        height = height.max(ls.len() as i32);
                    }
                    yo += height * (LINE + 1);
                }
                for &o in off.iter() {
                    cv.fill(ox + o as f32 - 4.0, oy - 4.0, ox + o as f32 - 3.0, oy + yo as f32, HIGHLIGHT);
                }
            }
            Elem::Mb(m) => {
                let now = Instant::now();
                match m.last_step {
                    None => m.last_step = Some(now),
                    Some(t) if m.tick && now.duration_since(t).as_millis() > 500 => {
                        m.step();
                        m.last_step = Some(now);
                    }
                    _ => {}
                }
                let key = (m.index, m.rot.to_cols_array(), m.completed, k);
                if m.drawn != Some(key) {
                    let (side, px) = m.raster(g, k as f32);
                    match m.img {
                        Some((s, r)) if s == side => g.atlas.update(r, px),
                        _ => m.img = Some((side, g.atlas.add_raw(side, side, px))),
                    }
                    m.drawn = Some(key);
                }
                if let Some((_, r)) = m.img {
                    let half = m.half();
                    cv.blit(r, ox + m.trans[0] - half, oy + m.trans[1] - half, half * 2.0, half * 2.0);
                }
                if !m.mats.is_empty() {
                    let qy = (m.y_off / 2 - 4) as f32;
                    g.font.draw_fmt(cv, &mut g.atlas, "?", ox + 116.0, oy + qy, TEXT, true, true);
                    if rx >= 116.0 && rx < 122.0 && ry >= qy && ry < qy + 8.0 {
                        tips.push((mats_tip(g, &m.mats, inv), mx, my, false));
                    }
                }
            }
        }
        if let Some(s) = hl {
            let mut lines = stack_lines(g, &s);
            if let Some(l) = self.links.get(s.name()).cloned() {
                let t = self.link_tip(g, &Some(l));
                lines.push((t, 0xFFFF_FFFF));
            }
            self.tips.push((lines, mx, my, true));
        }
        self.tips.extend(tips);
        self.highlighted = hl;
    }
}

/// checkMaterials：需要的材料（够了的打勾，数量补零对齐）。
fn mats_tip(g: &mut Gui, mats: &[(String, u32, Option<String>)], inv: &Inventory) -> Vec<(String, u32)> {
    let mut out = vec![(g.tr("desc.immersiveengineering.info.reqMaterial"), 0xFFFF_FFFFu32)];
    let all: Vec<Stack> = inv.items.iter().chain(inv.armor.iter()).chain(std::iter::once(&inv.offhand)).flatten().copied().collect();
    let has: Vec<bool> = mats
        .iter()
        .map(|(n, c, _)| {
            let Some(id) = reg().item(n) else { return false };
            let mut need = *c as i64;
            for s in &all {
                if s.id == id {
                    need -= s.count as i64;
                    if need <= 0 {
                        break;
                    }
                }
            }
            need <= 0
        })
        .collect();
    let any = has.iter().any(|&h| h);
    let max = mats.iter().map(|m| m.1.to_string().len()).max().unwrap_or(1).max(1);
    for ((n, c, key), h) in mats.iter().zip(has) {
        let name = match key {
            Some(k) => g.tr(k),
            None => reg().item(n).map_or_else(|| "???".to_string(), |id| g.item_name(id)),
        };
        let mark = if h {
            "§a✓ §r"
        } else if any {
            "   "
        } else {
            ""
        };
        out.push((format!("{mark}§7{c:0>max$}x §r{name}"), 0xFFFF_FFFF));
    }
    out
}

/// 把贴图里的一小块拉伸画满（原版逐像素重复画 1×1 的那一块）。
#[allow(clippy::too_many_arguments)]
fn blit_stretch(cv: &mut Canvas, r: Rect, x: f32, y: f32, w: f32, h: f32, u: f32, v: f32, uw: f32, vh: f32) {
    if w > 0.0 && h > 0.0 {
        cv.blit_sub(r, x, y, w, h, u, v, uw, vh, 0xFFFF_FFFF);
    }
}

/// ManualUtils.getSpellingDistanceBetweenStrings。
fn spelling_distance(query: &str, target: &str) -> i32 {
    let q = query.to_lowercase();
    let t = target.to_lowercase();
    let qw: Vec<Vec<char>> = q.split(' ').map(|w| w.chars().collect()).collect();
    let tw: Vec<Vec<char>> = t.split(' ').map(|w| w.chars().collect()).collect();
    let mut dist = 0;
    for (i, a) in qw.iter().enumerate() {
        let Some(b) = tw.get(i) else {
            dist += 1;
            continue;
        };
        let mut wd = 0i32;
        for c in 0..a.len() {
            if c >= b.len() {
                dist += 1;
            } else if a[c] != b[c] {
                wd += 1;
                if c > 0 && a[c - 1] == b[c] && a[c] == b[c - 1] {
                    wd -= 2;
                }
            }
        }
        if wd > 0 {
            wd += (b.len() as i32 - a.len() as i32).abs();
        }
        dist += wd;
    }
    dist
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_split() {
        assert_eq!(split_ws("ab  cd\r\nef<link;x;y z>g"), vec!["ab", "  ", "cd", "\r\n", "ef", "<link;x;y z>", "g"]);
        assert_eq!(link_parts(" 电气工程 "), vec!["§o§n ", "§o§n电气工程 §r"]);
        assert_eq!(spelling_distance("crushr", "crusher"), 2);
    }

    #[test]
    fn formatting_carry() {
        let t = |s: &str| (Tok::plain(s), 0);
        assert_eq!(formatting_at_end(&[t("§lab"), t("§ocd")]), "§l§o");
        assert_eq!(formatting_at_end(&[t("§lab§r")]), "");
        assert_eq!(formatting_at_end(&[t("§l§6x")]), "§6");
    }
}
