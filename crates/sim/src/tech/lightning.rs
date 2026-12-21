//! 避雷针（LightningRodLogic）。
//!
//! 主方块 (1,1,1) 正上方隔一格起一根钢围栏柱，柱顶连着的钢围栏（最多 256 格）是“网”；下雨/打雷时每 128 刻按
//! 网的大小和高度算一次概率劈下来（只看不伤），存进 lightning_output = 16,000,000 FE，每刻往四面隔两格的接口推。
//! 偏差：原版网缓存 256 刻，这里只在要劈的那刻现算（结果一样，省得存）；概率里的 maxBuildHeight 用原版的 320，
//! 不用本引擎的 2048 世界高度，免得劈中率掉成 1/6。

use crate::place::Edits;
use glam::IVec3;
use world::BlockId;
use world::blocks::reg;

pub const OUTPUT: i64 = 16_000_000;
const MASTER: IVec3 = IVec3::new(1, 1, 1);
const VANILLA_HEIGHT: i32 = 320;

/// 能量口：y == 1 且 x + z 是奇数（四面中间那格），哪一面都行。
pub fn is_port(here: IVec3) -> bool {
    here.y == 1 && (here.x + here.z) % 2 == 1
}

impl Edits<'_> {
    fn steel_fence(&self, p: IVec3) -> bool {
        reg().block(self.get(p)).name == "steel_fence"
    }

    /// getFenceNet：(高度, 网上各格)；不成就是空。
    fn fence_net(&self, top: IVec3) -> (i32, Vec<IVec3>) {
        let (mut height, mut broken, mut last) = (0, false, None);
        for y in top.y + 2..world::WORLD_HEIGHT - 1 {
            let p = IVec3::new(top.x, y, top.z);
            if !broken && self.steel_fence(p) {
                height += 1;
                last = Some(p);
            } else {
                if self.get(p) != world::AIR {
                    return (0, Vec::new());
                }
                broken = true;
            }
        }
        let Some(last) = last else { return (0, Vec::new()) };
        let mut open = std::collections::VecDeque::from([last]);
        let mut closed: Vec<IVec3> = Vec::new();
        while let Some(n) = open.pop_front() {
            if closed.len() >= 256 {
                break;
            }
            if !closed.contains(&n) && self.steel_fence(n) {
                closed.push(n);
                open.extend([IVec3::NEG_X, IVec3::X, IVec3::NEG_Z, IVec3::Z, IVec3::Y].map(|d| n + d));
            }
        }
        (height, closed)
    }

    pub(crate) fn lightning_tick(&mut self, m: IVec3, id: BlockId) {
        // 四面：主方块往外两格，问朝着避雷针的那面
        if self.tech(m).energy > 0 {
            for d in [IVec3::NEG_Z, IVec3::Z, IVec3::X, IVec3::NEG_X] {
                let (Some(q), Some(side)) = (self.mb_abs(m, id, MASTER + d * 2), self.mb_dir(m, id, -d)) else { continue };
                let have = self.tech(m).energy.min(i32::MAX as i64) as i32;
                let got = self.fe_receive(q, side, have, false);
                self.tech(m).energy -= got as i64;
            }
        }
        let (thunder, rain) = (self.lv.weather.is_thundering(), self.lv.weather.is_raining());
        if self.lv.time % 128 != 0 || !(thunder || rain && self.int(10) == 0) {
            return;
        }
        let Some(top) = self.mb_abs(m, id, MASTER) else { return };
        let (height, net) = self.fence_net(top);
        if net.is_empty() {
            return;
        }
        let i = height + net.len() as i32;
        let origin_y = self.mb_origin_y(m, id);
        if self.int(4096 * VANILLA_HEIGHT) < i * (origin_y + i) {
            let at = net[self.int(net.len() as i32) as usize];
            self.tech(m).energy = OUTPUT;
            self.lv.mark(m);
            self.lv.strike_as(at, true);
        }
    }

    /// getAbsoluteOrigin().getY()：模板 (0,0,0) 那格的 y。
    fn mb_origin_y(&self, m: IVec3, id: BlockId) -> i32 {
        self.mb_abs(m, id, IVec3::ZERO).map_or(m.y - 1, |p| p.y)
    }
}
