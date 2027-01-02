//! `damage`，照抄原版 26.3 `DamageCommand`；怎么打照 `LivingEntity.hurtServer`、`Player.hurtServer`、`ItemEntity.hurtServer`
//! （openspec 变更 commands-entity-actions design.md D2）。

use super::Res;
use crate::blocking::Hit;
use crate::commands::args::Ty;
use crate::commands::entity::{self, EntityId};
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::nbt::Tag;
use crate::commands::numbers::float_text;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::damage_type::{By, Typed};
use crate::gamerules::Rule;
use crate::hooks::command::Text;
use crate::vitals::{Cause, Effect};
use glam::DVec3;

pub fn node() -> Node {
    let by = arg("entity", Ty::ENTITY).run(damage).then(lit("from").then(arg("cause", Ty::ENTITY).run(damage)));
    let kind = arg("damageType", Ty::DamageType).run(damage).then(lit("at").then(arg("location", Ty::Vec3).run(damage))).then(lit("by").then(by));
    lit("damage").then(arg("target", Ty::ENTITY).then(arg("amount", Ty::Float(0.0, f32::MAX)).run(damage).then(kind)))
}

/// `DamageSource`
struct From {
    cause: Cause,
    /// 凶手（`getEntity`）。
    by: Option<EntityId>,
    /// 从哪打来的（`getSourcePosition`）。
    at: Option<DVec3>,
}

fn damage(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let target = c.entity(s, a.target("target")?)?;
    let amount = a.num("amount")? as f32;
    let id = a.opt_str("damageType").unwrap_or("minecraft:generic");
    let book = c.cmds.lib.book.clone();
    let Some(ty) = book.loot.damage_type(id) else { return Err(err("argument.resource.not_found", &[id, "minecraft:damage_type"])) };
    let direct = a.opt_target("entity").map(|t| c.entity(s, t)).transpose()?;
    let by = a.opt_target("cause").map(|t| c.entity(s, t)).transpose()?.or(direct);
    let at = a.opt_coords("location").map(|p| p.pos(s, c.host)).or_else(|| Some(entity::get(c.cmds, c.host, direct?)?.pos));
    let who = match by {
        Some(EntityId::Player(_)) => By::Player,
        Some(EntityId::Mob(n)) => c.host.mobs().get(n).map_or(By::Nobody, |m| By::Mob(m.kind)),
        _ => By::Nobody,
    };
    let from = From { cause: Cause::Typed(Typed { ty, by: who }), by, at };
    // 名字先取：打没了就问不到了
    let name = c.name(target);
    if !hurt(c, target, &from, amount) {
        return Err(err("commands.damage.invulnerable", &[]));
    }
    c.success_with(s, "commands.damage.success", texts![float_text(amount), name]);
    Ok(1)
}

/// `Entity.isInvulnerableToBase` 里 `Invulnerable` 那一条。
fn shielded(c: &Ctx, e: EntityId, cause: Cause) -> bool {
    let on = c.cmds.extra.get(&e).and_then(|x| x.get("Invulnerable")).and_then(Tag::as_bool).unwrap_or(false);
    on && !cause.bypasses_invulnerability()
}

fn hurt(c: &mut Ctx, target: EntityId, from: &From, amount: f32) -> bool {
    if shielded(c, target, from.cause) {
        return false;
    }
    let Cause::Typed(t) = from.cause else { return false };
    let push = !t.ty.is("no_knockback");
    match target {
        EntityId::Player(_) => c.on_settled(target, |c| hurt_player(c, from, amount, push)),
        EntityId::Mob(n) => {
            // 没说从哪来的往随便一个方向退（`LivingEntity.knockback`）
            let side = f64::from(c.host.level_mut().int(3600)) / 1800.0 * std::f64::consts::PI;
            let mut hit = false;
            let by = match from.by {
                Some(EntityId::Player(n) | EntityId::Mob(n)) => n,
                _ => 0,
            };
            c.host.prepare_damage(by);
            c.host.with_mobs(&mut |mobs, v| {
                let Some(i) = mobs.find(n) else { return };
                let m = &mut mobs.list[i];
                if !m.alive() || from.cause.is_fire() && m.effect_amp(Effect::FireResistance).is_some() {
                    return;
                }
                if amount == 0.0 {
                    // 打中了，没掉血
                    if m.invul <= 10 {
                        (m.hurt, m.invul, m.last_hurt, hit) = (10, 20, 0.0, true);
                    }
                    return;
                }
                let at = from.at.unwrap_or(m.pos + DVec3::new(side.cos(), 0.0, side.sin()));
                let own = m.kind.struck().is_some();
                // 自己管挨打的（模组的稻草人）算打中了
                hit = mobs.hurt_from(v, i, amount, from.cause, by, push.then_some(at), 0.4) || own;
            });
            hit
        }
        EntityId::Item(n) => {
            if matches!(from.by, Some(EntityId::Mob(_))) && !c.host.level().game_rules.on(Rule::MOB_GRIEFING) {
                return false;
            }
            let extra = c.cmds.extra.entry(target).or_default();
            let left = (extra.get("Health").and_then(Tag::as_f64).unwrap_or(5.0) as f32 - amount) as i32;
            if left > 0 {
                extra.insert("Health".into(), Tag::Short(left as i16));
            } else {
                c.host.remove_item(n);
                c.cmds.forget(target);
            }
            true
        }
        EntityId::Thing(_) => false,
    }
}

fn hurt_player(c: &mut Ctx, from: &From, amount: f32, push: bool) -> bool {
    let side = f64::from(c.host.level_mut().int(3600)) / 1800.0 * std::f64::consts::PI;
    // 玩家身上的规则和难度每刻才抄一次，同一刻里命令刚改过的也要算
    let world = c.host.level().for_player();
    let p = c.host.player_mut();
    p.world = world;
    let full =p.vitals.cooldown <= 10 || from.cause.bypasses_cooldown();
    let hit = Hit { from: from.at, ..Hit::new(from.cause, amount) };
    if !p.hurt_by(&|_: glam::IVec3| world::AIR, hit).hit {
        return false;
    }
    if full && push {
        // dealDefaultKnockback、indicateDamage
        let away = from.at.map_or(DVec3::ZERO, |at| (at - p.pos).with_y(0.0));
        p.vitals.hurt_dir = away.z.atan2(away.x).to_degrees() as f32 - p.y_rot;
        let k = 0.4 * (1.0 - p.vitals.guard_now().knockback as f64);
        if k > 0.0 {
            let d = if away.length_squared() < 1.0e-5 { DVec3::new(side.cos(), 0.0, side.sin()) } else { away.normalize() } * k;
            let v = p.delta;
            p.knocked(DVec3::new(v.x / 2.0 - d.x, if p.on_ground { (v.y / 2.0 + k).min(0.4) } else { v.y }, v.z / 2.0 - d.z));
        }
    }
    let dead = p.vitals.dead.clone();
    let Cause::Typed(t) = from.cause else { return true };
    if let Some(key) = dead {
        // DamageSource.getLocalizedDeathMessage；`~` 后面是文字组件
        let who = if t.ty.intentional {
            let link = Text::with("chat.square_brackets", vec![Text::key(format!("{key}.link"))]);
            Some((format!("{key}.message"), link))
        } else {
            from.by.map(|e| (key.split(':').next().unwrap_or(&key).to_string(), c.name(e)))
        };
        if let Some((key, who)) = who {
            c.host.player_mut().vitals.dead = Some(format!("{key}:~{}", who.to_json()));
        }
    }
    true
}
