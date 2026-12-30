//! 摆设：沙发、吧台凳、桌子、吧台、人字梯、黑板、立牌、串灯、挂画、吊灯、香薰。

use modapi::building::sim::level::Event;
use modapi::building::sim::place::Edits;
use modapi::building::world::blocks::flag;
use modapi::dir::*;
use modapi::{AIR, Animate, BlockCtx, BlockId, BlockView, DVec3, IVec3, Identifier, InteractionResult, PlaceCtx, reg};
use serde::{Deserialize, Serialize};

use crate::blocks::{K, kind, wet};
use crate::hand::*;
use crate::net::Open;
use crate::table::{NS, block_name};

pub const DYES: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

/// 黑板、立牌上写的（TextBlockEntity）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Board {
    pub text: String,
    /// 0 左 1 中 2 右。
    pub align: u8,
    /// [`DYES`] 里第几个。
    pub color: u8,
    pub glow: bool,
    pub waxed: bool,
}

impl Default for Board {
    fn default() -> Self {
        Self { text: String::new(), align: 1, color: 0, glow: false, waxed: false }
    }
}

saved!(Board);

/// 南 0、西 90、北 180、东 270。
fn yaw(d: usize) -> f32 {
    match d {
        S => 0.0,
        W => 90.0,
        N => 180.0,
        _ => 270.0,
    }
}

// ---------------- 连成一排 ----------------

/// 根据四个方向连没连上定形状（IConnectionBlock.getConnectionType）。
fn conn_type(l: bool, r: bool, fl: bool, fr: bool) -> &'static str {
    match (l, r) {
        (true, true) => "middle",
        _ if fl => if r { "left" } else { "right_corner" },
        _ if fr => if l { "right" } else { "left_corner" },
        (true, _) => "right",
        (_, true) => "left",
        _ => "single",
    }
}

/// IConnectionBlock：facing 朝 f 的这一格现在该是什么连接（左右、斜前方的同类连成一排或拐角）。
fn connection(v: &BlockView, id: BlockId, p: IVec3, f: usize) -> &'static str {
    let k = kind(id);
    let same = |s: BlockId| kind(s) == k;
    let conn = |s: BlockId| reg().get(s, "connection").unwrap_or("single");
    let (ls, rs, fs) = (v.get(p + vec(cw(f))), v.get(p + vec(ccw(f))), v.get(p + vec(f)));
    let l = same(ls) && if facing_of(ls) == ccw(f) { matches!(conn(ls), "single" | "right" | "right_corner") } else { facing_of(ls) == f };
    let r = same(rs) && if facing_of(rs) == cw(f) { matches!(conn(rs), "single" | "left" | "left_corner") } else { facing_of(rs) == f };
    let fl = same(fs) && facing_of(fs) == cw(f) && conn(fs) != "left_corner";
    let fr = same(fs) && facing_of(fs) == ccw(f) && conn(fs) != "right_corner";
    conn_type(l, r, fl, fr)
}

/// TableBlock.checkIfShouldLink。
fn table_links(s: BlockId, axis_name: &str) -> bool {
    kind(s) == K::Table && (!reg().is(s, "axis", axis_name) || num(s, "position") == 0)
}

/// TableBlock.checkEastWestState / checkNorthSouthState。
fn table_state(v: &BlockView, s: BlockId, p: IVec3, x_axis: bool) -> BlockId {
    let (other, here, a, b) = if x_axis { ("z", "x", E, W) } else { ("x", "z", S, N) };
    if reg().is(s, "axis", other) && num(s, "position") != 0 {
        return s;
    }
    let pos = match (table_links(v.get(p + vec(a)), other), table_links(v.get(p + vec(b)), other)) {
        (true, true) => 2,
        (true, false) => 1,
        (false, true) => 3,
        _ => return set_num(s, "position", 0),
    };
    with(set_num(s, "position", pos), "axis", here)
}

// ---------------- 放、拆 ----------------

fn replaceable(id: BlockId) -> bool {
    id == AIR || reg().state(id).flag(flag::REPLACEABLE)
}

/// getStateForPlacement；None = 放不下。
pub fn placement(c: &PlaceCtx, k: K) -> Option<BlockId> {
    let (id, p, look) = (c.default, c.pos, c.horizontal_direction());
    let front = opposite(look);
    let clicked = c.clicked_face();
    let up_free = || replaceable(c.view.get(p + vec(UP)));
    // 点在侧面就贴那一面，点上下就朝着人
    let side = if horizontal(clicked) { clicked } else { front };
    Some(match k {
        K::Sofa | K::Counter => with(face(id, front), "connection", connection(&c.view, id, p, front)),
        K::Stool => face(id, front),
        K::Table => table_state(&c.view, id, p, axis(look) == 0),
        K::Ladder if up_free() => with(face(id, front), "half", "bottom"),
        K::Chalk if up_free() => with(face(id, side), "half", "bottom"),
        K::Sandwich if up_free() => {
            let r = (c.yaw * 16.0 / 360.0 + 0.5).floor() as i64 & 15;
            with(set_num(id, "rotation", r as u32), "half", "bottom")
        }
        K::Lights => face(id, side),
        K::Painting => {
            let (f, attach) = match clicked {
                UP => (front, "floor"),
                DOWN => (look, "ceiling"),
                d => (d, "wall"),
            };
            with(face(id, f), "face", attach)
        }
        K::Lamp if replaceable(c.view.get(p + vec(DOWN))) => with(face(id, look), "half", "upper"),
        K::Incense => {
            let sig = c.view.has_neighbor_signal(p);
            withb(withb(face(id, front), "open", sig), "powered", sig)
        }
        _ => return None,
    })
}

/// setPlacedBy：两格高的放另一半，黑板看能不能和旁边的拼成大的。
pub fn placed(c: &mut BlockCtx, p: IVec3, state: BlockId) {
    let sneaking = shift(c);
    let e = c.edits();
    let up = p + vec(UP);
    match kind(state) {
        K::Ladder | K::Sandwich => {
            let s = withb(with(state, "half", "top"), "waterlogged", wet(e.get(up)));
            e.set(up, s);
            if kind(state) == K::Sandwich {
                data::<Board>(e, p);
            }
        }
        K::Lamp => e.set(p + vec(DOWN), with(state, "half", "lower")),
        K::Chalk => chalk_placed(e, p, state, sneaking),
        _ => {}
    }
}

/// ChalkboardBlock.setPlacedBy：不潜行时，左右凑够三块空白的小黑板就拼成一块大的（字记在中间那块）。
fn chalk_placed(e: &mut Edits, p: IVec3, state: BlockId, sneaking: bool) {
    let f = facing_of(state);
    let blank = |e: &mut Edits, q: IVec3| {
        let s = e.get(q);
        kind(s) == K::Chalk && half(s, "bottom") && reg().is(s, "position", "single") && facing_of(s) == f && data::<Board>(e, q).text.trim().is_empty()
    };
    if !sneaking {
        let (l1, r1) = (p + vec(cw(f)), p + vec(ccw(f)));
        let (l2, r2) = (l1 + vec(cw(f)), r1 + vec(ccw(f)));
        // 从左到右三块
        for row in [[l2, l1, p], [l1, p, r1], [p, r1, r2]] {
            if !row.iter().all(|&q| q == p || blank(e, q)) {
                continue;
            }
            for (q, pos) in row.into_iter().zip(["left", "middle", "right"]) {
                let s = withb(with(e.get(q), "position", pos), "waterlogged", wet(e.get(q)));
                e.set(q, with(s, "half", "bottom"));
                e.set(q + vec(UP), with(s, "half", "top"));
                *data::<Board>(e, q) = Board::default();
            }
            return;
        }
    }
    e.set(p + vec(UP), with(state, "half", "top"));
    data::<Board>(e, p);
}

/// 字在哪个方块实体里，也是大黑板的正中（ChalkboardBlock、SandwichBoardBlock 找的那格）。
pub fn text_block(p: IVec3, id: BlockId) -> IVec3 {
    let f = facing_of(id);
    let base = if half(id, "top") { p + vec(DOWN) } else { p };
    match reg().get(id, "position") {
        Some("left") if kind(id) == K::Chalk => base + vec(ccw(f)),
        Some("right") if kind(id) == K::Chalk => base + vec(cw(f)),
        _ => base,
    }
}

/// 黑板拆一格，整块（小的两格、大的六格）都拆，只有下面一排掉东西（ChalkboardBlock.handleRemove）；`p` 那格由引擎自己拆。
pub fn chalk_removed(e: &mut Edits, p: IVec3, id: BlockId, drop: bool) {
    let origin = text_block(p, id);
    let side = vec(cw(facing_of(id)));
    let wide = if reg().is(id, "position", "single") { 0 } else { 1 };
    for k in -wide..=wide {
        for y in 0..2 {
            let q = origin + side * k + IVec3::Y * y;
            let s = e.get(q);
            if q != p && kind(s) == K::Chalk {
                e.destroy(q, s, None, drop);
            }
        }
    }
}

/// updateShape。
pub fn shape(v: &BlockView, id: BlockId, p: IVec3, d: usize, n: BlockId) -> BlockId {
    match kind(id) {
        // IConnectionBlock.updateShape：左右或前面变了才重算；拐角那边的变化不管
        K::Sofa | K::Counter => {
            let f = facing_of(id);
            let c = reg().get(id, "connection").unwrap_or("single");
            let mine = axis(d) == axis(cw(f)) || d == f;
            if !mine || c == "left_corner" && d == cw(f) || c == "right_corner" && d == ccw(f) {
                return id;
            }
            with(id, "connection", connection(v, id, p, f))
        }
        K::Table if horizontal(d) => table_state(v, id, p, axis(d) == 0),
        // 两格高的：另一半没了自己也没；还在就跟它的朝向
        k @ (K::Ladder | K::Sandwich | K::Lamp) => {
            let low = half(id, if k == K::Lamp { "lower" } else { "bottom" });
            if d != if low { UP } else { DOWN } {
                return id;
            }
            let other = if k == K::Sandwich { kind(n) == k } else { reg().state(n).block == reg().state(id).block };
            if other && reg().get(n, "half") != reg().get(id, "half") {
                let turn = if k == K::Sandwich { "rotation" } else { "facing" };
                with(id, turn, reg().get(n, turn).unwrap_or("0"))
            } else {
                AIR
            }
        }
        _ => id,
    }
}

// ---------------- 右键 ----------------

/// `open` 是打开写字界面。
pub fn used(c: &mut BlockCtx, p: IVec3, id: BlockId, open: &Open) -> InteractionResult {
    use InteractionResult::{Pass, Success};
    let hand = held(c);
    let name = hand.clone().map_or("", |s| s.name());
    match kind(id) {
        // SitEntity 0.5125 / 0.875 高，乘客再 +0.1−0.0625
        k @ (K::Sofa | K::Stool) => {
            if shift(c) && hand.is_some() || c.seated() {
                return Pass;
            }
            let y = if k == K::Sofa { 0.55 } else { 0.9125 };
            c.sit(p.as_dvec3() + DVec3::new(0.5, y, 0.5), Some(yaw(facing_of(id))));
            Success
        }
        // IncenseBlock.useItemOn：开关
        K::Incense => {
            toggle(c, p, id, !on(id, "open"));
            Success
        }
        // StringLightsBlock.useItemOn：拿染料换颜色
        K::Lights => {
            let Some(to) = name.strip_suffix("_dye").map(|c| format!("string_lights_{c}")).filter(|t| block_name(id) != Some(t)) else { return Pass };
            let Some(b) = reg().default_of(&format!("{NS}{to}")) else { return Pass };
            c.set(p, withb(face(b, facing_of(id)), "waterlogged", on(id, "waterlogged")));
            c.edits().lv.sound(p, "item.dye.use", 1.0, 1.0);
            c.edits().lv.events.push(Event::Broke { pos: p, id });
            spend(c);
            Success
        }
        K::Sandwich => {
            let at = text_block(p, id);
            let to = sandwich_for(name).filter(|t| block_name(id) != Some(*t)).and_then(|t| reg().default_of(&format!("{NS}{t}")));
            let Some(b) = to else { return write(c, at, open) };
            // 换成另一种花的立牌，字留着
            let e = c.edits();
            let words = data::<Board>(e, at).clone();
            let turned = with(b, "rotation", reg().get(id, "rotation").unwrap_or("0"));
            for (q, h) in [(at, "bottom"), (at + vec(UP), "top")] {
                let was = on(e.get(q), "waterlogged");
                e.put(q, withb(with(turned, "half", h), "waterlogged", was));
            }
            *data::<Board>(e, at) = words;
            e.lv.sound(p, "block.grass.place", 1.0, 1.0);
            spend(c);
            Success
        }
        K::Chalk => write(c, text_block(p, id), open),
        _ => Pass,
    }
}

fn toggle(c: &mut BlockCtx, p: IVec3, id: BlockId, v: bool) {
    c.set(p, withb(id, "open", v));
    c.edits().lv.sound(p, if v { "block.stone_button.click_on" } else { "block.stone_button.click_off" }, 1.0, 1.0);
}

/// IncenseBlock.neighborChanged：通电变了，开关跟着变（变了才响）。
pub fn incense_signal(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let v = c.has_neighbor_signal(p);
    if v == on(id, "powered") {
        return;
    }
    let s = withb(id, "powered", v);
    if on(s, "open") == v {
        c.set(p, s);
    } else {
        toggle(c, p, s, v);
    }
}

/// TextBlockEntity.onItemUse：上了蜡就不能改；染料换色、荧光墨囊发光、墨囊取消、蜜脾上蜡；别的打开写字界面。
fn write(c: &mut BlockCtx, at: IVec3, open: &Open) -> InteractionResult {
    if offhand(c) {
        return InteractionResult::Pass;
    }
    let name = held(c).map_or("", |s| s.name());
    let b = data::<Board>(c.edits(), at);
    if b.waxed {
        c.edits().lv.sound(at, "block.sign.waxed_interact_fail", 1.0, 1.0);
        return InteractionResult::Pass;
    }
    let dye = name.strip_suffix("_dye").and_then(|c| DYES.iter().position(|d| *d == c)).map(|c| c as u8);
    let sound = match name {
        _ if dye.is_some_and(|c| c != b.color) => {
            b.color = dye.unwrap_or(0);
            "item.dye.use"
        }
        "glow_ink_sac" if !b.glow => {
            b.glow = true;
            "item.glow_ink_sac.use"
        }
        "ink_sac" if b.glow => {
            b.glow = false;
            "item.ink_sac.use"
        }
        "honeycomb" => {
            b.waxed = true;
            c.puff("wax_on", at.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), DVec3::new(0.5, 0.2, 0.5), 10);
            "item.honeycomb.wax_on"
        }
        _ => {
            open.show(c, at);
            return InteractionResult::Success;
        }
    };
    c.edits().lv.sound(at, sound, 1.0, 1.0);
    spend(c);
    InteractionResult::Success
}

/// 最多写几个字（ChalkboardBlockEntity：大 1500 小 350；SandwichBlockEntity 320）。
pub fn text_max(id: BlockId) -> usize {
    match kind(id) {
        K::Chalk if reg().is(id, "position", "middle") => 1500,
        K::Chalk => 350,
        _ => 320,
    }
}

/// TextUpdateC2SMessage：上了蜡、离得太远（8 格）就不改。
pub fn write_text(e: &mut Edits, at: IVec3, text: &str, align: u8, player: DVec3) {
    let id = e.get(at);
    if !matches!(kind(id), K::Chalk | K::Sandwich) || text_block(at, id) != at || player.distance_squared(at.as_dvec3()) > 64.0 {
        return;
    }
    let b = data::<Board>(e, at);
    if !b.waxed {
        b.text = text.chars().filter(|c| *c == '\n' || !c.is_control()).take(text_max(id)).collect();
        b.align = align.min(2);
    }
}

/// SandwichBoardBlock 的 TRANSFORM_MAP：拿这种花点立牌就换成这种。
fn sandwich_for(item: &str) -> Option<&'static str> {
    Some(match item {
        "short_grass" => "grass_sandwich_board",
        "allium" => "allium_sandwich_board",
        "azure_bluet" | "oxeye_daisy" | "lily_of_the_valley" => "azure_bluet_sandwich_board",
        "cornflower" => "cornflower_sandwich_board",
        "blue_orchid" => "orchid_sandwich_board",
        "peony" | "lilac" => "peony_sandwich_board",
        "pink_petals" => "pink_petals_sandwich_board",
        "pitcher_plant" => "pitcher_plant_sandwich_board",
        "poppy" | "rose_bush" => "poppy_sandwich_board",
        "sunflower" | "dandelion" => "sunflower_sandwich_board",
        "torchflower" => "torchflower_sandwich_board",
        "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip" => "tulip_sandwich_board",
        "wither_rose" => "wither_rose_sandwich_board",
        _ => return None,
    })
}

// ---------------- 香薰 ----------------

/// 香薰的粒子：小的 `<名字>_incense`，大的在后面加 `_large`；孢子、樱花的大粒子用原版的图。
pub const SCENTS: [&str; 8] = ["sakura", "pine", "ginkgo", "spore", "catnip", "snow", "butterfly", "firefly"];

/// IncenseBlock.animateTick：三分之一的机会冒一颗小的；开着的话再在周围 32 格撒 5 颗大的。
pub fn smoke(a: &mut Animate, id: BlockId, p: IVec3) {
    let Some(name) = block_name(id).and_then(|n| n.strip_suffix("_incense")) else { return };
    let mid = p.as_dvec3() + DVec3::new(0.5, 0.5, 0.5);
    let d = |a: &mut Animate| a.random_float() as f64;
    if d(a) < 1.0 / 3.0 {
        // nextGaussian × 0.01
        let gauss = |a: &mut Animate| (-2.0 * (1.0 - d(a)).ln()).sqrt() * (std::f64::consts::TAU * d(a)).cos();
        let (gx, gz) = (gauss(a), gauss(a));
        let v = DVec3::new(gx * 0.01, 0.02 + a.random_float() as f64 * 0.01, gz * 0.01);
        if let Ok(k) = Identifier::parse(&format!("{NS}{name}_incense")) {
            a.add_particle(k, mid, v);
        }
    }
    if !on(id, "open") {
        return;
    }
    // 萤火的大粒子只在 -0.67..+4.67 高，别的 -2..+14
    let (y0, yr) = if name == "firefly" { (-0.67, 5.33) } else { (-2.0, 16.0) };
    let Ok(big) = Identifier::parse(&format!("{NS}{name}_incense_large")) else { return };
    for _ in 0..5 {
        let mut d = || a.random_float() as f64;
        let at = mid + DVec3::new((d() - 0.5) * 32.0, y0 + d() * yr, (d() - 0.5) * 32.0);
        a.add_particle(big, at, DVec3::ZERO);
    }
}
