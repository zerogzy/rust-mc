//! 无线电塔（RadioTowerLogic + WirelessRedstoneHandler）。
//!
//! 每刻吃 radio_tower_consumption = 128 FE，吃得够就“在线”。在线的塔按频率互通：(2,1,5) 顶上的捆绑接线器送进来的 16 路
//! 发给同频、互相都在对方范围内的塔，收到的再送回那个接线器；(3,1,5) 顶上的接线器哪一路最强就切到那一路存的频率。
//! 范围（区块）每 8192 刻按周围 9×9 区块里比发射点高 5 格以上的柱子数算一次。
//! v：0 频率、1 在线、2 范围（区块，-1 = 还没算）、3 要发、4 要收。ext：0..16 存的频率、16..32 发的、32..48 收的。
//! 偏差：原版拆掉的塔留在登记表里（还当在线）；这里拆了就注销。没加载的列算范围时当不高（原版会去加载）。

use super::machine::Mb;
use crate::place::Edits;
use glam::{DVec3, IVec3};
use world::BlockId;

pub const FREQ_MIN: i32 = 128;
pub const FREQ_MAX: i32 = 384;
pub const FREQ_DEFAULT: i32 = 142;
pub const ENERGY: i64 = 64000;
pub const CONSUMPTION: i64 = 128;
pub const ENERGY_INPUT: IVec3 = IVec3::new(1, 1, 5);
pub const IO: IVec3 = IVec3::new(2, 1, 5);
pub const CONTROL: IVec3 = IVec3::new(3, 1, 5);
pub const BROADCAST: IVec3 = IVec3::new(2, 13, 2);
const SAVED: usize = 0;
const SEND: usize = 16;
const RECV: usize = 32;

impl Edits<'_> {
    /// 状态备齐（频率默认 142，存的 16 个也都是 142）。
    fn radio_prepare(&mut self, m: IVec3) {
        let t = self.tech(m);
        if t.ext.len() < 48 {
            t.ext = [vec![FREQ_DEFAULT; 16], vec![0; 32]].concat();
            t.v[0] = FREQ_DEFAULT;
            t.v[2] = -1;
        }
    }

    fn radio_broadcast(&self, m: IVec3, id: BlockId) -> IVec3 {
        self.mb_abs(m, id, BROADCAST).unwrap_or(m)
    }

    /// calculateMaxRange：周围 (2r+1)² 个区块里地表比发射点高 5 格以上的柱子数 → 范围（区块，16..1024）。
    fn radio_range(&self, from: IVec3, r: i32) -> i32 {
        let (cx, cz) = (from.x >> 4, from.z >> 4);
        let mut higher = 0;
        for oz in -r..=r {
            for ox in -r..=r {
                let (bx, bz) = ((cx + ox) * 16, (cz + oz) * 16);
                for x in bx..bx + 16 {
                    for z in bz..bz + 16 {
                        let top = self.world.roof(x, z);
                        if top < world::WORLD_HEIGHT && top > from.y + 5 {
                            higher += 1;
                        }
                    }
                }
            }
        }
        let m = 1.015 - 1.0 / (1.0 + (-(higher as f64 / 256.0 - 6.0)).exp());
        (1024.0 * m).clamp(16.0, 1024.0) as i32
    }

    /// 别的同频在线塔、两边都在对方范围内的（WirelessRedstoneHandler 的筛选）：发射点。
    fn radio_peers(&self, from: IVec3, m: IVec3) -> Vec<IVec3> {
        let Some(me) = self.tech_ref(m) else { return Vec::new() };
        let (freq, range) = (me.v[0], me.v[2]);
        self.lv
            .radios
            .iter()
            .filter(|&(&bp, &om)| {
                if bp == from || !self.loaded_at(bp) {
                    return false;
                }
                let Some(o) = self.tech_ref(om) else { return false };
                let d = (bp - from).as_dvec3().length_squared() / 256.0;
                o.v[0] == freq && o.v[1] != 0 && d < (o.v[2] * o.v[2]) as f64 && d < (range * range) as f64
            })
            .map(|(&bp, _)| bp)
            .collect()
    }

    pub(crate) fn radio_tick(&mut self, m: IVec3, id: BlockId) {
        self.radio_prepare(m);
        let bp = self.radio_broadcast(m, id);
        let time = self.lv.time;
        if self.tech(m).v[2] < 0 || time % 8192 == ((bp.x ^ bp.z) & 8191) as u64 {
            let r = self.radio_range(bp, 4);
            self.tech(m).v[2] = r;
        }
        let t = self.tech(m);
        let got = t.energy.min(CONSUMPTION);
        t.energy -= got;
        let active = got >= CONSUMPTION;
        if (t.v[1] != 0) != active {
            t.v[1] = active as i32;
            t.v[3] = 1;
            t.v[4] = 1;
        }
        if self.lv.radios.get(&bp) != Some(&m) {
            self.lv.radios.insert(bp, m);
        }
        if self.tech(m).v[3] != 0 {
            // notifyComponents：别的塔都要重新收、重新发
            for q in self.radio_peers(bp, m) {
                if let Some(&om) = self.lv.radios.get(&q) {
                    let v = &mut self.tech(om).v;
                    v[3] = 1;
                    v[4] = 1;
                }
            }
            self.tech(m).v[3] = 0;
        }
        if self.tech(m).v[4] != 0 {
            let mut got = [0i32; 16];
            if self.tech(m).v[1] != 0 {
                for q in self.radio_peers(bp, m) {
                    let om = self.lv.radios[&q];
                    let e = &self.tech_ref(om).unwrap().ext;
                    for i in 0..16 {
                        got[i] = got[i].max(e[SEND + i]);
                    }
                }
            }
            let t = self.tech(m);
            t.ext[RECV..RECV + 16].copy_from_slice(&got);
            t.v[4] = 0;
            self.lv.mark(m);
            // bundleConnection.markDirty：顶上的捆绑接线器所在的网重算
            if let Some(q) = self.mb_abs(m, id, IO + IVec3::Y) {
                self.rs_refresh(q);
            }
        }
    }

    /// 拆了（原版没有，见文件头）。
    pub(crate) fn radio_removed(&mut self, m: IVec3) {
        self.lv.radios.retain(|_, v| *v != m);
    }

    /// 捆绑接线器贴着塔的这一格：IO 口送进网的（updateInput：收到的 16 路）。
    pub(crate) fn radio_bundle_input(&mut self, cell: IVec3, side: usize) -> Option<[u8; 16]> {
        let (m, here, id) = self.radio_port(cell, side)?;
        if here != IO {
            return None;
        }
        let _ = id;
        self.radio_prepare(m);
        let e = &self.tech(m).ext;
        Some(std::array::from_fn(|i| e[RECV + i].clamp(0, 255) as u8))
    }

    /// 网里别的值告诉塔（onChange）：IO 口 = 要发的；控制口 = 最强那一路的存的频率。
    pub(crate) fn radio_bundle_change(&mut self, cell: IVec3, side: usize, values: [u8; 16]) {
        let Some((m, here, _)) = self.radio_port(cell, side) else { return };
        self.radio_prepare(m);
        let t = self.tech(m);
        if here == IO {
            if (0..16).any(|i| t.ext[SEND + i] != values[i] as i32) {
                for i in 0..16 {
                    t.ext[SEND + i] = values[i] as i32;
                }
                t.v[3] = 1;
            }
        } else if here == CONTROL {
            let (mut max, mut idx) = (0u8, None);
            for (i, &v) in values.iter().enumerate() {
                if v > max {
                    (max, idx) = (v, Some(i));
                }
            }
            if let Some(i) = idx {
                t.v[0] = t.ext[SAVED + i];
                t.v[4] = 1;
            }
        }
    }

    /// 这一格是塔的 IO / 控制口、问的是顶面：(主方块, 模板位置, 方块)。
    fn radio_port(&self, cell: IVec3, side: usize) -> Option<(IVec3, IVec3, BlockId)> {
        let id = self.get(cell);
        if super::machine::mb_of(id) != Some(Mb::RadioTower) {
            return None;
        }
        let (m, here) = self.mb_master(cell, id)?;
        ((here == IO || here == CONTROL) && self.mb_dir(m, id, IVec3::Y) == Some(side)).then_some((m, here, id))
    }

    /// 界面拖频率条 / 读存的频率（RadioTowerMenu.receiveMessageFromScreen，之后 markSendAndReceiveDirty）。
    pub fn radio_set_frequency(&mut self, m: IVec3, f: i32) {
        self.radio_prepare(m);
        let v = &mut self.tech(m).v;
        v[0] = f.clamp(FREQ_MIN, FREQ_MAX);
        v[3] = 1;
        v[4] = 1;
        self.lv.mark(m);
    }

    /// 存当前频率到第 i 个颜色。
    pub fn radio_save(&mut self, m: IVec3, i: usize) {
        self.radio_prepare(m);
        let t = self.tech(m);
        if i < 16 {
            t.ext[SAVED + i] = t.v[0];
        }
        t.v[3] = 1;
        t.v[4] = 1;
        self.lv.mark(m);
    }

    /// 界面上的点：范围里同频在线的塔，相对位置按最远的缩到 1（NearbyComponents.fromCtx）。
    pub fn radio_nearby(&self, m: IVec3) -> Vec<DVec3> {
        let id = self.get(m);
        let bp = self.radio_broadcast(m, id);
        let list: Vec<DVec3> = self.radio_peers(bp, m).into_iter().map(|q| (q - bp).as_dvec3()).collect();
        let far = list.iter().map(|v| v.length()).fold(0.0, f64::max);
        list.into_iter().map(|v| v / far).collect()
    }

    /// 存的 16 个频率。
    pub fn radio_saved(&self, m: IVec3) -> [i32; 16] {
        let e = self.tech_ref(m).map_or(&[][..], |t| &t.ext[..]);
        std::array::from_fn(|i| e.get(SAVED + i).copied().unwrap_or(FREQ_DEFAULT))
    }
}
