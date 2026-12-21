//! 沉浸原油的投影仪：ProjectorItem（use / useOn / alignHit）、Settings、MultiblockProjection。
//!
//! 能投的多方块 = 工程师锤能成形的那些（MultiblockHandler.getMultiblocks，不含穿墙接线器）+ 挖掘机演示（UnionMultiblock excavator_demo）。
//! 原版设置在客户端改完发包给服务端；这里直接改手里那件物品的 tag。

use super::ItemData;
use super::multiblock::{apply, place, templates};
use crate::place::{E, Edits, N, S, UP, Use, W, from_yaw};
use crate::uses::Hand;
use glam::IVec3;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use world::BlockId;
use world::blocks::reg;

/// Settings：选了哪个多方块、放在哪（None = 跟着准星）、模式（0 选择，1 投影）、转向（Rotation 序号）、镜像。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub mb: Option<String>,
    pub pos: Option<[i32; 3]>,
    pub mode: u8,
    pub rot: u8,
    pub mirror: bool,
}

impl Settings {
    pub fn of(tag: u32) -> Settings {
        match super::item_data(tag) {
            Some(ItemData::Projector(s)) => s.clone(),
            _ => Settings::default(),
        }
    }

    pub fn tag(&self) -> u32 {
        super::data_tag(&ItemData::Projector(self.clone()))
    }

    pub fn structure(&self) -> Option<&'static Structure> {
        self.mb.as_deref().and_then(by_name)
    }

    /// rotateCW / rotateCCW（Rotation.getRotated）。
    pub fn rotate_cw(&mut self) {
        self.rot = (self.rot + 1) % 4;
    }
    pub fn rotate_ccw(&mut self) {
        self.rot = (self.rot + 3) % 4;
    }

    pub fn switch_mode(&mut self) {
        self.mode = (self.mode + 1) % 2;
    }

    /// Mode.getTranslated。
    pub fn mode_key(&self) -> &'static str {
        if self.mode == 0 { "desc.immersivepetroleum.info.projector.mode_0" } else { "desc.immersivepetroleum.info.projector.mode_1" }
    }

    /// Direction.from2DDataValue(rotation.ordinal())。
    pub fn dir_name(&self) -> &'static str {
        ["south", "west", "north", "east"][self.rot as usize & 3]
    }
}

/// 一个能投的多方块。
pub struct Structure {
    /// getUniqueName 的路径部分（这里用成形方块名；演示是 excavator_demo）。
    pub name: String,
    /// getDisplayName：成形方块（演示是挖掘机和斗轮，用“, ”连起来）。
    pub titles: Vec<BlockId>,
    pub size: IVec3,
    pub scale: f32,
    /// getStructure（不含空气），模板顺序。
    pub blocks: Vec<(IVec3, BlockId)>,
}

static LIST: LazyLock<Vec<Structure>> = LazyLock::new(|| {
    let mut out: Vec<Structure> = templates()
        .iter()
        .map(|t| Structure { name: reg().block(t.block).name.to_string(), titles: vec![t.block], size: t.size, scale: t.scale, blocks: t.blocks.clone() })
        .collect();
    // IEMultiblocks.EXCAVATOR_DEMO：挖掘机不动，斗轮逆时针转 90° 挪到 (1, -2, 4)；坐标减去最小角
    let (ex, bw) = (out.iter().position(|s| s.name == "excavator"), out.iter().position(|s| s.name == "bucket_wheel"));
    if let (Some(ex), Some(bw)) = (ex, bw) {
        let parts = [(ex, IVec3::ZERO, 0), (bw, IVec3::new(1, -2, 4), 3)];
        let to_union = |(_, off, q): (usize, IVec3, i32), p: IVec3| place(p, false, q) + off;
        let (mut lo, mut hi) = (IVec3::ZERO, IVec3::ZERO);
        for &(i, off, q) in &parts {
            let sz = out[i].size;
            hi = hi.max(to_union((i, off, q), sz));
            for f in 0..8 {
                let c = IVec3::new(sz.x * (f & 1), sz.y * ((f >> 1) & 1), sz.z * ((f >> 2) & 1));
                lo = lo.min(to_union((i, off, q), c));
            }
        }
        let mut blocks = Vec::new();
        for &(i, off, q) in &parts {
            for &(p, s) in &out[i].blocks {
                blocks.push((to_union((i, off, q), p) - lo, s));
            }
        }
        let titles = vec![out[ex].titles[0], out[bw].titles[0]];
        out.push(Structure { name: "excavator_demo".into(), titles, size: hi - lo, scale: 12.0, blocks });
    }
    out
});

pub fn structures() -> &'static [Structure] {
    &LIST
}

pub fn by_name(name: &str) -> Option<&'static Structure> {
    LIST.iter().find(|s| s.name == name)
}

/// 投影里的一格：第几层、变换后的位置（相对放置点）、变换后的方块、模板里的方块。
pub struct Info {
    pub layer: i32,
    pub pos: IVec3,
    pub state: BlockId,
    pub raw: BlockId,
}

/// MultiblockProjection.updateData + processAll：先对齐角，再居中；按层（模板 y）从下往上。
pub fn projection(s: &Structure, rot: u8, mirror: bool) -> Vec<Info> {
    let size = s.size;
    let q = rot as i32 & 3;
    let mut off = if !mirror {
        match q {
            1 => IVec3::new(1 - size.z, 0, 0),
            2 => IVec3::new(1 - size.x, 0, 1 - size.z),
            3 => IVec3::new(0, 0, 1 - size.x),
            _ => IVec3::ZERO,
        }
    } else {
        match q {
            0 => IVec3::new(1 - size.x, 0, 0),
            1 => IVec3::new(1 - size.z, 0, 1 - size.x),
            2 => IVec3::new(0, 0, 1 - size.z),
            _ => IVec3::ZERO,
        }
    };
    let (x, z) = if q % 2 == 0 { (size.x / 2, size.z / 2) } else { (size.z / 2, size.x / 2) };
    off += IVec3::new(x, 0, z);
    let layers = s.blocks.iter().map(|b| b.0.y).max().map_or(0, |m| m + 1);
    let mut out = Vec::with_capacity(s.blocks.len());
    for layer in 0..layers {
        for &(p, st) in s.blocks.iter().filter(|b| b.0.y == layer) {
            out.push(Info { layer, pos: place(p, mirror, q) - off, state: apply(st, mirror, q), raw: st });
        }
    }
    out
}

/// ProjectorItem.alignHit：按玩家朝向把放置点往前挪半个结构。
pub fn align_hit(hit: IVec3, yaw: f32, size: IVec3, rot: u8) -> IVec3 {
    let (x, z) = if rot % 2 == 0 { (size.x / 2, size.z / 2) } else { (size.z / 2, size.x / 2) };
    let (x_even, z_even) = (size.x % 2 == 0, size.z % 2 == 0);
    hit + match from_yaw(yaw) {
        N => IVec3::new(0, 0, -z + z_even as i32),
        S => IVec3::new(0, 0, z),
        E => IVec3::new(x, 0, 0),
        W => IVec3::new(-x + x_even as i32, 0, 0),
        _ => IVec3::ZERO,
    }
}

/// 点中的方块能不能被替换（BlockTags.REPLACEABLE；空气也算）。
pub fn replaceable(id: BlockId) -> bool {
    id == world::AIR || reg().state(id).flag(world::blocks::flag::REPLACEABLE)
}

/// 挖掘机演示、斗轮：投影往下挪两格（斗轮中心在地面以上）。
pub fn sink(s: &Structure) -> bool {
    s.name.contains("excavator_demo") || s.name.contains("bucket_wheel")
}

/// ProjectorItem.use（对着空气）：要开选择界面就回 true。
pub fn use_air(h: &mut Hand) -> bool {
    let Some(st) = *h.held else { return false };
    let mut s = Settings::of(st.tag);
    let mut change = false;
    match s.mode {
        1 => {
            if h.shift {
                if s.pos.is_some() {
                    s.pos = None;
                } else {
                    change = true;
                }
            }
        }
        _ => {
            if !h.shift {
                return true;
            }
            change = true;
        }
    }
    if change {
        s.switch_mode();
        h.say = Some((s.mode_key(), Vec::new()));
    }
    *h.held = Some(crate::item::Stack { tag: s.tag(), ..st });
    false
}

impl Edits<'_> {
    /// ProjectorItem.useOn：None = PASS（接着走 use）。
    pub(crate) fn projector_use_on(&mut self, u: &Use, h: &mut Hand) -> Option<bool> {
        let st = (*h.held)?;
        let mut s = Settings::of(st.tag);
        if h.shift && s.pos.is_some() {
            s.pos = None;
            *h.held = Some(crate::item::Stack { tag: s.tag(), ..st });
            return Some(true);
        }
        if s.mode != 1 || s.pos.is_some() {
            return None;
        }
        let mb = s.structure()?;
        let mut hit = u.pos;
        if !replaceable(self.get(u.pos)) && u.face == UP {
            hit.y += 1;
        }
        hit = align_hit(hit, u.yaw, mb.size, s.rot);
        if h.shift && h.creative {
            // 创造模式一键摆好
            if sink(mb) {
                hit.y -= 2;
            }
            for i in projection(mb, s.rot, s.mirror) {
                self.set(i.pos + hit, i.state);
            }
            return Some(true);
        }
        s.pos = Some(hit.to_array());
        *h.held = Some(crate::item::Stack { tag: s.tag(), ..st });
        Some(true)
    }
}
