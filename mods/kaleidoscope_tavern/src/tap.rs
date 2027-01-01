//! 龙头（TapBlock / TapBlockEntity）：接酒桶、炼药锅、蜂箱、龙头颅、西瓜和泡着水的方块。

use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::{BlockCtx, BlockId, Cmd, DVec3, IVec3, Identifier, InteractionResult, reg};
use serde::{Deserialize, Serialize};

use crate::barrel;
use crate::blocks::{K, kind};
use crate::hand::*;
use crate::table::{base, block_name, own, st};

/// 平时、接着酒、空开着。
const EXTRACT: u8 = 1;
const EMPTY: u8 = 2;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tap {
    pub state: u8,
    /// 开了几刻。
    pub time: u16,
    /// 滴岩浆，不然滴水。
    pub lava: bool,
}

saved!(Tap);

/// 龙头后面接的东西（TapBehaviorManager）。
#[derive(Clone, Copy, PartialEq)]
enum From {
    Barrel,
    Water,
    Lava,
    Honey,
    Dragon,
    Melon,
}

fn source(e: &Edits, tap: IVec3, id: BlockId) -> (IVec3, BlockId, Option<From>) {
    let q = tap + vec(opposite(facing_of(id)));
    let s = e.get(q);
    let k = match reg().block(s).name {
        _ if kind(s) == K::Barrel => From::Barrel,
        "water_cauldron" => From::Water,
        "lava_cauldron" => From::Lava,
        "bee_nest" | "beehive" => From::Honey,
        "dragon_head" | "dragon_wall_head" => From::Dragon,
        "melon" => From::Melon,
        _ if on(s, "waterlogged") => From::Water,
        _ => return (q, s, None),
    };
    (q, s, Some(k))
}

/// ITapBehavior.isMatch。酒桶接不了时说为什么。
fn check(e: &mut Edits, tap: IVec3, id: BlockId) -> Result<From, Option<&'static str>> {
    let (q, s, k) = source(e, tap, id);
    let below = e.get(tap + vec(DOWN));
    let bottle = block_name(below) == Some("empty_bottle");
    let name = reg().block(below).name;
    let k = k.ok_or(None)?;
    let ok = match k {
        // BarrelTapBehavior：只认中层正对着朝向的那格，朝向和龙头一样
        From::Barrel => {
            let f = facing_of(s);
            let want = match f {
                N => 1,
                S => 7,
                W => 3,
                _ => 5,
            };
            if !reg().is(s, "layer", "wall") || num(s, "index") != want || facing_of(id) != f {
                return Err(None);
            }
            let o = barrel::origin(q, s);
            if kind(e.get(o)) != K::Barrel {
                return Err(None);
            }
            barrel::can_tap(e, o, tap).map_err(Some)?;
            true
        }
        From::Water => bottle || name == "cauldron" || name == "water_cauldron" && num(below, "level") < 3,
        // InfiniteLavaFromTap 默认开：空炼药锅也行
        From::Lava => bottle || name == "cauldron",
        From::Honey => num(s, "honey_level") > 0 && bottle,
        From::Dragon | From::Melon => bottle,
    };
    if ok { Ok(k) } else { Err(None) }
}

/// TapBlock.useItemOn：开着就关；关着就试着开。
pub fn used(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    if offhand(c) {
        return InteractionResult::Pass;
    }
    if on(id, "open") {
        close(c.edits(), p, id);
    } else if let Some(why) = open(c, p, id) {
        say(c, why);
    }
    InteractionResult::Success
}

fn close(e: &mut Edits, p: IVec3, id: BlockId) {
    e.set(p, withb(id, "open", false));
    e.lv.sound(p, "block.iron_trapdoor.close", 1.0, 0.8);
}

/// tryOpen：后面接得上就开始接（30 刻后接好），不然空开一下（5 刻冒白烟后自己关）。
fn open(c: &mut BlockCtx, p: IVec3, id: BlockId) -> Option<&'static str> {
    let e = c.edits();
    let found = check(e, p, id);
    let state = match found {
        // onStartExtract：岩浆、蜂蜜、出燃烧瓶的桶滴岩浆色，别的滴水
        Ok(k) => {
            let lava = match k {
                From::Barrel => {
                    let (q, s, _) = source(e, p, id);
                    e.entity(barrel::origin(q, s)).items[barrel::OUT].clone().is_some_and(|x| own(&x) == Some("molotov"))
                }
                k => matches!(k, From::Lava | From::Honey),
            };
            Tap { state: EXTRACT, time: 0, lava }
        }
        Err(_) => Tap { state: EMPTY, ..Tap::default() },
    };
    *data::<Tap>(e, p) = state;
    e.set(p, withb(id, "open", true));
    e.lv.sound(p, "block.iron_trapdoor.open", 1.0, 0.8);
    if found.is_ok() {
        c.schedule(p, 30);
    }
    found.err().flatten()
}

/// TapBlock.neighborChanged：自己或上面一格来红石信号的那一下打开。
pub fn signal(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let v = c.has_neighbor_signal(p) || c.has_neighbor_signal(p + vec(UP));
    let was = on(id, "triggered");
    if v && !was {
        if !on(id, "open") {
            open(c, p, id);
        }
        let now = c.get(p);
        c.set(p, withb(now, "triggered", true));
    } else if !v && was {
        c.set(p, withb(id, "triggered", false));
    }
}

/// TapBlockEntity.tick：接酒的前 5 刻滴，30 刻后不滴；空开的每 2 刻冒朵云，5 刻后关上。
pub fn tick(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    if !on(id, "open") {
        return;
    }
    let v = data::<Tap>(c.edits(), p);
    v.time += 1;
    let at = p.as_dvec3() + DVec3::new(0.5, 0.25, 0.5);
    match (v.state, v.time) {
        (EXTRACT, 31..) => *v = Tap::default(),
        (EXTRACT, 1..=5) => {
            let kind = if v.lava { "kaleidoscope_tavern:lava_tap_drip" } else { "kaleidoscope_tavern:water_tap_drip" };
            c.cmd(Cmd::send_particles(Identifier::parse(kind).expect("写死的粒子名"), at, 1, DVec3::ZERO, 0.0));
        }
        (EMPTY, t) => {
            let e = c.edits();
            if t % 2 == 0 {
                e.lv.puff("cloud", at, DVec3::splat(0.1), 1);
            }
            if t > 5 {
                *data::<Tap>(e, p) = Tap::default();
                close(e, p, id);
            }
        }
        _ => {}
    }
}

/// TapBlock.tick（开了 30 刻）：关上，后面还接得上就把东西接到下面（onEndExtract）。
pub fn done(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    if !on(id, "open") {
        return;
    }
    let e = c.edits();
    close(e, p, id);
    *data::<Tap>(e, p) = Tap::default();
    let Ok(k) = check(e, p, id) else { return };
    let (q, s, _) = source(e, p, id);
    let below = p + vec(DOWN);
    let name = reg().block(e.get(below)).name;
    match k {
        From::Barrel => {
            barrel::extract(e, barrel::origin(q, s), p);
            e.lv.sound(below, "block.brewing_stand.brew", 1.0, 1.0);
        }
        From::Water if name == "cauldron" || name == "water_cauldron" => {
            e.set(below, with(base_vanilla("water_cauldron"), "level", "3"));
            e.lv.sound(below, "entity.axolotl.splash", 1.0, 1.0);
        }
        From::Lava if name == "cauldron" => {
            e.set(below, base_vanilla("lava_cauldron"));
            e.lv.sound(below, "block.lava.pop", 1.0, 1.0);
        }
        _ => {
            let to = match k {
                From::Water => "water_bottle",
                From::Lava => "molotov",
                From::Honey => "honey_bottle",
                From::Dragon => "dragon_breath_bottle",
                _ => "watermelon_juice",
            };
            if k == From::Honey {
                e.set(q, set_num(s, "honey_level", num(s, "honey_level") - 1));
            }
            e.set(below, base(to));
            if k == From::Melon {
                e.entity(below).items[0] = st(to, 1);
            }
            e.lv.sound(below, "block.brewing_stand.brew", 1.0, 1.0);
        }
    }
    // ITapBehavior.sendParticles
    e.lv.puff("wax_off", p.as_dvec3() + DVec3::new(0.5, -0.5, 0.5), DVec3::splat(0.25), 10);
}
