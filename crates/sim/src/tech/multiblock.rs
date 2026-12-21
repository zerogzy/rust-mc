//! 沉浸工程 / 沉浸原油的多方块：工程师锤点触发方块成形，拆掉任何一格整台还原。
//!
//! 照 IE 的 TemplateMultiblock（isBlockTrigger / createStructure / form / disassemble）、
//! IETemplateMultiblock.replaceStructureBlock、BlockMatcher（IEMultiblocks.init 里登记的判断）、
//! MultiblockBlockEntityDummy.getModelOffset（零件序号）、HammerItem.onItemUseFirst。
//! 结构模板来自 data/<ns>/structure/multiblocks/*.nbt，导出成 tech_multiblocks.json。
//!
//! 和原版的差别：原版每格有方块实体记着自己在模板里的位置；这里从方块状态的 part（零件序号）反推，
//! 没有拆分模型的（斗轮）把模板里的位置存在方块实体 data[2]（序号 + 1）。
//! 储罐、筒仓（MBMemorizeStructure）记住原来的金属板：存在每格方块实体的 data 里（标签组号、组里第几个）。

use crate::level::Kind;
use crate::place::{Edits, Use, from_yaw};
use glam::IVec3;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;
use world::blocks::{DIR_NAMES, opposite, reg};
use world::turn::{mirror_state, rotate_state};
use world::{AIR, BlockId};

const N: usize = crate::place::N;

pub struct Template {
    /// 成形后的方块（默认状态）。
    pub block: BlockId,
    pub size: IVec3,
    pub master: IVec3,
    pub trigger: IVec3,
    pub mirror: bool,
    /// SheetmetalTank / Silo 的额外判断：模板是铁板的格子放别的金属板也行（并且记住）。
    pub sheet: bool,
    /// getManualScale（手册和投影仪界面的预览）。
    pub scale: f32,
    /// 非空气的格子：模板里的位置、方块状态。
    pub blocks: Vec<(IVec3, BlockId)>,
    trigger_state: BlockId,
    /// 零件表（模型坐标，朝北）：不镜像、镜像两份；没有拆分模型 = 空。
    parts: [Vec<IVec3>; 2],
}

struct Data {
    list: Vec<Template>,
    /// 方块号 → 属于哪些“通用标签组”（各种金属块、金属板、脚手架、防腐木、栅栏：同组的可以互换）。
    generic: HashMap<u32, Vec<u16>>,
    /// 组里的方块（按组号）：记住原来的方块时存“组号、第几个”。
    groups: Vec<Vec<u32>>,
    sheetmetals: Vec<u32>,
    iron_sheet: Vec<u32>,
}

/// "name[k=v,…]" → 方块状态。
fn parse_state(s: &str) -> BlockId {
    let (name, props) = s.split_once('[').map_or((s, ""), |(n, p)| (n, p.trim_end_matches(']')));
    let mut id = reg().default_of(name).unwrap_or_else(|| panic!("多方块用到没有的方块：{name}"));
    for kv in props.split(',').filter(|x| !x.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap();
        id = reg().with(id, k, v);
    }
    id
}

static DATA: LazyLock<Data> = LazyLock::new(|| {
    let j: Value = serde_json::from_str(include_str!("../../data/tech_multiblocks.json")).expect("tech_multiblocks.json 坏了");
    let r = reg();
    let block_of = |n: &Value| r.state(r.default_of(n.as_str().unwrap()).unwrap_or(AIR)).block as u32;
    let names = |v: &Value| v.as_array().unwrap().iter().map(block_of).collect::<Vec<u32>>();
    let groups: Vec<Vec<u32>> = j["generic"].as_array().unwrap().iter().map(names).collect();
    let mut generic: HashMap<u32, Vec<u16>> = HashMap::new();
    for (g, list) in groups.iter().enumerate() {
        for &b in list {
            generic.entry(b).or_default().push(g as u16);
        }
    }
    let v3 = |v: &Value| IVec3::new(v[0].as_i64().unwrap() as i32, v[1].as_i64().unwrap() as i32, v[2].as_i64().unwrap() as i32);
    let split = world::tech::split();
    let list = j["list"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let name = m["block"].as_str().unwrap();
            let blocks: Vec<(IVec3, BlockId)> = m["blocks"].as_array().unwrap().iter().map(|b| (v3(b), parse_state(b[3].as_str().unwrap()))).collect();
            let trigger = v3(&m["trigger"]);
            let trigger_state = blocks.iter().find(|b| b.0 == trigger).expect("模板里没有触发方块").1;
            let block = r.default_of(name).unwrap_or_else(|| panic!("没有多方块的方块：{name}"));
            Template {
                block,
                size: v3(&m["size"]),
                master: v3(&m["master"]),
                trigger,
                // 货架：模板能镜像，方块却登记成不镜像（notMirrored，没有 mirrored 属性），原版镜像成形后拆不回原样；这里就不让它镜像成形
                mirror: m["mirror"].as_bool().unwrap() && r.block(block).has("mirrored"),
                sheet: m["sheet"].as_bool().unwrap(),
                scale: m["scale"].as_f64().unwrap_or(12.0) as f32,
                blocks,
                trigger_state,
                parts: [name.to_string(), format!("{name}@m")].map(|k| split.get(k.as_str()).map_or_else(Vec::new, |v| v.iter().map(|p| IVec3::from(*p)).collect())),
            }
        })
        .collect();
    Data { list, generic, groups, sheetmetals: names(&j["sheetmetals"]), iron_sheet: names(&j["iron_sheetmetal"]) }
});

pub fn templates() -> &'static [Template] {
    &DATA.list
}

/// 照模板摆好的样子（演示场景用）：各格（世界坐标、方块）和触发方块的位置。`q` = 从朝北顺时针转几下。
pub fn layout(t: &Template, origin: IVec3, mirror: bool, q: i32) -> (Vec<(IVec3, BlockId)>, IVec3) {
    (t.blocks.iter().map(|&(p, s)| (origin + place(p, mirror, q), apply(s, mirror, q))).collect(), origin + place(t.trigger, mirror, q))
}

/// 朝北、不镜像成形后各格的方块（ie_form 的状态部分；工程师手册的“成形后”画法用）。
pub fn formed(t: &Template) -> Vec<(IVec3, BlockId)> {
    let r = reg();
    let base = r.with(r.with(r.with(t.block, "active", "false"), "mirrored", "false"), "facing", DIR_NAMES[N]);
    t.blocks
        .iter()
        .map(|&(p, _)| {
            let s = r.with(base, "multiblockslave", if p != t.master { "true" } else { "false" });
            (p, part_index(t, p, false).map_or(s, |i| r.with(s, "part", &i.to_string())))
        })
        .collect()
}

pub fn find(block: &str) -> Option<&'static Template> {
    DATA.list.iter().find(|t| reg().block(t.block).name == block)
}

/// 成形后的方块是哪个多方块。
fn template_of(id: BlockId) -> Option<&'static Template> {
    DATA.list.iter().find(|t| reg().same_block(t.block, id))
}

/// StructureTemplate.calculateRelativePosition（轴点 0）：先镜像（FRONT_BACK = x 取反），再顺时针转 q 下。
pub(crate) fn place(p: IVec3, mirror: bool, q: i32) -> IVec3 {
    let p = if mirror { IVec3::new(-p.x, p.y, p.z) } else { p };
    match q.rem_euclid(4) {
        1 => IVec3::new(-p.z, p.y, p.x),
        2 => IVec3::new(-p.x, p.y, -p.z),
        3 => IVec3::new(p.z, p.y, -p.x),
        _ => p,
    }
}

/// StructureTemplate.transform(Vec3)（轴点 0）：小数点的镜像、转向。
fn point(origin: IVec3, mirror: bool, q: i32, v: glam::DVec3) -> glam::DVec3 {
    let v = if mirror { glam::DVec3::new(1.0 - v.x, v.y, v.z) } else { v };
    let r = match q.rem_euclid(4) {
        1 => glam::DVec3::new(1.0 - v.z, v.y, v.x),
        2 => glam::DVec3::new(1.0 - v.x, v.y, 1.0 - v.z),
        3 => glam::DVec3::new(v.z, v.y, 1.0 - v.x),
        _ => v,
    };
    origin.as_dvec3() + r
}

/// 主方块（只看它的方块状态）→ 整台每一格的世界位置（客户端用）。
pub fn mb_cells_at(master: IVec3, id: BlockId) -> Vec<IVec3> {
    let Some(t) = template_of(id) else { return Vec::new() };
    t.blocks.iter().filter_map(|&(b, _)| mb_point(master, id, b.as_dvec3() + 0.5)).map(|c| c.floor().as_ivec3()).collect()
}

/// 主方块（只看它的方块状态）→ 模板里一点的世界坐标（客户端的声音、粒子位置用）。
pub fn mb_point(master: IVec3, id: BlockId, v: glam::DVec3) -> Option<glam::DVec3> {
    let t = template_of(id)?;
    let m = reg().get(id, "mirrored") == Some("true");
    let q = quarter(crate::place::dir_named(reg().get(id, "facing").unwrap_or("north")))?;
    Some(point(master - place(t.master, m, q), m, q, v))
}

/// TemplateMultiblock.applyToState：state.mirror(m).rotate(r)。
pub(crate) fn apply(id: BlockId, mirror: bool, q: i32) -> BlockId {
    rotate_state(if mirror { mirror_state(id, 0) } else { id }, q)
}

/// 北 → 这个方向要顺时针转几下（DirectionUtils.getRotationBetweenFacings(NORTH, d)）。
fn quarter(d: usize) -> Option<i32> {
    [N, crate::place::E, crate::place::S, crate::place::W].iter().position(|&h| h == d).map(|i| i as i32)
}

/// 记住的方块（方块号）→ 它的默认状态（金属板没有属性）。
fn remembered(b: u32) -> Option<BlockId> {
    let r = reg();
    r.default_of(r.blocks.get(b as usize)?.name)
}

fn block_no(id: BlockId) -> u32 {
    reg().state(id).block as u32
}

/// BlockMatcher.matches：先过预处理（IEMultiblocks.init 的 Preprocessor），再按强度合并各判断。
fn matches(expected: BlockId, found: BlockId, sheet: bool) -> bool {
    let r = reg();
    let (eb, fb) = (block_no(expected), block_no(found));
    let mut found = found;
    if eb == fb {
        let b = r.block(expected);
        // 栅栏、玻璃板（CrossCollisionBlock）：模板里没连的那边，世界里连着也算
        if b.is("CrossCollisionBlock") {
            for d in ["north", "east", "south", "west"] {
                if r.get(expected, d) == Some("false") {
                    found = r.with(found, d, "false");
                }
            }
        }
        // 漏斗朝向不管；校准过的潜声传感器整个不管；IE 窗户同一条轴就行
        if b.is("HopperBlock") {
            found = r.with(found, "facing", r.get(expected, "facing").unwrap_or("down"));
        }
        if b.is("CalibratedSculkSensorBlock") {
            found = expected;
        }
        if b.is("IeWindowBlock") {
            let axis = |id| r.get(id, "facing").map(|f| crate::place::axis(crate::place::dir_named(f)));
            if axis(expected) == axis(found) {
                found = expected;
            }
        }
    }
    // 含水：模板不含水、世界里含水也算
    if r.get(expected, "waterlogged") == Some("false") && r.get(found, "waterlogged") == Some("true") {
        found = r.with(found, "waterlogged", "false");
    }
    if eb != fb {
        // 强度 2 的“允许”盖过强度 1 的“不一样就不行”
        let ge = DATA.generic.get(&eb);
        let gf = DATA.generic.get(&fb);
        if let (Some(a), Some(b)) = (ge, gf)
            && a.iter().any(|g| b.contains(g))
        {
            return true;
        }
        if sheet && DATA.iron_sheet.contains(&eb) && DATA.sheetmetals.contains(&fb) {
            return true;
        }
        return false;
    }
    expected == found
}

/// 零件序号：MultiblockBlockEntityDummy.getModelOffset（镜像时 x 用 size.x - x - 1，再减主方块），在那份模型的零件表里找。
fn part_index(t: &Template, pos_in_mb: IVec3, mirrored: bool) -> Option<usize> {
    let p = if mirrored { IVec3::new(t.size.x - pos_in_mb.x - 1, pos_in_mb.y, pos_in_mb.z) } else { pos_in_mb };
    t.parts[mirrored as usize].iter().position(|&q| q == p - t.master)
}

/// 反过来：零件序号 → 模板里的位置。
fn pos_in_mb(t: &Template, part: usize, mirrored: bool) -> Option<IVec3> {
    let p = *t.parts[mirrored as usize].get(part)? + t.master;
    Some(if mirrored { IVec3::new(t.size.x - p.x - 1, p.y, p.z) } else { p })
}

impl Edits<'_> {
    /// HammerItem.onItemUseFirst 的成形部分：按注册顺序试每个多方块。成了返回 true。
    pub fn ie_hammer(&mut self, u: &Use) -> bool {
        // FeedthroughMultiblock（触发方块是接线器）
        if self.feedthrough_form(u.pos) {
            self.flush();
            return true;
        }
        // 点在顶面 / 底面：按玩家朝向（Direction.fromYRot(yRot).getOpposite()）
        let side = if crate::place::horizontal(u.face) { u.face } else { opposite(from_yaw(u.yaw)) };
        let Some(q) = quarter(opposite(side)) else { return false };
        let here = self.get(u.pos);
        for t in templates() {
            let mirrors: &[bool] = if t.mirror { &[false, true] } else { &[false] };
            // isBlockTrigger
            if !mirrors.iter().any(|&m| matches(apply(t.trigger_state, m, q), here, t.sheet)) {
                continue;
            }
            if self.ie_create(t, u.pos, side) {
                // ExcavatorMultiblock.createStructure：挖掘机成了，接着在轮心按 side 逆时针转一下的方向成形斗轮
                if reg().block(t.block).name == "excavator"
                    && let Some(w) = find("bucket_wheel")
                    && let Some(m) = self.mb_master(u.pos, self.get(u.pos)).map(|x| x.0)
                    && let Some(c) = self.mb_abs(m, self.get(m), super::excavator::WHEEL_CENTER)
                {
                    let ccw = [crate::place::W, N, crate::place::E, crate::place::S];
                    let i = [N, crate::place::E, crate::place::S, crate::place::W].iter().position(|&d| d == side).unwrap_or(0);
                    self.ie_create(w, c, ccw[i]);
                }
                self.flush();
                return true;
            }
        }
        false
    }

    /// TemplateMultiblock.createStructure：从 `pos`（触发方块）按 `side` 摆，对上了就成形。
    fn ie_create(&mut self, t: &Template, pos: IVec3, side: usize) -> bool {
        let Some(q) = quarter(opposite(side)) else { return false };
        let mirrors: &[bool] = if t.mirror { &[false, true] } else { &[false] };
        for &m in mirrors {
            let origin = pos - place(t.trigger, m, q);
            if t.blocks.iter().all(|&(p, s)| matches(apply(s, m, q), self.get(origin + place(p, m, q)), t.sheet)) {
                self.ie_form(t, origin, m, q, opposite(side));
                return true;
            }
        }
        false
    }

    /// TemplateMultiblock.form + IETemplateMultiblock.replaceStructureBlock。
    fn ie_form(&mut self, t: &Template, origin: IVec3, mirrored: bool, q: i32, facing: usize) {
        let r = reg();
        let master = origin + place(t.master, mirrored, q);
        let mut base_state = t.block;
        base_state = r.with(base_state, "active", "false");
        base_state = r.with(base_state, "mirrored", if mirrored { "true" } else { "false" });
        base_state = r.with(base_state, "facing", DIR_NAMES[facing]);
        for &(p, _) in &t.blocks {
            let at = origin + place(p, mirrored, q);
            let old = self.get(at);
            let mut s = r.with(base_state, "multiblockslave", if at != master { "true" } else { "false" });
            let part = part_index(t, p, mirrored);
            if let Some(i) = part {
                s = r.with(s, "part", &i.to_string());
            }
            self.set(at, s);
            if at == master {
                self.entity(at);
            }
            if part.is_none() {
                self.lv.entities.entry(at).or_default().data[2] = 1 + (p.x + t.size.x * (p.y + t.size.y * p.z)) as u16;
            }
            // MBMemorizeStructure（储罐、筒仓）：记住原来是哪块板
            if t.sheet
                && let Some(gs) = DATA.generic.get(&block_no(old))
            {
                let g = gs[0];
                let k = DATA.groups[g as usize].iter().position(|&b| b == block_no(old)).unwrap_or(0);
                let be = self.lv.entities.entry(at).or_default();
                be.data[0] = g + 1;
                be.data[1] = k as u16;
            }
        }
    }

    /// 拆掉多方块的一格（MultiblockPartBlock.onRemove → disassemble）：别的格子还原成模板方块，这一格照常没了。
    /// `p` = 被换掉的那格，`was` = 它原来的状态。
    pub(crate) fn ie_disassemble(&mut self, p: IVec3, was: BlockId) {
        let Some(t) = template_of(was) else { return };
        let r = reg();
        let mirrored = r.get(was, "mirrored") == Some("true");
        let facing = crate::place::dir_named(r.get(was, "facing").unwrap_or("north"));
        let Some(q) = quarter(facing) else { return };
        let Some(here) = self.ie_pos_in_mb(t, p, was, mirrored) else { return };
        let origin = p - place(here, mirrored, q);
        let master = origin + place(t.master, mirrored, q);
        self.mb_spill(master, t.block);
        // ChunkLoaderLogic.onRemoved
        self.chunk_loader_removed(master);
        self.radio_removed(master);
        // DerrickLogic.onRemoved
        if super::machine::mb_of(t.block) == Some(super::machine::Mb::Derrick) {
            self.derrick_removed(master);
        }
        for &(tp, s) in &t.blocks {
            let at = origin + place(tp, mirrored, q);
            if at == p {
                continue;
            }
            let cur = self.get(at);
            // 只动还是这台机器的格子
            if !r.same_block(cur, t.block) {
                continue;
            }
            let memo = self.lv.entities.get(&at).map(|b| b.data).filter(|d| d[0] > 0);
            let orig = memo
                .and_then(|d| DATA.groups.get(d[0] as usize - 1)?.get(d[1] as usize).copied())
                .and_then(remembered)
                .unwrap_or(s);
            self.set(at, apply(orig, mirrored, q));
        }
    }

    /// 成形多方块的一格 → (模板, 原点, 镜像, 转了几下, 这一格在模板里的位置)。
    fn mb_place(&self, p: IVec3, id: BlockId) -> Option<(&'static Template, IVec3, bool, i32, IVec3)> {
        let t = template_of(id)?;
        let r = reg();
        let mirrored = r.get(id, "mirrored") == Some("true");
        let q = quarter(crate::place::dir_named(r.get(id, "facing").unwrap_or("north")))?;
        let here = self.ie_pos_in_mb(t, p, id, mirrored)?;
        Some((t, p - place(here, mirrored, q), mirrored, q, here))
    }

    /// 主方块（MultiblockBEHelper.getMasterHelper）和这一格在模板里的位置。
    pub fn mb_master(&self, p: IVec3, id: BlockId) -> Option<(IVec3, IVec3)> {
        let (t, origin, m, q, here) = self.mb_place(p, id)?;
        Some((origin + place(t.master, m, q), here))
    }

    /// 模板位置 → 世界位置（IMultiblockLevel.toAbsolute）。
    pub fn mb_abs(&self, master: IVec3, id: BlockId, pos_in_mb: IVec3) -> Option<IVec3> {
        let (_, origin, m, q, _) = self.mb_place(master, id)?;
        Some(origin + place(pos_in_mb, m, q))
    }

    /// 模板里的一点（小数）→ 世界坐标（IMultiblockLevel.toAbsolute(Vec3)，StructureTemplate.transform，轴点 0）。
    pub fn mb_abs_f(&self, master: IVec3, id: BlockId, v: glam::DVec3) -> Option<glam::DVec3> {
        let (_, origin, m, q, _) = self.mb_place(master, id)?;
        Some(point(origin, m, q, v))
    }

    /// 模板坐标里的方向 → 世界的方向号。
    pub fn mb_dir(&self, p: IVec3, id: BlockId, v: IVec3) -> Option<usize> {
        let (_, _, m, q, _) = self.mb_place(p, id)?;
        let w = place(v, m, q);
        (0..6).find(|&d| crate::place::vec(d) == w)
    }

    /// 整台的每一格。
    pub(crate) fn mb_cells(&self, p: IVec3, id: BlockId) -> Vec<IVec3> {
        let Some((t, origin, m, q, _)) = self.mb_place(p, id) else { return vec![] };
        t.blocks.iter().map(|&(b, _)| origin + place(b, m, q)).filter(|&c| reg().same_block(self.get(c), t.block)).collect()
    }

    /// NonMirrorableWithActiveBlock.setActive：整台的 active 一起换。
    pub(crate) fn mb_set_active(&mut self, p: IVec3, id: BlockId, active: bool) {
        for c in self.mb_cells(p, id) {
            let s = self.get(c);
            self.set(c, reg().with(s, "active", if active { "true" } else { "false" }));
        }
    }

    /// 这一格在模板里的位置：零件序号反推，没有零件的看方块实体。
    fn ie_pos_in_mb(&self, t: &Template, p: IVec3, id: BlockId, mirrored: bool) -> Option<IVec3> {
        if let Some(i) = reg().get(id, "part").and_then(|v| v.parse().ok()) {
            return pos_in_mb(t, i, mirrored);
        }
        let k = self.lv.entities.get(&p).map_or(0, |b| b.data[2]) as i32 - 1;
        if k < 0 {
            return None;
        }
        Some(IVec3::new(k % t.size.x, k / t.size.x % t.size.y, k / (t.size.x * t.size.y)))
    }

    /// 打掉的那格掉什么（MultiblockDropsLootContainer：这一格原来的方块的掉落）。
    pub(crate) fn ie_original(&self, p: IVec3, was: BlockId) -> Option<BlockId> {
        let t = template_of(was)?;
        let r = reg();
        let mirrored = r.get(was, "mirrored") == Some("true");
        let q = quarter(crate::place::dir_named(r.get(was, "facing").unwrap_or("north")))?;
        let here = self.ie_pos_in_mb(t, p, was, mirrored)?;
        let s = t.blocks.iter().find(|b| b.0 == here)?.1;
        let memo = self.lv.entities.get(&p).map(|b| b.data).filter(|d| d[0] > 0);
        let orig = memo.and_then(|d| DATA.groups.get(d[0] as usize - 1)?.get(d[1] as usize).copied()).and_then(remembered).unwrap_or(s);
        Some(apply(orig, mirrored, q))
    }
}

pub fn is_formed(k: Kind) -> bool {
    k == Kind::IeMultiblock
}

/// 按方块状态（part、facing、mirrored）算主方块和模板位置，不读世界（客户端界面用；斗轮这种没有 part 的不行）。
pub fn mb_locate(p: IVec3, id: BlockId) -> Option<(IVec3, IVec3)> {
    let t = template_of(id)?;
    let r = reg();
    let mirrored = r.get(id, "mirrored") == Some("true");
    let q = quarter(crate::place::dir_named(r.get(id, "facing").unwrap_or("north")))?;
    let here = pos_in_mb(t, r.get(id, "part")?.parse().ok()?, mirrored)?;
    let origin = p - place(here, mirrored, q);
    Some((origin + place(t.master, mirrored, q), here))
}
