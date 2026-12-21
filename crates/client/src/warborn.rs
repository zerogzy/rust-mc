//! WarBorn Renewed：护甲穿在身上和盔甲架上（GeckoLib GeoArmorRenderer 的骨头规则）、护甲数值、穿脱声音、
//! 夜视仪（O 键）和电子战背包（L 键）开关、望远镜。数值和物品表在 world/src/warborn.rs，伤害在 sim/src/vitals.rs。
//! 物品的 tag 第 0 位：护甲 = 夜视仪放下（NVG_DOWN），电子战背包 = 开着（REB_ENABLED）。换迷彩（护甲 + 染料）时跟着走。
//! 模组作者保留所有权利：只自己用，发布前必须拿到授权或换掉。

use glam::{Mat4, Vec3};
use world::BlockId;
use world::warborn::{self as wb, Attr, MATS, Piece};

use crate::blockitem::{Geo, Verts};
use crate::curio;
use crate::guns::look;
use crate::inventory::Inventory;
use crate::player_model::PartPose;

pub fn piece(id: BlockId) -> Option<&'static Piece> {
    wb::piece(sim::item::name(id))
}

pub fn is_binocular(id: BlockId) -> bool {
    sim::item::name(id) == wb::BINOCULAR
}

/// 森罗的草帽（StrawHatItem：头盔，农夫材质，护甲 3）：Some(带花)。
pub fn straw_hat(id: BlockId) -> Option<bool> {
    match sim::item::name(id) {
        "straw_hat" => Some(false),
        "straw_hat_flower" => Some(true),
        _ => None,
    }
}

/// 穿哪个盔甲格（3 头、2 胸、1 腿）。
pub fn armor_slot(id: BlockId) -> Option<usize> {
    piece(id).map(|p| p.slot).or(straw_hat(id).map(|_| 3)).or(sim::food::bc::armor(id).map(|a| a.0))
}

/// 森罗酒馆的彩灯串（StringLightsBlockItem.getEquipmentSlot = CHEST：能放进胸甲格，右键还是放方块）。
pub fn string_lights(id: BlockId) -> bool {
    sim::item::name(id).starts_with("string_lights_")
}

/// 能穿进第 k 个盔甲格。
pub fn fits_armor(k: usize, id: BlockId) -> bool {
    armor_slot(id) == Some(k) || k == 2 && string_lights(id)
}

/// WarBorn 新加的饰品格各放什么（data/curios/tags/item/*.json）；背上还能放电子战背包。
pub fn fits_curio(k: usize, id: BlockId) -> bool {
    let n = sim::item::name(id);
    match k {
        curio::BACK => wb::is_reb(n),
        curio::ARMS => n == "arm_bandage",
        curio::LEGS => n == "leg_bandage",
        curio::HOOD => n.starts_with("ghillie_helmet_"),
        curio::TOP => n.starts_with("ghillie_body_"),
        curio::PANTS => n.starts_with("ghillie_legs_"),
        _ => false,
    }
}

/// 身上护甲加起来（只算盔甲格里的：护甲的属性修饰符只对自己那个盔甲格生效，饰品栏里的不算）。
/// 原版属性的上下限：护甲 0..30、韧性 0..20、击退抗性 0..1；WarBorn 的防弹 0..1、防护等级 0..6、爆炸倍率 0..2。
pub fn guard(inv: &Inventory) -> sim::vitals::Guard {
    let mut g = sim::vitals::Guard::default();
    let (mut bullet, mut class, mut blast) = (0.0, 0.0, 0.0);
    for (k, s) in inv.armor.iter().enumerate() {
        let Some(p) = s.and_then(|s| piece(s.id)).filter(|p| p.slot == k) else { continue };
        let m = &MATS[p.mat];
        g.armor += p.defense() as f32;
        g.toughness += m.toughness;
        g.knockback += m.knockback;
        bullet += p.attr(Attr::Bullet);
        class += p.attr(Attr::Class);
        blast += p.attr(Attr::Blast);
    }
    if inv.armor[3].is_some_and(|s| straw_hat(s.id).is_some()) {
        g.armor += 3.0;
    }
    // 屠宰工艺的衣服：BCArmorMaterial 每件护甲 1、韧性 0
    for (k, s) in inv.armor.iter().enumerate() {
        if s.is_some_and(|s| sim::food::bc::armor(s.id).is_some_and(|a| a.0 == k)) {
            g.armor += 1.0;
        }
    }
    g.armor = g.armor.clamp(0.0, 30.0);
    g.toughness = g.toughness.clamp(0.0, 20.0);
    g.knockback = g.knockback.clamp(0.0, 1.0);
    g.bullet = bullet.clamp(0.0, 1.0);
    g.class = class.clamp(0.0, 6.0) as u8;
    // blastResistance 存的是 −防爆率，ADD_MULTIPLIED_BASE：1 × (1 + Σ)
    g.blast = (1.0 - blast).clamp(0.0, 2.0);
    g.lower = inv.armor[..2].iter().filter(|s| s.is_some()).count() as u8;
    g
}

/// 盔甲格换了东西没有（声音）、夜视仪什么时候扳的（动画）。
#[derive(Default)]
pub struct State {
    last: [Option<BlockId>; 4],
    ticks: u32,
    /// 夜视仪上次扳动是第几刻；头上换了顶头盔也从头播（GeckoLib 换了物品，动画控制器重新开始）。
    flipped: u64,
    helmet: Option<(BlockId, u32)>,
}

impl State {
    /// 每刻：算护甲、换了护甲出声。
    pub fn tick(&mut self, p: &mut sim::player::Player, inv: &Inventory, now: u64) {
        p.vitals.guard = guard(inv);
        self.ticks += 1;
        for k in 0..4 {
            let now = inv.armor[k].map(|s| s.id);
            let was = std::mem::replace(&mut self.last[k], now);
            // WarbornSoundHandler：进世界 20 刻以后，换了另一种东西才响；原版 Equipable 的声音只在穿上时响
            if now == was || self.ticks <= 20 {
                continue;
            }
            let head = k == 3;
            if was.and_then(piece).is_some() {
                p.sound(if head { "warborn.armor.helmet_unequip" } else { "warborn.armor.body_unequip" }, 1.0, 1.0, 0.0);
            }
            if let Some(n) = now.filter(|&id| fits_armor(k, id)) {
                let Some(pc) = piece(n) else {
                    // 草帽、屠宰工艺的衣服：原版 ArmorItem 穿上的声音（农夫材质 / BCArmorMaterial = 皮革）
                    p.sound("item.armor.equip_leather", 1.0, 1.0, 0.0);
                    continue;
                };
                p.sound(MATS[pc.mat].sound, 1.0, 1.0, 0.0);
                p.sound(if head { "warborn.armor.helmet_equip" } else { "warborn.armor.body_equip" }, 1.0, 1.0, 0.0);
            }
        }
        let helmet = inv.armor[3].map(|s| (s.id, s.tag));
        if helmet.map(|h| h.0) != self.helmet.map(|h| h.0) {
            self.flipped = now;
        }
        self.helmet = helmet;
    }

    /// 夜视仪动画放了几刻。
    pub fn age(&self, now: u64) -> f32 {
        now.saturating_sub(self.flipped) as f32
    }

    /// NVGToggleHandler：头上的夜视仪放下 / 翻起。
    pub fn toggle_nvg(&mut self, p: &mut sim::player::Player, inv: &mut Inventory, now: u64) {
        let Some(h) = inv.armor[3].as_mut().filter(|h| piece(h.id).is_some_and(|p| p.vision > 0)) else { return };
        h.tag ^= 1;
        let on = h.tag & 1 != 0;
        // WarbornSoundPlayer.playVisionToggle：开 0.95、关 1.05 的音调
        p.sound(if on { "warborn.vision.nvg_enable" } else { "warborn.vision.nvg_disable" }, 1.0, if on { 0.95 } else { 1.05 }, 0.0);
        self.flipped = now;
    }
}

/// RebBackpackToggleHandler：背上的电子战背包开关（没有声音；干扰无人机要 wrbdrones 模组，这里只有开关和提示）。
pub fn toggle_reb(inv: &mut Inventory) {
    if let Some(s) = inv.curios.slots[curio::BACK].as_mut().filter(|s| wb::is_reb(sim::item::name(s.id))) {
        s.tag ^= 1;
    }
}

/// 屏幕效果（vision.wgsl）：夜视仪放下了 1..3（VisionShaderRegistry 先登记的夜视仪优先），举着望远镜 4。
pub fn vision(inv: &Inventory, scoping: bool) -> u32 {
    let nvg = inv.armor[3].filter(|s| s.tag & 1 != 0).and_then(|s| piece(s.id)).filter(|p| p.slot == 3).map_or(0, |p| p.vision as u32);
    if nvg > 0 {
        nvg
    } else if scoping {
        4
    } else {
        0
    }
}

/// 身上要画的 WarBorn 东西：(物品, tag, 按哪个盔甲格的规则显示：3 头 2 胸 1 腿)。
pub type Wear = [Option<(BlockId, u32, u8)>; 9];

/// 盔甲格 + 饰品栏（WarbornCuriosArmorLayer：饰品栏里的护甲按它自己的类型画，电子战背包按胸口画）。
pub fn wear(inv: &Inventory) -> Wear {
    let mut w: Wear = [None; 9];
    let mut n = 0;
    let mut add = |s: Option<(BlockId, u32, u8)>| {
        if s.is_some() && n < w.len() {
            w[n] = s;
            n += 1;
        }
    };
    for k in [3, 2, 1] {
        add(inv.armor[k].filter(|s| fits_armor(k, s.id)).map(|s| (s.id, s.tag, k as u8)));
    }
    let c = &inv.curios;
    for k in [curio::ARMS, curio::LEGS, curio::HOOD, curio::TOP, curio::PANTS] {
        add(c.slots[k].filter(|_| !c.hidden[k]).and_then(|s| piece(s.id).map(|p| (s.id, s.tag, p.slot as u8))));
    }
    add(c.slots[curio::BACK].filter(|s| !c.hidden[curio::BACK] && wb::is_reb(sim::item::name(s.id))).map(|s| (s.id, s.tag, 2)));
    w
}

/// 人形模型各部件现在的姿势（HumanoidModel：头、身子、右臂、左臂、右腿、左腿）和显示哪些。
pub struct Body {
    /// 模型坐标 → 画的坐标（LivingEntityRenderer 那套翻转、缩放都在里面）。
    pub root: Mat4,
    pub parts: [PartPose; 6],
    pub head: bool,
    pub body: bool,
    /// 夜视仪动画放了几刻（None = 不放：盔甲架）。
    pub age: Option<f32>,
}

/// 屠宰工艺的衣服（ButcherCraftArmorItem → HumanoidArmorLayer）：armor[k] = 第 k 个盔甲格穿的（0 脚 1 腿 2 胸 3 头）。
/// 哪个格子露哪几块照 setPartVisibility；头套还把身子那块也画出来（getHumanoidArmorModel 里 body.visible = true）。
pub fn butcher_worn(verts: &mut Verts, b: &Body, armor: [Option<BlockId>; 4], light: [f32; 2]) {
    for (k, id) in armor.iter().enumerate() {
        let Some(id) = *id else { continue };
        let Some((slot, model, tex)) = sim::food::bc::armor(id).filter(|a| a.0 == k) else { continue };
        let (Some(m), Some(t)) = (crate::boxes::model(&format!("BcArmor.{model}")), crate::boxes::texture(&format!("bc_armor_{tex}"))) else { continue };
        let hood = sim::food::bc::shows_body(id);
        let on = |n: &str| -> Option<Mat4> {
            let (i, shown) = match n {
                "head" | "hat" => (0, slot == 3),
                "body" => (1, slot == 2 || slot == 1 || hood),
                "right_arm" => (2, slot == 2),
                "left_arm" => (3, slot == 2),
                "right_leg" => (4, slot <= 1),
                "left_leg" => (5, slot <= 1),
                _ => return None,
            };
            let ok = shown && if i == 0 { b.head } else { b.body };
            ok.then(|| b.root * b.parts[i].matrix())
        };
        m.emit_on(&mut verts.solid, &on, t, light);
    }
}

/// 盔甲架（ArmorStandArmorModel 的默认姿势：右臂 −15°/10°、左臂 −10°/−10°、腿 ±1°，头往下 1 像素、腿在 11）。
pub fn stand_body(root: Mat4) -> Body {
    let d = |x: f32, y: f32, z: f32| Vec3::new(x, y, z) * (std::f32::consts::PI / 180.0);
    let at = |x: f32, y: f32, r: Vec3| PartPose { x, y, z: 0.0, x_rot: r.x, y_rot: r.y, z_rot: r.z };
    Body {
        root,
        parts: [
            at(0.0, 1.0, Vec3::ZERO),
            at(0.0, 0.0, Vec3::ZERO),
            at(-5.0, 2.0, d(-15.0, 0.0, 10.0)),
            at(5.0, 2.0, d(-10.0, 0.0, -10.0)),
            at(-1.9, 11.0, d(1.0, 0.0, 1.0)),
            at(1.9, 11.0, d(-1.0, 0.0, -1.0)),
        ],
        head: true,
        body: true,
        age: None,
    }
}

/// 一件东西的模型：护甲、电子战背包。
fn model(id: BlockId) -> Option<std::sync::Arc<look::Look>> {
    if let Some(p) = piece(id) {
        return look::warborn(p.geo, p.anim, p.tex);
    }
    let n = sim::item::name(id);
    let v = n.strip_prefix("reb_backpack_")?;
    look::warborn("reb-backpack", None, &format!("reb-backpack-{v}"))
}

/// GeoArmorRenderer：把 armorHead / armorBody / armorRightArm … 对到人形模型的部件上，按格子只显示对应的几根。
pub fn worn(out: &mut Verts, b: &Body, wear: &Wear, light: [f32; 2]) {
    // renderToBuffer：translate(0, 24/16, 0) → scale(−1, −1, 1)
    let base = b.root * Mat4::from_translation(Vec3::new(0.0, 1.5, 0.0)) * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
    let [head, body, ra, la, rl, ll] = b.parts;
    for &(id, tag, slot) in wear.iter().flatten() {
        let Some(l) = model(id) else { continue };
        let m = &l.model;
        // nvg_toggle 控制器：放下 / 翻起，放完停在最后一帧（thenPlayAndHold）
        let anim = b.age.and_then(|age| l.anims.get(if tag & 1 != 0 { "nvg_down" } else { "nvg_up" }).map(|a| (a.clone(), (age as f64).min(a.len))));
        let mut mats: Vec<Mat4> = Vec::with_capacity(m.bones.len());
        let mut show: Vec<bool> = Vec::with_capacity(m.bones.len());
        for (i, bone) in m.bones.iter().enumerate() {
            let mut pose = geo::Pose::rest(bone.rot);
            if let Some((a, t)) = &anim {
                let [r, p] = a.sample(i as u16, *t);
                pose.rot += r.unwrap_or(Vec3::ZERO);
                pose.pos += p.unwrap_or(Vec3::ZERO);
            }
            // applyBaseTransformations：转动照抄（x、y 取反），位置换算到这根骨头自己的原点
            let part = |q: &PartPose, pos: Vec3, pose: &mut geo::Pose| {
                pose.rot = Vec3::new(-q.x_rot, -q.y_rot, q.z_rot);
                pose.pos = pos;
            };
            let (own, visible) = match bone.name.as_str() {
                "armorHead" => (Some((head, Vec3::new(head.x, -head.y, head.z))), slot == 3 && b.head),
                "armorBody" => (Some((body, Vec3::new(body.x, -body.y, body.z))), slot == 2 && b.body),
                "armorRightArm" => (Some((ra, Vec3::new(ra.x + 5.0, 2.0 - ra.y, ra.z))), slot == 2 && b.body),
                "armorLeftArm" => (Some((la, Vec3::new(la.x - 5.0, 2.0 - la.y, la.z))), slot == 2 && b.body),
                "armorRightLeg" => (Some((rl, Vec3::new(rl.x + 2.0, 12.0 - rl.y, rl.z))), slot == 1 && b.body),
                "armorLeftLeg" => (Some((ll, Vec3::new(ll.x - 2.0, 12.0 - ll.y, ll.z))), slot == 1 && b.body),
                // 靴子只有穿在脚上才显示，这里没有靴子
                "armorRightBoot" | "armorLeftBoot" => (None, false),
                _ => (None, true),
            };
            if let Some((q, pos)) = own {
                part(&q, pos, &mut pose);
            }
            let local = pose.matrix(bone.pivot);
            let parent = bone.parent.map(|p| p as usize);
            mats.push(parent.map_or(base * local, |p| mats[p] * local));
            // 藏起来的骨头连孩子一起藏
            show.push(visible && parent.is_none_or(|p| show[p]));
        }
        out.geos.push(Geo { look: l, mats, show, light });
    }
}

// ---------- 望远镜 ----------

/// 手里的摆法：models/item/binocular.json 的父模型 item/handheld（其余视角是平面图标）。
pub fn display(at: &str, left: bool) -> Mat4 {
    let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    let s = match at {
        "thirdperson_righthand" | "thirdperson_lefthand" => [v(0.0, -90.0, 55.0), v(0.0, 4.0, 0.5), Vec3::splat(0.85)],
        _ => [v(0.0, -90.0, 25.0), v(1.13, 3.2, 1.13), Vec3::splat(0.68)],
    };
    crate::guns::look::place(&s, left) * Mat4::from_translation(Vec3::splat(-0.5))
}

/// GeoItemRenderer：移到 (0.5, 0.51, 0.5) 再画。root 已经含摆法。
pub fn draw_binocular(paint: &mut look::Paint, layer: look::Layer, root: &Mat4, light: [f32; 2]) {
    let Some(l) = look::warborn("binocular", None, "binocol") else { return };
    let root = *root * Mat4::from_translation(look::CENTER);
    let show = vec![true; l.rest.len()];
    paint.piece(layer, &l, l.texture, &root, &l.rest, &show, light, [1.0, 1.0, 1.0, 0.0], false);
}

/// 望远镜拉近（BinocularClientEvents.onComputeFov）：每次算视野往目标挪 partialTick × 3，目标 0.1；放下就回到 1。
pub fn zoom(cur: &mut f32, scoping: bool, pt: f32) -> f32 {
    if !scoping {
        *cur = 1.0;
        return 1.0;
    }
    *cur = (*cur - pt * 3.0).max(0.1);
    *cur
}

// ---------- 提示 ----------

/// WarbornArmorItem / RebBackpackItem.appendHoverText，后面跟原版 ArmorItem 的“穿在头上时：+N 盔甲值”。
pub fn lines(gui: &crate::gui::Gui, s: &crate::inventory::Stack, out: &mut Vec<(String, u32)>) {
    const GRAY: u32 = 0xFFAA_AAAA;
    let name = sim::item::name(s.id);
    if wb::is_reb(name) {
        let on = if s.tag & 1 != 0 { format!("§a{}", gui.tr("tooltip.warborn.reb.enabled")) } else { format!("§c{}", gui.tr("tooltip.warborn.reb.disabled")) };
        out.push((gui.fill("tooltip.warborn.reb.status", &[&on]), GRAY));
        out.push((gui.fill("tooltip.warborn.reb.radius", &["30"]), 0xFF00_AAAA));
        return;
    }
    let Some(p) = wb::piece(name) else { return };
    // Rarity：名字的颜色
    if let Some(first) = out.first_mut() {
        first.1 = [0xFFFF_FFFF, 0xFFFF_FF55, 0xFF55_FFFF, 0xFFFF_55FF][p.rarity as usize & 3];
    }
    let mat = MATS[p.mat].name;
    out.push((String::new(), GRAY));
    out.push((gui.fill("tooltip.warborn.material", &[&format!("§6{}§7", gui.tr(&format!("material.warborn.{mat}")))]), GRAY));
    if !p.attrs.is_empty() {
        out.push((String::new(), GRAY));
        out.push((gui.tr("tooltip.warborn.attributes"), 0xFF55_FFFF));
        for &(a, v) in p.attrs {
            // ArmorAttributeSpec：防爆存的是 −值（ADD_MULTIPLIED_BASE）
            let v = if a == Attr::Blast { -v } else { v } as f64;
            if a == Attr::Class {
                out.push((format!("  {}", gui.fill("tooltip.warborn.protection_class", &[&format!("§6{}§7", v as i32)])), GRAY));
                continue;
            }
            let key = match a {
                Attr::Bullet => "attribute.warborn.bullet_resistance",
                Attr::Blast => "attribute.warborn.blast_damage_multiplier",
                _ => "attribute.warborn.armor_movement_speed",
            };
            let val = if v.abs() <= 2.0 { format!("{:+.0}%", v * 100.0) } else { format!("{v:+.1}") };
            out.push((format!("  {}: {}{val}", gui.tr(key), if v > 0.0 { "§a" } else { "§c" }), GRAY));
        }
    }
    if p.slot == 3 && p.vision > 0 {
        out.push((String::new(), GRAY));
        out.push((gui.tr("tooltip.warborn.vision_capabilities"), 0xFFFF_AA00));
        out.push((format!("  \u{25ba} {}", gui.tr("tooltip.warborn.vision.nvg")), 0xFF55_FF55));
        let st = if s.tag & 1 != 0 { format!("§a{}", gui.tr("tooltip.warborn.nvg.down")) } else { format!("§c{}", gui.tr("tooltip.warborn.nvg.up")) };
        out.push((gui.fill("tooltip.warborn.nvg.status", &[&st]), GRAY));
    }
    // 原版 ItemStack.addAttributeTooltips：空一行、“穿在 X 时：”、蓝色的 +N（击退抗性 ×10）
    let def = p.defense();
    let m = &MATS[p.mat];
    let mods = [(def as f64, "attribute.name.armor"), (m.toughness as f64, "attribute.name.armor_toughness"), (m.knockback as f64 * 10.0, "attribute.name.knockback_resistance")];
    if mods.iter().any(|m| m.0 > 0.0) {
        out.push((String::new(), GRAY));
        let at = ["", "feet", "legs", "chest", "head"][p.slot as usize];
        out.push((gui.tr(&format!("item.modifiers.{at}")), GRAY));
        for (v, k) in mods.into_iter().filter(|m| m.0 > 0.0) {
            let n = format!("{:.2}", v);
            let n = n.trim_end_matches('0').trim_end_matches('.');
            out.push((gui.fill("attribute.modifier.plus.0", &[n, &gui.tr(k)]), 0xFF55_55FF));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每件护甲、背包、望远镜的模型和动画都读得出来。
    #[test]
    fn all_models_load() {
        for p in wb::PIECES {
            eprintln!("{}", p.name);
            assert!(look::warborn(p.geo, p.anim, p.tex).is_some(), "{}", p.name);
        }
        assert!(look::warborn("reb-backpack", None, "reb-backpack-green").is_some());
        assert!(look::warborn("binocular", None, "binocular").is_some());
    }
}
