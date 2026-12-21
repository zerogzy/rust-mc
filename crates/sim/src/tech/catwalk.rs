//! 栈道（CatwalkBlock）和栈道楼梯（CatwalkStairsBlock）：潜行拿锤子点哪边就开关哪边的栏杆；钢 / 铝的能拿染料点一下换栏杆颜色（不耗染料）。
//! 碰撞箱（栏杆 1.625 / 楼梯 1.5 高）由导出数据按状态给。

use crate::level::{Kind, kind};
use crate::place::{Edits, Use, facing_of, withb, with, E, N, S, W};
use world::blocks::reg;

fn dyeable(id: world::BlockId) -> bool {
    !reg().block(id).name.starts_with("treated_")
}

impl Edits<'_> {
    /// CatwalkBlock.useHammer / CatwalkStairsBlock.useHammer：只在潜行时；按点的位置相对方块中心选边。
    pub(crate) fn catwalk_hammer(&mut self, u: &Use) -> bool {
        let p = u.pos;
        let id = self.get(p);
        let k = kind(id);
        if !matches!(k, Kind::IeCatwalk | Kind::IeCatwalkStairs) || !u.shift {
            return false;
        }
        let hit = u.point - p.as_dvec3() - 0.5;
        let prop = if k == Kind::IeCatwalk {
            match (hit.x * hit.x > hit.z * hit.z, hit.x < 0.0, hit.z < 0.0) {
                (true, true, _) => "west",
                (true, false, _) => "east",
                (false, _, true) => "north",
                _ => "south",
            }
        } else {
            let left = match facing_of(id) {
                N => hit.x < 0.0,
                S => hit.x >= 0.0,
                W => hit.z >= 0.0,
                E => hit.z < 0.0,
                _ => hit.x < 0.0,
            };
            if left { "railing_left" } else { "railing_right" }
        };
        let on = reg().is(id, prop, "true");
        self.set(p, withb(id, prop, !on));
        true
    }

    /// CatwalkBlock.useItemOn：拿染料点能染色的栈道。
    pub(crate) fn catwalk_dye(&mut self, p: glam::IVec3, id: world::BlockId, held: &str) -> bool {
        if !dyeable(id) {
            return false;
        }
        let Some(c) = held.strip_suffix("_dye").filter(|c| crate::item::firework_dye(&format!("{c}_dye")).is_some()) else {
            return false;
        };
        self.set(p, with(id, "dye", c));
        true
    }
}
