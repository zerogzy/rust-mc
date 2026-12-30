//! 穿在身上和盔甲架上的画法（GeckoLib `GeoArmorRenderer` 的骨头规则）。

use crate::table::{PIECES, Piece, REB};
use crate::{is_reb, piece, short};
use glam::{Mat4, Vec3};
use modapi::client::geo_model::{GeoModel, Pose};
use modapi::client::render::{PartPose, WorldGraphics};
use modapi::client::worn::{Wearer, WornCtx, WornRegistrar};
use modapi::{BlockId, Registrar, Stack};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

/// 自己头上那顶什么时候扳的。换了顶头盔也从头播（GeckoLib 换了物品，动画控制器重新开始）。
#[derive(Default)]
struct Flip(Mutex<Option<(BlockId, u32, Instant)>>);

impl Flip {
    /// 夜视仪动画放了几刻。
    fn age(&self, s: &Stack) -> f64 {
        let mut was = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = was.filter(|w| (w.0, w.1) == (s.id, s.tag)).map_or_else(Instant::now, |w| w.2);
        *was = Some((s.id, s.tag, at));
        at.elapsed().as_secs_f64() * 20.0
    }
}

pub fn model_of(p: &Piece) -> GeoModel {
    let anim = p.anim.map(|a| format!("warbornrenewed:animations/{a}.json"));
    GeoModel::new(&format!("warbornrenewed:geo/{}.json", p.geo), anim.as_deref(), &format!("warbornrenewed:textures/armor/{}.png", p.tex))
}

fn reb_model(name: &str) -> GeoModel {
    let camo = name.trim_start_matches("reb_backpack_");
    GeoModel::new("warbornrenewed:geo/reb-backpack.json", None, &format!("warbornrenewed:textures/armor/reb-backpack-{camo}.png"))
}

pub fn register(r: &mut Registrar) {
    let mut models: HashMap<&'static str, GeoModel> = PIECES.iter().map(|p| (p.name, model_of(p))).collect();
    models.extend(REB.map(|n| (n, reb_model(n))));
    let flip = Flip::default();
    r.register_worn_layer(move |g, ctx| {
        let mut draw = |s: &Stack, slot: usize, age: Option<f64>| {
            if let Some(m) = short(s.id).and_then(|n| models.get(n)) {
                piece_on(g, ctx, m, slot, s.tag & 1 != 0, age);
            }
        };
        for k in [3, 2, 1] {
            let Some(s) = ctx.armor[k].clone().filter(|s| piece(s.id).is_some_and(|p| p.slot == k)) else { continue };
            // 别人的停在最后一帧，盔甲架不放动画
            let age = match ctx.wearer {
                Wearer::Me if k == 3 => Some(flip.age(&s)),
                Wearer::ArmorStand => None,
                _ => Some(f64::MAX),
            };
            draw(&s, k, age);
        }
        // WarbornCuriosArmorLayer：饰品格里的护甲按它自己的类型画，电子战背包按胸口画
        for (at, s) in ctx.extra {
            match piece(s.id) {
                Some(p) => draw(s, p.slot, Some(f64::MAX)),
                None if at == "curios:back" && is_reb(s.id) => draw(s, 2, None),
                None => {}
            }
        }
    });
}

/// 把 armorHead / armorBody / armorRightArm … 对到人形模型的部件上，按格子只显示对应的几根。
fn piece_on(g: &mut dyn WorldGraphics, ctx: &WornCtx, model: &GeoModel, slot: usize, down: bool, age: Option<f64>) {
    let Some(data) = model.data() else { return };
    // renderToBuffer：translate(0, 24/16, 0) → scale(−1, −1, 1)
    let base = ctx.pose * Mat4::from_translation(Vec3::new(0.0, 1.5, 0.0)) * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
    let q = ctx.model;
    // nvg_toggle 控制器：放下 / 翻起，放完停在最后一帧（thenPlayAndHold）
    let anim = age.and_then(|age| data.anims.get(if down { "nvg_down" } else { "nvg_up" }).map(|a| (a, age.min(a.len))));
    let bones = &data.model.bones;
    let mut mats: Vec<Mat4> = Vec::with_capacity(bones.len());
    let mut show: Vec<bool> = Vec::with_capacity(bones.len());
    for (i, bone) in bones.iter().enumerate() {
        let mut pose = Pose::rest(bone.rot);
        if let Some((a, t)) = anim {
            let [r, p] = a.sample(i as u16, t);
            pose.rot += r.unwrap_or(Vec3::ZERO);
            pose.pos += p.unwrap_or(Vec3::ZERO);
        }
        let at = |q: &PartPose, x: f32, y: f32| Some((*q, Vec3::new(q.x + x, y - q.y, q.z)));
        let (own, visible) = match bone.name.as_str() {
            "armorHead" => (at(&q.head, 0.0, 0.0), slot == 3 && ctx.head),
            "armorBody" => (at(&q.body, 0.0, 0.0), slot == 2 && ctx.body),
            "armorRightArm" => (at(&q.right_arm, 5.0, 2.0), slot == 2 && ctx.body),
            "armorLeftArm" => (at(&q.left_arm, -5.0, 2.0), slot == 2 && ctx.body),
            "armorRightLeg" => (at(&q.right_leg, 2.0, 12.0), slot == 1 && ctx.body),
            "armorLeftLeg" => (at(&q.left_leg, -2.0, 12.0), slot == 1 && ctx.body),
            // 靴子只有穿在脚上才显示，这里没有靴子
            "armorRightBoot" | "armorLeftBoot" => (None, false),
            _ => (None, true),
        };
        // applyBaseTransformations：转动照抄（x、y 取反），位置换算到这根骨头自己的原点
        if let Some((q, pos)) = own {
            (pose.rot, pose.pos) = (Vec3::new(-q.x_rot, -q.y_rot, q.z_rot), pos);
        }
        let local = pose.matrix(bone.pivot);
        let parent = bone.parent.map(|p| p as usize);
        mats.push(parent.map_or(base * local, |p| mats[p] * local));
        // 藏起来的骨头连孩子一起藏
        show.push(visible && parent.is_none_or(|p| show[p]));
    }
    g.geo_model(model, &mats, &show, ctx.light);
}
