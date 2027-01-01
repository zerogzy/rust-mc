//! 背包画成什么样：按颜色、储罐、正面展示的东西选模型（BackpackItemStackRenderer、BackpackBlockEntityRenderer）。
//! 样子（[`Look`]）由服务端发来，物品自己只带着编号。

use crate::defs;
use crate::packs::{Look, colors, pack_index, tier};
use modapi::client::block_entity::BlockEntityRendererRegistrar;
use modapi::client::item_model::{ItemLook, ItemModel, ItemModelRegistrar, ModelPart};
use modapi::client::render::ItemDisplayContext;
use modapi::{ItemKey, Registrar, Stack};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use std::sync::{Arc, PoisonError, RwLock};

use glam::{Mat4, Vec3};

const WATER: u32 = 0x3F76E4;
const WHITE: u32 = 0xFFFFFF;

/// 收到的样子，按背包的编号。
#[derive(Clone, Default)]
pub struct Looks(Arc<RwLock<Vec<Look>>>);

impl Looks {
    pub fn update(&self, reset: bool, looks: Vec<(u32, Look)>) {
        /// 再大的是坏包。
        const MAX: u32 = 1 << 20;
        let mut l = self.0.write().unwrap_or_else(PoisonError::into_inner);
        if reset {
            l.clear();
        }
        for (i, look) in looks.into_iter().filter(|(i, _)| *i < MAX) {
            if l.len() <= i as usize {
                l.resize(i as usize + 1, Look::default());
            }
            l[i as usize] = look;
        }
    }

    fn get(&self, s: &Stack) -> Look {
        let l = self.0.read().unwrap_or_else(PoisonError::into_inner);
        pack_index(s.tag).and_then(|i| l.get(i)).cloned().unwrap_or_default()
    }
}

struct Model(Looks);

impl ItemModel for Model {
    fn models(&self) -> Vec<String> {
        defs::models()
    }

    fn look(&self, s: &Stack, worn: bool) -> ItemLook {
        let look = self.0.get(s);
        let tanks = look.tanks;
        let mut parts = vec![ModelPart::new(defs::model_index(tier(s.id).unwrap_or(0), tanks[0].is_some(), tanks[1].is_some(), !worn), colors(s))];
        for (k, t) in tanks.iter().enumerate() {
            let Some((fluid @ 1..=2, fill)) = *t else { continue };
            let lava = fluid == 2;
            let tint = if lava { WHITE } else { WATER };
            parts.push(ModelPart { fill, ..ModelPart::new(40 + k + if lava { 2 } else { 0 }, [tint; 2]) });
        }
        let shown = look.shown.map(|(s, rot, z)| {
            let at = Mat4::from_translation(Vec3::new(0.5, 9.6 / 16.0, 4.01 / 16.0))
                * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0015 - z as f32 * 0.5 / 15.95))
                * Mat4::from_scale(Vec3::splat(0.5))
                * Mat4::from_rotation_z(rot as f32 * FRAC_PI_4);
            (s, at)
        });
        ItemLook { parts, shown: shown.into_iter().collect(), tints: Vec::new() }
    }
}

pub fn register(r: &mut Registrar, looks: &Looks, packs: &[ItemKey]) {
    for &p in packs {
        r.register_item_model(p, Model(looks.clone()));
    }
    r.register_block_entity_renderer("sophisticatedbackpacks:backpack", |g, c| {
        let Some(s) = c.items.first().cloned().flatten() else { return };
        // 模型朝北，方块状态的 y 旋转是从上往下看顺时针
        let turns = match defs::facing(c.state) {
            "east" => 1,
            "south" => 2,
            "west" => 3,
            _ => 0,
        };
        let pose = c.pose * Mat4::from_translation(Vec3::splat(0.5)) * Mat4::from_rotation_y(-FRAC_PI_2 * turns as f32);
        g.item(&s, ItemDisplayContext::None, pose, c.light);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::with_colors;
    use crate::testkit::own;

    fn stack(n: u32, c: [u32; 2]) -> Stack {
        with_colors(Stack { tag: n + 1, ..own("iron_backpack").unwrap() }, c)
    }

    // mod-item-models / 按一叠物品选模型和颜色 / 内容变了换模型
    #[test]
    fn tank_changes_the_model() {
        let looks = Looks::default();
        let (m, s) = (Model(looks.clone()), stack(3, [1, 2]));
        let was = m.look(&s, false);
        assert_eq!(was.parts.len(), 1);
        looks.update(false, vec![(3, Look { tanks: [Some((1, 0.3)), None], ..Default::default() })]);
        let now = m.look(&s, false);
        assert_ne!(was.parts[0].model, now.parts[0].model, "左边有储罐的是另一个模型");
        assert_eq!((now.parts.len(), now.parts[1].fill), (2, 0.3), "多画三成水");
        let names = m.models();
        assert!(names[now.parts[1].model].ends_with("left_fluid"), "{}", names[now.parts[1].model]);
        assert_ne!(m.look(&s, true).parts[0].model, now.parts[0].model, "背在身上没有背带");
        // 变回默认的也是照着来
        looks.update(false, vec![(3, Look::default())]);
        assert_eq!(m.look(&s, false), was);
        looks.update(false, vec![(3, Look { tanks: [Some((1, 0.3)), None], ..Default::default() })]);
        assert_ne!(m.look(&s, false), was);
        // 退出再进别的世界，编号是新的
        looks.update(true, vec![]);
        assert_eq!(m.look(&s, false), was);
    }

    // mod-item-models / 按一叠物品选模型和颜色 / 两叠两种颜色
    #[test]
    fn each_stack_has_its_colors() {
        let m = Model(Looks::default());
        let tints = |s: Stack| m.look(&s, false).parts[0].tints;
        assert_eq!((tints(stack(1, [0xB02E26, 0xFED83D])), tints(stack(2, [1, 2]))), ([0xB02E26, 0xFED83D], [1, 2]));
    }
}
