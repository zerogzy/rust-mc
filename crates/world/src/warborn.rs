//! WarBorn Renewed（liko）的护甲、望远镜、电子战背包：物品和数值。
//! 数值照 setup/WarbornArmorSets.java、registry/ModArmorMaterials.java 抄（PIECES 由 tools\WarBorn导出\生成表.py 从源码抽出来）。
//! 外观在 assets/data/warborn.bin（tools\WarBorn导出\导出.py）；穿戴、伤害、夜视在 sim/src/vitals.rs 和 client/src/warborn.rs。
//! 模组作者保留所有权利：只自己用，发布前必须拿到授权或换掉。

/// 创造物品栏：护甲、电子战背包放战斗页（原版盔甲删了，就是它们的位置），望远镜放工具页。
pub const TAB: usize = 6;
pub const TOOL_TAB: usize = 5;

/// 材料（ModArmorMaterials）：名字、护甲值（脚、腿、胸、头）、韧性、击退抗性、穿上的声音。
pub struct Mat {
    pub name: &'static str,
    pub defense: [u8; 4],
    pub toughness: f32,
    pub knockback: f32,
    pub sound: &'static str,
}

pub const MATS: [Mat; 6] = [
    Mat { name: "leather", defense: [0, 0, 0, 0], toughness: 0.0, knockback: 0.0, sound: "item.armor.equip_leather" },
    Mat { name: "kevlar", defense: [1, 3, 5, 2], toughness: 0.5, knockback: 0.0, sound: "item.armor.equip_leather" },
    Mat { name: "ceramic", defense: [2, 5, 7, 3], toughness: 2.5, knockback: 0.05, sound: "item.armor.equip_iron" },
    Mat { name: "ar500_steel", defense: [2, 4, 6, 2], toughness: 2.0, knockback: 0.1, sound: "item.armor.equip_iron" },
    Mat { name: "uhmwpe", defense: [3, 6, 8, 3], toughness: 3.0, knockback: 0.08, sound: "item.armor.equip_netherite" },
    Mat { name: "composite", defense: [3, 7, 9, 4], toughness: 4.0, knockback: 0.15, sound: "item.armor.equip_netherite" },
];

/// 护甲上带的属性（ArmorAttributeSpec）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Attr {
    /// 防弹 0..1。
    Bullet,
    /// 防护等级 0..6（NIJ）。
    Class,
    /// 爆炸伤害少几成（属性里存成负的倍率）。
    Blast,
    /// 移动速度：原版 ArmorMovementHandler 从来没生效，这里也只显示。
    Speed,
}

use Attr::*;

/// 一件护甲。slot = 穿在第几个盔甲格（3 头、2 胸、1 腿）；vision = 夜视仪（1 GPNVG-18、2 PNV-10T、3 FC-B2200）；
/// rarity 0 普通 1 罕见 2 稀有 3 史诗。
pub struct Piece {
    pub name: &'static str,
    pub slot: usize,
    pub mat: usize,
    pub geo: &'static str,
    pub tex: &'static str,
    pub anim: Option<&'static str>,
    pub vision: u8,
    pub rarity: u8,
    pub attrs: &'static [(Attr, f32)],
}

impl Piece {
    /// 同一种属性写了两遍的，后一个算数（同一个修饰符编号，后加的顶掉前面的）。
    pub fn attr(&self, a: Attr) -> f32 {
        self.attrs.iter().rev().find(|x| x.0 == a).map_or(0.0, |x| x.1)
    }
    pub fn defense(&self) -> u8 {
        MATS[self.mat].defense[self.slot]
    }
}

pub const PIECES: &[Piece] = &[
    Piece { name: "6b47_atacsfg", slot: 3, mat: 1, geo: "6b47", tex: "6b47/6b47-atacsfg", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.35), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "6b47_desert", slot: 3, mat: 1, geo: "6b47", tex: "6b47/6b47-desert", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.35), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "6b47_emr", slot: 3, mat: 1, geo: "6b47", tex: "6b47/6b47-emr", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.35), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "6b47_green", slot: 3, mat: 1, geo: "6b47", tex: "6b47/6b47-green", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.35), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "6b47_winteremr", slot: 3, mat: 1, geo: "6b47", tex: "6b47/6b47-winteremr", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.35), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "opscore_standard", slot: 3, mat: 1, geo: "opscore", tex: "opscore/opscore", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 2.0), (Blast, 0.03), (Speed, -0.02)] },
    Piece { name: "opscore_atacsfg", slot: 3, mat: 1, geo: "opscore", tex: "opscore/opscore-atacsfg", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 2.0), (Blast, 0.03), (Speed, -0.02)] },
    Piece { name: "opscore_black", slot: 3, mat: 1, geo: "opscore", tex: "opscore/opscore-black", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 2.0), (Blast, 0.03), (Speed, -0.02)] },
    Piece { name: "opscore_desert", slot: 3, mat: 1, geo: "opscore", tex: "opscore/opscore-desert", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 2.0), (Blast, 0.03), (Speed, -0.02)] },
    Piece { name: "opscore_emr", slot: 3, mat: 1, geo: "opscore", tex: "opscore/opscore-emr", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 2.0), (Blast, 0.03), (Speed, -0.02)] },
    Piece { name: "opscore_green", slot: 3, mat: 1, geo: "opscore", tex: "opscore/opscore-green", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 2.0), (Blast, 0.03), (Speed, -0.02)] },
    Piece { name: "opscore_mm14", slot: 3, mat: 1, geo: "opscore", tex: "opscore/opscore-mm14", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 2.0), (Blast, 0.03), (Speed, -0.02)] },
    Piece { name: "opscore_multicam", slot: 3, mat: 1, geo: "opscore", tex: "opscore/opscore-multicam", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 2.0), (Blast, 0.03), (Speed, -0.02)] },
    Piece { name: "opscore_white", slot: 3, mat: 1, geo: "opscore", tex: "opscore/opscore-white", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 2.0), (Blast, 0.03), (Speed, -0.02)] },
    Piece { name: "panama_atacsfg", slot: 3, mat: 0, geo: "panama", tex: "panama/panama-atacsfg", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "panama_desert", slot: 3, mat: 0, geo: "panama", tex: "panama/panama-desert", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "panama_emr", slot: 3, mat: 0, geo: "panama", tex: "panama/panama-emr", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "panama_green", slot: 3, mat: 0, geo: "panama", tex: "panama/panama-green", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "panama_multicam", slot: 3, mat: 0, geo: "panama", tex: "panama/panama-multicam", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "panama_ucp", slot: 3, mat: 0, geo: "panama", tex: "panama/panama-ucp", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "panama_white", slot: 3, mat: 0, geo: "panama", tex: "panama/panama-white", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "pastgt_black", slot: 3, mat: 1, geo: "pastgt", tex: "pastgt/pastgt-black", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.3), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "pastgt_blue", slot: 3, mat: 1, geo: "pastgt", tex: "pastgt/pastgt-blue", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.3), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "pastgt_desert", slot: 3, mat: 1, geo: "pastgt", tex: "pastgt/pastgt-desert", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.3), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "pastgt_green", slot: 3, mat: 1, geo: "pastgt", tex: "pastgt/pastgt-green", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.3), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "pastgt_mm14", slot: 3, mat: 1, geo: "pastgt", tex: "pastgt/pastgt-mm14", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.3), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "pastgt_multicam", slot: 3, mat: 1, geo: "pastgt", tex: "pastgt/pastgt-multicam", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.3), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "pastgt_white", slot: 3, mat: 1, geo: "pastgt", tex: "pastgt/pastgt-white", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.3), (Class, 1.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "6b45_wood", slot: 2, mat: 4, geo: "ratnik-chest", tex: "ratnik-wood", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.55), (Class, 5.0), (Blast, 0.5), (Speed, -0.08)] },
    Piece { name: "6b45_desert", slot: 2, mat: 4, geo: "ratnik-chest-desert", tex: "ratnik-desert", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.55), (Class, 5.0), (Blast, 0.5), (Speed, -0.08)] },
    Piece { name: "iotv_black", slot: 2, mat: 2, geo: "iotv", tex: "iotv/iotv-black", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.5), (Class, 4.0), (Blast, 0.4), (Speed, -0.07)] },
    Piece { name: "iotv_desert", slot: 2, mat: 2, geo: "iotv", tex: "iotv/iotv-desert", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.5), (Class, 4.0), (Blast, 0.4), (Speed, -0.07)] },
    Piece { name: "iotv_green", slot: 2, mat: 2, geo: "iotv", tex: "iotv/iotv-green", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.5), (Class, 4.0), (Blast, 0.4), (Speed, -0.07)] },
    Piece { name: "iotv_multicam", slot: 2, mat: 2, geo: "iotv", tex: "iotv/iotv-multicam", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.5), (Class, 4.0), (Blast, 0.4), (Speed, -0.07)] },
    Piece { name: "iotv_ucp", slot: 2, mat: 2, geo: "iotv", tex: "iotv/iotv-ucp", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.5), (Class, 4.0), (Blast, 0.4), (Speed, -0.07)] },
    Piece { name: "iotv_white", slot: 2, mat: 2, geo: "iotv", tex: "iotv/iotv-white", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.5), (Class, 4.0), (Blast, 0.4), (Speed, -0.07)] },
    Piece { name: "warmor_black", slot: 2, mat: 5, geo: "warmor-gen.3", tex: "warmor/warmor-black", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.6), (Class, 5.0), (Blast, 0.45), (Speed, -0.06)] },
    Piece { name: "warmor_desert", slot: 2, mat: 5, geo: "warmor-gen.3", tex: "warmor/warmor-desert", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.6), (Class, 5.0), (Blast, 0.45), (Speed, -0.06)] },
    Piece { name: "warmor_green", slot: 2, mat: 5, geo: "warmor-gen.3", tex: "warmor/warmor-green", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.6), (Class, 5.0), (Blast, 0.45), (Speed, -0.06)] },
    Piece { name: "warmor_mm14", slot: 2, mat: 5, geo: "warmor-gen.3", tex: "warmor/warmor-mm14", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.6), (Class, 5.0), (Blast, 0.45), (Speed, -0.06)] },
    Piece { name: "warmor_multicam", slot: 2, mat: 5, geo: "warmor-gen.3", tex: "warmor/warmor-multicam", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.6), (Class, 5.0), (Blast, 0.45), (Speed, -0.06)] },
    Piece { name: "warmor_ucp", slot: 2, mat: 5, geo: "warmor-gen.3", tex: "warmor/warmor-ucp", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.6), (Class, 5.0), (Blast, 0.45), (Speed, -0.06)] },
    Piece { name: "warmor_white", slot: 2, mat: 5, geo: "warmor-gen.3", tex: "warmor/warmor-white", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.6), (Class, 5.0), (Blast, 0.45), (Speed, -0.06)] },
    Piece { name: "jpc", slot: 2, mat: 3, geo: "jpc", tex: "jpc-fma", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.55), (Class, 4.0), (Blast, 0.2), (Speed, -0.05)] },
    Piece { name: "jpc_desert", slot: 2, mat: 3, geo: "jpc", tex: "jpc-fma-desert", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.55), (Class, 4.0), (Blast, 0.2), (Speed, -0.05)] },
    Piece { name: "uwin", slot: 2, mat: 2, geo: "uwin", tex: "opscore/opscore-uwin", anim: None, vision: 0, rarity: 3, attrs: &[(Bullet, 0.6), (Class, 5.0), (Blast, 0.1), (Speed, -0.04)] },
    Piece { name: "uwin_desert", slot: 2, mat: 2, geo: "uwin", tex: "opscore/opscore-uwin-desert", anim: None, vision: 0, rarity: 3, attrs: &[(Bullet, 0.6), (Class, 5.0), (Blast, 0.1), (Speed, -0.04)] },
    Piece { name: "nato_wood_helmet", slot: 3, mat: 1, geo: "nato-helmet-wood", tex: "nato-wood", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 3.0), (Blast, 0.02), (Speed, -0.03)] },
    Piece { name: "nato_wood_chestplate", slot: 2, mat: 2, geo: "nato-chest", tex: "nato-wood", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.5), (Class, 4.0), (Blast, 0.25), (Speed, -0.06)] },
    Piece { name: "nato_sand_helmet", slot: 3, mat: 1, geo: "nato-helmet-sand", tex: "nato-sand", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.4), (Class, 3.0), (Blast, 0.02), (Speed, -0.03)] },
    Piece { name: "nato_sand_chestplate", slot: 2, mat: 2, geo: "nato-chest-sand", tex: "nato-sand", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.5), (Class, 4.0), (Blast, 0.25), (Speed, -0.06)] },
    Piece { name: "gpngv_nato_wood", slot: 3, mat: 1, geo: "gpngv-nato-helmet-woodland", tex: "nato-wood", anim: Some("gpngv-nato-helmet-woodland"), vision: 1, rarity: 3, attrs: &[(Bullet, 0.4), (Class, 3.0), (Blast, 0.02), (Speed, -0.03)] },
    Piece { name: "gpngv_nato_desert", slot: 3, mat: 1, geo: "gpngv-nato-helmet-woodland", tex: "nato-desert", anim: Some("gpngv-nato-helmet-woodland"), vision: 1, rarity: 3, attrs: &[(Bullet, 0.4), (Class, 3.0), (Blast, 0.02), (Speed, -0.03)] },
    Piece { name: "ratnik_10t_wood", slot: 3, mat: 1, geo: "ratnik10t", tex: "ratnik-wood", anim: Some("ratnik10t"), vision: 2, rarity: 3, attrs: &[(Bullet, 0.35), (Class, 2.0), (Blast, 0.02), (Speed, -0.03)] },
    Piece { name: "ratnik_10t_desert", slot: 3, mat: 1, geo: "ratnik10tdesert", tex: "ratnik-desert", anim: Some("ratnik10t"), vision: 2, rarity: 3, attrs: &[(Bullet, 0.35), (Class, 2.0), (Blast, 0.02), (Speed, -0.03)] },
    Piece { name: "opscore_fc_b2200_voevoda", slot: 3, mat: 1, geo: "opscore-fc-b2200", tex: "opscore/opscore-voevoda", anim: Some("fc-b2200"), vision: 3, rarity: 3, attrs: &[(Bullet, 0.45), (Class, 3.0), (Blast, 0.03), (Speed, -0.02)] },
    Piece { name: "6b47_fc_b2200_sso", slot: 3, mat: 1, geo: "6b47-fc-b2200", tex: "sso", anim: Some("6b47-fc-b2200"), vision: 3, rarity: 3, attrs: &[(Bullet, 0.4), (Class, 2.0), (Blast, 0.02), (Speed, -0.02)] },
    Piece { name: "press_helmet", slot: 3, mat: 1, geo: "press-helmet", tex: "press", anim: None, vision: 0, rarity: 0, attrs: &[(Bullet, 0.3), (Class, 1.0), (Blast, 0.02), (Speed, -0.01)] },
    Piece { name: "press_vest", slot: 2, mat: 2, geo: "press-chest", tex: "press", anim: None, vision: 0, rarity: 2, attrs: &[(Bullet, 0.5), (Class, 4.0), (Blast, 0.3), (Speed, -0.02)] },
    Piece { name: "arm_bandage", slot: 2, mat: 0, geo: "bandage_arm", tex: "bandage", anim: None, vision: 0, rarity: 0, attrs: &[] },
    Piece { name: "leg_bandage", slot: 1, mat: 0, geo: "leg_bandage", tex: "bandage", anim: None, vision: 0, rarity: 0, attrs: &[] },
    Piece { name: "ghillie_helmet_desert", slot: 3, mat: 0, geo: "ghillie-helmet", tex: "ghille-desert", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_body_desert", slot: 2, mat: 0, geo: "ghillie-body", tex: "ghille-desert", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_legs_desert", slot: 1, mat: 0, geo: "ghillie-legs", tex: "ghille-desert", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_helmet_jungle", slot: 3, mat: 0, geo: "ghillie-helmet", tex: "ghille-jungle", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_body_jungle", slot: 2, mat: 0, geo: "ghillie-body", tex: "ghille-jungle", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_legs_jungle", slot: 1, mat: 0, geo: "ghillie-legs", tex: "ghille-jungle", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_helmet_winter", slot: 3, mat: 0, geo: "ghillie-helmet", tex: "ghille-winter", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_body_winter", slot: 2, mat: 0, geo: "ghillie-body", tex: "ghille-winter", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_legs_winter", slot: 1, mat: 0, geo: "ghillie-legs", tex: "ghille-winter", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_helmet_sosna", slot: 3, mat: 0, geo: "ghillie-helmet", tex: "ghille_sosna", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_body_sosna", slot: 2, mat: 0, geo: "ghillie-body", tex: "ghille_sosna", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_legs_sosna", slot: 1, mat: 0, geo: "ghillie-legs", tex: "ghille_sosna", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_helmet_autumn", slot: 3, mat: 0, geo: "ghillie-helmet", tex: "ghille_autmn", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_body_autumn", slot: 2, mat: 0, geo: "ghillie-body", tex: "ghille_autmn", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
    Piece { name: "ghillie_legs_autumn", slot: 1, mat: 0, geo: "ghillie-legs", tex: "ghille_autmn", anim: None, vision: 0, rarity: 1, attrs: &[(Bullet, 0.0), (Class, 0.0), (Speed, 0.0)] },
];

/// 电子战背包（只有开关和提示，干扰无人机要 wrbdrones，没有）。
pub const REB: [&str; 5] = ["reb_backpack_desert", "reb_backpack_emr", "reb_backpack_green", "reb_backpack_multicam", "reb_backpack_white"];
pub const BINOCULAR: &str = "binocular";

pub fn piece(name: &str) -> Option<&'static Piece> {
    PIECES.iter().find(|p| p.name == name)
}

pub fn is_reb(name: &str) -> bool {
    name.starts_with("reb_backpack_")
}

/// 原版 ArmorMaterial 的“穿上”声音（不是护甲 = None）。
pub fn equip_sound(name: &str) -> Option<&'static str> {
    piece(name).map(|p| MATS[p.mat].sound)
}

/// 防弹（ModAttributes.isPenetrated / calculateDamage）：没打穿按防弹率减，打穿了只减一半。energy = 子弹动能（焦耳）。
pub fn bullet_damage(damage: f32, resistance: f32, class: u8, energy: f32) -> f32 {
    const LIMIT: [f32; 7] = [0.0, 600.0, 800.0, 1000.0, 3500.0, 5000.0, 8000.0];
    let through = LIMIT.get(class as usize).is_none_or(|&l| energy > l);
    let r = resistance.clamp(0.0, 1.0);
    damage * (1.0 - if through { r * 0.5 } else { r })
}
