//! 玩家身上看得见的：背上的鞘翅、背包、护甲这些，从物品栏和模组加的格子（`game::extra`）里取。

use glam::{Mat4, Vec3};
use world::BlockId;

use crate::blockitem::Verts;
use crate::inventory::Inventory;
use ::game::extra::elytra;

/// 身上看得见的。
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Gear {
    pub wings: bool,
    /// 背后画着的物品（模组的背包之类）和离背多远。
    pub back_item: Option<(sim::item::Stack, f32)>,
    /// 穿着胸甲（披风往外让一点）。
    pub chest: bool,
    /// 盔甲格里的（0 脚 1 腿 2 胸 3 头）和额外格子里露在外面的，给模组画。
    pub armor: [Option<sim::item::Stack>; 4],
    pub extra: Vec<(String, sim::item::Stack)>,
    /// 副手拿的。
    pub offhand: Option<sim::item::Stack>,
    /// 正在挥的是副手。
    pub swing_off: bool,
    /// 联机时的别人。
    pub other: bool,
    /// 皮肤、披风。
    pub look: crate::skins::Look,
}

/// 身上看得见的东西怎么取。
pub trait Worn {
    /// 身上看得见的。
    fn gear(&self) -> Gear;
}

impl Worn for Inventory {
    fn gear(&self) -> Gear {
        let c = &self.extra;
        let back = c.wings().into_iter().any(|k| c.slots[k].clone().is_some_and(|s| elytra(&s) && !c.hidden[k]));
        Gear { wings: back || self.armor[2].clone().is_some_and(|s| elytra(&s)), back_item: self.worn_on_back(), chest: self.armor[2].clone().is_some_and(|s| s.name().ends_with("_chestplate")), armor: self.armor.clone(), extra: exposed(c), offhand: self.offhand.clone(), swing_off: false, other: false, look: Default::default() }
    }
}

/// 额外格子里露在外面的。
fn exposed(c: &sim::hooks::ExtraSlots) -> Vec<(String, sim::item::Stack)> {
    let shown = c.table().slots().iter().zip(c.slots.iter().zip(&c.hidden));
    shown.filter_map(|(at, (s, hidden))| Some((at.id.to_string(), s.clone()?)).filter(|_| !hidden)).collect()
}

/// 模组画穿着的东西（mod-armor）：`parts` 是头、身体、右臂、左臂、右腿、左腿。
pub fn worn_layers(verts: &mut Verts, content: &modapi::client::render::RenderContent, cam_pos: glam::DVec3, ctx: modapi::client::worn::WornCtx) {
    if ctx.armor.iter().all(Option::is_none) && ctx.extra.is_empty() {
        return;
    }
    let mut g = crate::modworld::ModWorld { verts, mode: crate::modworld::Mode::Layer, cam_pos };
    if content.has_worn() {
        content.fire_worn(&mut g, &ctx);
    } else {
        // 物品栏里的小人、盔甲架没带着模组内容来
        modapi::client::render::RenderContent::of(&crate::hooks::shared()).fire_worn(&mut g, &ctx);
    }
}

/// 画背上的背包。body = 身体部件 → 世界（相对相机）。
pub fn worn(out: &mut Verts, body: &Mat4, gear: &Gear, light: [f32; 2]) {
    if let Some((s, z)) = gear.back_item.clone()
        && let Some(p) = crate::blockitem::paint_stack(&s, true, crate::blockitem::At::Gui)
    {
        // BackpackLayerRenderer.translateRotateAndScale：身体骨骼 → 转 Y180、Z180 → 平移 (0, −0.25, z)；WORN 摆法是原样，再挪到中心
        let m = *body * Mat4::from_rotation_x(std::f32::consts::PI) * Mat4::from_translation(Vec3::new(0.0, -0.25, z)) * Mat4::from_translation(Vec3::splat(-0.5));
        crate::blockitem::emit_paint(out, &p, &m, &Mat4::IDENTITY, light, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Stack;
    use crate::testkit::curios_inv;

    /// 背饰、腰带、头一个护符格的格号。
    const BACK: usize = 0;
    const BELT: usize = 1;
    const CHARM: usize = 2;

    // curios / 饰品栏的格子 / 背上的鞘翅能飞
    #[test]
    fn slots_and_wings() {
        let st = |n: &str| Stack::named(n, 1).unwrap();
        let mut inv = curios_inv();
        let t = inv.extra.table().clone();
        assert_eq!([::game::extra::BACK, ::game::extra::BELT, "curios:charm"].map(|id| t.index(id)), [Some(BACK), Some(BELT), Some(CHARM)]);
        let fits = |k, id| ::game::extra::fits(&t, k, id);
        assert!(fits(CHARM, st("clock").id) && fits(CHARM + 2, st("compass").id) && !fits(BACK, st("clock").id));
        assert!(inv.wear_wings(st("elytra")).is_none());
        assert!(inv.extra.slots[BACK].is_some() && inv.armor[2].is_none());
        assert!(inv.gear().wings && inv.wings().is_some());
        inv.extra.hidden[BACK] = true;
        assert!(!inv.gear().wings && inv.wings().is_some(), "藏起来照样能飞");
        // 背饰占着：鞘翅穿胸口
        inv.extra.clear();
        inv.extra.slots[BACK] = Some(st("stone"));
        inv.wear_wings(st("elytra"));
        assert!(inv.armor[2].is_some() && inv.gear().wings);
        // 没装饰品栏：穿胸口
        let mut bare = Inventory::default();
        assert!(bare.wear_wings(st("elytra")).is_none());
        assert!(bare.armor[2].is_some() && bare.gear().wings && bare.wings().is_some());
    }
}
