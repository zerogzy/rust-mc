//! 扔出去的喷溅、滞留药水（openspec 变更 vanilla-extra-thrown-potions）。
//!
//! 照抄原版 26.3 net/minecraft/world/item/{ThrowablePotionItem,SplashPotionItem,LingeringPotionItem}.java、
//! net/minecraft/world/entity/projectile/throwableitemprojectile/{AbstractThrownPotion,ThrownSplashPotion,ThrownLingeringPotion}.java
//! 改动：飞和撞由引擎的 `sim::thrown` 算；谁在附近看 `Level::bodies`，里面没有盔甲架和旁观的玩家。

use modapi::combat::Aabb;
use modapi::dir::{E, N, S, W, opposite, vec};
use modapi::{BlockCtx, Cloud, DVec3, IVec3, InteractionResult, ItemUse, MobEffectInstance, PotionContents, Thrown, ThrownHit, Touch, Touched, alchemy, is_instantaneous, reg};

/// `AbstractThrownPotion.getDefaultGravity`
pub const GRAVITY: f64 = 0.05;

/// `ThrowablePotionItem.use` → `Projectile.shootFromRotation(仰角 − 20°, 速度 0.5, 散布 1)`。
pub fn throw(c: &mut BlockCtx, u: &mut ItemUse, lingering: bool) -> InteractionResult {
    let Some(s) = u.stack() else { return InteractionResult::Pass };
    let p = u.player();
    let (pos, own, ground) = (p.pos, p.known_movement(), p.on_ground);
    let (yaw, pitch, up) = (p.y_rot.to_radians(), p.x_rot.to_radians(), (p.x_rot - 20.0).to_radians());
    let dir = glam::Vec3::new(-yaw.sin() * pitch.cos(), -up.sin(), yaw.cos() * pitch.cos()).as_dvec3();
    let from = pos + DVec3::Y * (p.eye_height_target() as f64 - 0.1);
    let by = u.player_id();
    let lv = &mut *c.edits().lv;
    let (name, source) = if lingering { ("entity.lingering_potion.throw", "neutral") } else { ("entity.splash_potion.throw", "player") };
    let pitch = 0.4 / (lv.float() * 0.4 + 0.8);
    lv.play_sound(pos, name, source, 0.5, pitch);
    let vel = lv.shoot(dir, 0.5, 1.0) + DVec3::new(own.x, if ground { 0.0 } else { own.y }, own.z);
    lv.throw_item(from, vel, s, GRAVITY, by);
    u.consume(1);
    InteractionResult::Success
}

/// `AbstractThrownPotion.onHit`、`onHitBlock`
pub fn on_hit(c: &mut BlockCtx, hit: &ThrownHit, lingering: bool) {
    let none = PotionContents::default();
    let contents = PotionContents::of(&hit.item).unwrap_or(&none);
    // 标签 douses_fire、hurts_water_sensitive_entities、extinguishes_entities 里都只有水
    let water = contents.is("minecraft:water");
    if let (true, Some(p), Some(face)) = (water, hit.block, hit.face) {
        let out = p + vec(face);
        for q in [out, out + vec(opposite(face))].into_iter().chain([N, S, W, E].map(|d| out + vec(d))) {
            douse_fire(c, q);
        }
    }
    let own = Aabb::at_feet(hit.pos, 0.25, 0.25);
    if water {
        let area = own.inflate(DVec3::new(4.0, 2.0, 4.0));
        let near = |b: &Aabb| b.intersects(&area) && b.center().with_y(b.min.y).distance_squared(hit.pos) < 16.0;
        touch_all(c, hit, |b| near(b).then(|| vec![Touch::Water]));
    }
    if contents.has_effects() && lingering {
        // `ThrownLingeringPotion.onHitAsPotion`：砸中谁就在谁脚下
        let lv = &mut *c.edits().lv;
        let feet = hit.entity.and_then(|id| lv.bodies.iter().find(|b| b.id == id)).map(|b| b.bbox.center().with_y(b.bbox.min.y));
        lv.clouds.push(Cloud::lingering(feet.unwrap_or(hit.pos), hit.item.clone(), hit.by));
    } else if contents.has_effects() {
        splash(c, hit, contents, &own);
    }
    let instant = contents.potion.is_some_and(|p| p.get().effects.iter().any(|e| is_instantaneous(e.effect)));
    let (burst, sound) = if instant { (2007, 1054) } else { (2002, 1053) };
    let pos = hit.pos.floor().as_ivec3();
    let lv = &mut *c.edits().lv;
    lv.level_event(burst, pos, contents.color());
    lv.level_event(sound, pos, 0);
}

/// `ThrownSplashPotion.onHitAsPotion`
fn splash(c: &mut BlockCtx, hit: &ThrownHit, contents: &PotionContents, own: &Aabb) {
    let scale = alchemy::duration_scale(&hit.item);
    let list: Vec<MobEffectInstance> = contents.all_effects().collect();
    let margin = Thrown::margin(hit.age);
    let area = own.inflate(DVec3::new(4.0, 2.0, 4.0));
    touch_all(c, hit, |b| {
        let d = own.distance_squared(&b.inflate(DVec3::splat(margin)));
        (b.intersects(&area) && d < 16.0).then(|| {
            let power = 1.0 - d.sqrt() / 4.0;
            list.iter().filter_map(|e| diluted(e, power, scale)).collect()
        })
    });
}

/// 一样效果按强度打折以后；太短的不给（`endsWithin(20)`）。
fn diluted(e: &MobEffectInstance, power: f64, scale: f32) -> Option<Touch> {
    if is_instantaneous(e.effect) {
        return Some(Touch::Instant { effect: e.effect, amplifier: e.amplifier, scale: power });
    }
    // mapDuration：一直有的、0 的不变；新的效果 showIcon 跟着 visible
    let duration = if matches!(e.duration, -1 | 0) { e.duration } else { (power * e.duration as f64 * scale as f64 + 0.5) as i32 };
    (duration == -1 || duration > 20).then(|| Touch::Effect(MobEffectInstance { duration, show_icon: e.visible, ..*e }))
}

/// 对附近每个活的玩家和生物做 `f` 说的那几件事。
fn touch_all(c: &mut BlockCtx, hit: &ThrownHit, f: impl Fn(&Aabb) -> Option<Vec<Touch>>) {
    let lv = &mut *c.edits().lv;
    let list: Vec<Touched> = lv
        .bodies
        .iter()
        .filter(|b| b.living)
        .filter_map(|b| Some((b.id, f(&b.bbox)?)))
        .flat_map(|(who, what)| what.into_iter().map(move |what| Touched { who, by: hit.by, from: hit.pos, bottle: true, what }))
        .collect();
    list.into_iter().for_each(|t| lv.touch(t));
}

/// `AbstractThrownPotion.douseFire`
fn douse_fire(c: &mut BlockCtx, p: IVec3) {
    let id = c.get(p);
    if reg().tag(id, "fire") {
        c.destroy_block(p, false);
    } else if reg().is(id, "lit", "true") {
        if reg().tag(id, "candles") || reg().tag(id, "candle_cakes") {
            c.set(p, reg().with(id, "lit", "false"));
            c.edits().lv.sound(p, "block.candle.extinguish", 1.0, 1.0);
        } else if reg().tag(id, "campfires") {
            c.edits().lv.level_event(1009, p, 0);
            c.set(p, reg().with(id, "lit", "false"));
        }
    }
}
