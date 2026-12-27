//! 玩家身上看得见的：背上的鞘翅、背上腰上的枪、背包、护甲这些，从物品栏和模组加的格子（`game::extra`）里取。

use glam::{Mat4, Vec3};
use world::BlockId;

use crate::blockitem::{Solid, Verts};
use crate::guns::data::gun_of;
use crate::inventory::Inventory;
use ::game::extra::{BACK, BELT, elytra};

/// 身上看得见的。
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Gear {
    pub wings: bool,
    /// 背上、腰上的枪。
    pub guns: [Option<(BlockId, u32)>; 2],
    /// 背后画着的物品（模组的背包之类）和离背多远。
    pub back_item: Option<(sim::item::Stack, f32)>,
    /// 戴着森罗的草帽：Some(带花)。
    pub hat: Option<bool>,
    /// 胸口挂着森罗酒馆的彩灯串（StringLightsLayer）。
    pub lights: Option<BlockId>,
    /// 穿着的屠宰工艺衣服（0 脚 1 腿 2 胸 3 头）。
    pub butcher: [Option<BlockId>; 4],
    /// 穿着胸甲（披风往外让一点）。
    pub chest: bool,
    /// 盔甲格里的（0 脚 1 腿 2 胸 3 头）和额外格子里露在外面的，给模组画。
    pub armor: [Option<sim::item::Stack>; 4],
    pub extra: Vec<(String, sim::item::Stack)>,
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
        let gun = |id: &str| c.shown(id).filter(|s| gun_of(s.id).is_some()).map(|s| (s.id, s.tag));
        let back = c.wings().into_iter().any(|k| c.slots[k].is_some_and(|s| elytra(&s) && !c.hidden[k]));
        Gear { wings: back || self.armor[2].is_some_and(|s| elytra(&s)), guns: [gun(BACK), gun(BELT)], back_item: self.worn_on_back(), hat: self.armor[3].and_then(|s| ::game::wear::straw_hat(s.id)), lights: self.armor[2].map(|s| s.id).filter(|&id| ::game::wear::string_lights(id)), butcher: self.armor.map(|s| s.map(|s| s.id)), chest: self.armor[2].is_some_and(|s| s.name().ends_with("_chestplate")), armor: self.armor, extra: exposed(c), other: false, look: Default::default() }
    }
}

/// 额外格子里露在外面的。
fn exposed(c: &sim::hooks::ExtraSlots) -> Vec<(String, sim::item::Stack)> {
    let shown = c.table().slots().iter().zip(c.slots.iter().zip(&c.hidden));
    shown.filter_map(|(at, (s, hidden))| Some((at.id.to_string(), (*s)?)).filter(|_| !hidden)).collect()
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

/// 画背上、腰上的枪。body = 身体部件 → 世界（相对相机）。
pub fn worn(out: &mut Verts, body: &Mat4, gear: &Gear, light: [f32; 2]) {
    let turn = |x: f32, y: f32, z: f32| Mat4::from_rotation_z(z.to_radians()) * Mat4::from_rotation_y(y.to_radians()) * Mat4::from_rotation_x(x.to_radians());
    // 身体部件 y 朝下、−x 是右手边、+z 是背后（单位：格）
    let at = [
        Mat4::from_translation(Vec3::new(0.0, 0.36, 0.2)) * turn(0.0, 0.0, 45.0),
        Mat4::from_translation(Vec3::new(-0.3, 0.72, 0.0)) * turn(0.0, 90.0, 0.0) * turn(0.0, 0.0, -60.0),
    ];
    if let Some((s, z)) = gear.back_item
        && let Some(p) = crate::blockitem::paint_stack(&s, true, crate::blockitem::At::Gui)
    {
        // BackpackLayerRenderer.translateRotateAndScale：身体骨骼 → 转 Y180、Z180 → 平移 (0, −0.25, z)；WORN 摆法是原样，再挪到中心
        let m = *body * Mat4::from_rotation_x(std::f32::consts::PI) * Mat4::from_translation(Vec3::new(0.0, -0.25, z)) * Mat4::from_translation(Vec3::splat(-0.5));
        crate::blockitem::emit_paint(out, &p, &m, &Mat4::IDENTITY, light, false);
    }
    // StringLightsLayer：身体骨骼 → (0, −0.1875, −0.4375) → 转 Y180 → 缩放 (−0.625, −0.625, 0.625) → 物品的 head 摆法
    if let Some(look) = gear.lights.and_then(|id| crate::blockitem::paint(id, 0, false)) {
        let head = world::visual::Display { rot: [0.0, -180.0, 0.0], trans: [0.0, -12.25, -1.0], scale: [1.0; 3] };
        let m = *body * Mat4::from_translation(Vec3::new(0.0, -0.1875, -0.4375)) * Mat4::from_rotation_y(std::f32::consts::PI) * Mat4::from_scale(Vec3::new(-0.625, -0.625, 0.625)) * crate::blockitem::display(&head, false);
        crate::blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, light, false);
    }
    for (g, at) in gear.guns.iter().zip(at) {
        let Some((id, tag)) = *g else { continue };
        let at = *body * at * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0)) * crate::guns::view::side(id);
        out.solids.push(Solid { id, tag, at, light });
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

    // curios / 饰品栏的格子 / 背上的鞘翅能飞；背着枪
    #[test]
    fn slots_and_wings() {
        let st = |n: &str| Stack::named(n, 1).unwrap();
        let [ak, pistol] = ["ak47", "glock17"].map(|n| world::blocks::reg().item(n).unwrap_or_else(|| panic!("{n}")));
        let mut inv = curios_inv();
        let t = inv.extra.table().clone();
        assert_eq!([::game::extra::BACK, ::game::extra::BELT, "curios:charm"].map(|id| t.index(id)), [Some(BACK), Some(BELT), Some(CHARM)]);
        let fits = |k, id| ::game::extra::fits(&t, k, id);
        assert!(fits(BACK, ak) && !fits(BELT, ak) && fits(BELT, pistol) && fits(BACK, pistol) && !fits(CHARM, ak));
        assert!(fits(CHARM, st("clock").id) && fits(CHARM + 2, st("compass").id) && !fits(BACK, st("clock").id));
        assert!(inv.wear_wings(st("elytra")).is_none());
        assert!(inv.extra.slots[BACK].is_some() && inv.armor[2].is_none());
        assert!(inv.gear().wings && inv.wings().is_some());
        inv.extra.hidden[BACK] = true;
        assert!(!inv.gear().wings && inv.wings().is_some(), "藏起来照样能飞");
        // 背着枪：鞘翅穿胸口
        inv.extra.clear();
        inv.extra.slots[BACK] = Some(Stack::new(ak, 1));
        inv.wear_wings(st("elytra"));
        assert!(inv.armor[2].is_some() && inv.gear().wings && inv.gear().guns[0].is_some());
        // 没装饰品栏：穿胸口
        let mut bare = Inventory::default();
        assert!(bare.wear_wings(st("elytra")).is_none());
        assert!(bare.armor[2].is_some() && bare.gear().wings && bare.wings().is_some());
    }

    #[test]
    fn drawing() {
        let gun = |n: &str| Some(Stack::new(world::blocks::reg().item(n).unwrap(), 1));
        let stone = Some(Stack::new(world::STONE, 3));
        let mut inv = curios_inv();
        inv.extra.slots[BACK] = gun("ak47");
        inv.items[0] = stone;
        // 拔到旁边的空格，再按一下收回去
        assert!(inv.draw(BACK) && inv.selected == 1 && inv.items[1] == gun("ak47") && inv.extra.slots[BACK].is_none());
        assert!(inv.draw(BACK) && inv.items[1].is_none() && inv.extra.slots[BACK] == gun("ak47"));
        // 快捷栏满：手里的挪进背包
        inv.items[..9].fill(stone);
        assert!(inv.draw(BACK) && inv.items[1] == gun("ak47") && inv.items[9] == stone);
        // 全满：不动
        let mut full = curios_inv();
        full.items.fill(stone);
        full.extra.slots[BACK] = gun("ak47");
        assert!(!full.draw(BACK) && full.extra.slots[BACK] == gun("ak47") && full.items[0] == stone);
        // 长枪挂不到腰上
        let mut inv = curios_inv();
        inv.items[0] = gun("ak47");
        assert!(inv.draw(BELT) && inv.items[0] == gun("ak47") && inv.extra.slots[BELT].is_none());
    }
}
