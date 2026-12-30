//! 右键听的几件事：往副手的签子上穿、拆签子、把油倒进油壶、潜行摆盘；还有往厨房的厨具里加的那几样（addon）。
//! （SkeweringHandler、SkewerPlatePlacement、OilFillingHandler、`compat/cookery/*`）

use kaleidoscope_cookery::addon::Addon;
use kaleidoscope_cookery::hand::*;
use modapi::{BlockCtx, Cmd, EditCx, GameMode, IVec3, InteractionResult, PlayerItems, Prio, Registrar, Slot, Stack, UseItem, UseItemOn, command::Text, dir::UP};

use crate::items::{pot_tip, unthread};
use crate::kit::{msg, voice};
use crate::rec::{edit, heat_ticks, set_hot};
use crate::skewer::{can_split, is_skewer, make, own, thread};
use crate::{plate, press, spice};

const OFF: usize = PlayerItems::OFFHAND;

fn creative(cx: &EditCx) -> bool {
    cx.player.mode == GameMode::Creative
}

fn main_hand(cx: &EditCx) -> Slot {
    cx.items.slots[cx.items.selected].clone()
}

/// 主手的用掉一个。
fn spend_main(cx: &mut EditCx) {
    if !creative(cx) {
        let i = cx.items.selected;
        cx.items.slots[i] = cx.items.slots[i].clone().and_then(|s| s.with(s.count - 1));
    }
}

fn play(cx: &mut EditCx, name: &'static str, volume: f32, pitch: f32) {
    cx.edits.lv.sound_at(cx.player.pos, name, volume, pitch);
}

/// 拆掉副手那串，东西都还给人。
fn take_apart(cx: &mut EditCx) {
    let Some(s) = cx.items.slots[OFF].clone().filter(can_split) else { return };
    let Some(list) = unthread(&s) else { return };
    cx.items.slots[OFF] = s.with(s.count - 1);
    cx.cmds.extend(list);
    play(cx, voice!("skewer_disassemble"), 0.8, 1.0);
}

/// 主手的东西穿到副手的签子上；`roll` 是这块的样子。
fn push_on(cx: &mut EditCx) {
    let (Some(food), Some(off)) = (main_hand(cx), cx.items.slots[OFF].clone()) else { return };
    let roll = 4 + cx.edits.int(6) as u8;
    let Some(out) = thread(&off, &food, roll, &cx.player.name) else { return };
    // 一把木棍只用掉一根，剩下的收回背包
    let rest = if off.name() != "stick" {
        off.with(off.count - 1)
    } else if creative(cx) {
        Some(off)
    } else {
        off.with(off.count - 1)
    };
    cx.items.slots[OFF] = Some(out);
    cx.cmds.extend(rest.map(Cmd::Give));
    spend_main(cx);
    play(cx, voice!("action_success"), 0.7, 1.0);
}

/// 主手一桶油倒进副手的油壶（OilFillingHandler）。
fn fill_offhand(cx: &mut EditCx) {
    let (Some(bucket), Some(pot)) = (main_hand(cx), cx.items.slots[OFF].clone()) else { return };
    let Some(oil) = press::bucket_oil(&bucket) else { return };
    let Some(full) = press::fill_pot(pot, oil) else {
        cx.cmds.push(Cmd::Overlay(Text::with(msg!("oil_type_mismatch"), Vec::new())));
        return;
    };
    cx.items.slots[OFF] = Some(full.clone());
    empty_bucket(cx);
    let n = kaleidoscope_cookery::stove::oil_of(&full).0;
    play(cx, press::pour_sound(oil as usize), 0.9, pitch_of(n));
}

fn empty_bucket(cx: &mut EditCx) {
    if !creative(cx) {
        let i = cx.items.selected;
        cx.items.slots[i] = Stack::named("bucket", 1);
    }
}

/// 越满音越高。
fn pitch_of(n: u16) -> f32 {
    0.8 + 0.5 * n.min(64) as f32 / 64.0
}

fn is_pot(s: Slot) -> bool {
    s.is_some_and(|s| s.name() == "kaleidoscope_cookery:oil_pot")
}

// ---- 加在厨房厨具上的 ----

/// 油壶方块：桶里的油倒进去；装着别的油时空手、油脂都不管用。
fn use_oil_pot(c: &mut BlockCtx, p: IVec3, have: u16, ty: u8) -> Option<InteractionResult> {
    use kaleidoscope_cookery::stove::{set_oil, set_oil_type};
    let h = held(c);
    let refuse = |c: &mut BlockCtx| {
        say(c, msg!("oil_type_mismatch"), vec![]);
        Some(InteractionResult::Success)
    };
    if let Some(oil) = h.clone().and_then(|s| press::bucket_oil(&s)) {
        if have > 0 && ty != oil || have > 56 {
            return refuse(c);
        }
        set_oil_type(c, p, oil);
        set_oil(c, p, have + 8);
        if !c.creative() {
            c.set_held(Stack::named("bucket", 1));
        }
        sound(c, p, press::pour_sound(oil as usize), 0.9, pitch_of(have + 8));
        return Some(InteractionResult::Success);
    }
    if have == 0 {
        // 空的随便装：回到油脂
        if ty != 0 {
            set_oil_type(c, p, 0);
        }
        return None;
    }
    if ty == 0 {
        return None;
    }
    match h {
        None => Some(InteractionResult::Success),
        Some(_) => refuse(c),
    }
}

/// 菜盛出来：炒锅按刷的什么油热多久，汤锅 30 秒；撒过的调料跟着走。
fn serve(c: &mut BlockCtx, p: IVec3, mut s: Stack, oil: Option<u8>) -> Stack {
    if !modapi::is_food(s.name()) {
        return s;
    }
    let ticks = oil.map_or(600, |o| heat_ticks(o.saturating_sub(1)));
    let season = std::mem::take(&mut home(c, p).season);
    let until = c.game_time() + ticks;
    if !season.is_empty() {
        edit(&mut s, |r| r.season = season);
    }
    set_hot(&mut s, until);
    s
}

/// 切鸡肉多出 1～3 块鸡皮。
fn chopped(c: &mut BlockCtx, p: IVec3, what: &str) {
    if what == "chicken" {
        let n = 1 + c.random(3) as u8;
        c.drop(p, make("chicken_skin", n));
    }
}

pub fn register(r: &mut Registrar) {
    kaleidoscope_cookery::addon::install(Addon { use_oil_pot, season: spice::season_pot, serve, chopped, pot_tip });
    r.on::<UseItem>(Prio::First, |ev, ctx| {
        let a = ev.actor;
        if ev.cancel {
            return;
        }
        if a.player.keys.shift {
            // 潜行时副手的签子拆掉
            if a.offhand.clone().is_some_and(|s| can_split(&s)) && !(ev.off && own(&ev.item) == "unfinished_skewer") {
                ev.cancel = true;
                ctx.cmd(Cmd::edit(take_apart));
            }
            return;
        }
        if ev.off {
            return;
        }
        let Some(off) = a.offhand.clone() else { return };
        if thread(&off, &ev.item, 4, "").is_some() {
            ev.cancel = true;
            ctx.cmd(Cmd::edit(push_on));
            ctx.cmd(Cmd::Swing { offhand: false });
        } else if press::bucket_oil(&ev.item).is_some() && is_pot(Some(off)) {
            ev.cancel = true;
            ctx.cmd(Cmd::edit(fill_offhand));
        }
    });
    r.on::<UseItemOn>(Prio::First, |ev, ctx| {
        let a = ev.actor;
        if ev.cancel || !a.player.keys.shift {
            return;
        }
        let main = a.held.clone();
        if main.clone().is_some_and(|s| matches!(own(&s), "skewer_recipe_book" | "skewer_plate") || s.name() == "kaleidoscope_cookery:recipe_item") {
            return;
        }
        if main.is_some_and(|s| is_skewer(&s)) {
            // 手里一串：点在桌面、实心方块顶上就摆一盘
            let (p, up, yaw) = (ev.pos, ev.face == IVec3::Y, a.player.y_rot);
            if up && replaceable(ctx.block(p + IVec3::Y)) && plate::firm(ev.state) {
                ev.cancel = true;
                ctx.cmd(Cmd::edit(move |cx| {
                    let Some(s) = main_hand(cx) else { return };
                    if plate::place(&mut cx.level(), p, UP, yaw, vec![s]) {
                        spend_main(cx);
                    }
                }));
            }
        } else if a.offhand.clone().is_some_and(|s| can_split(&s)) {
            ev.cancel = true;
            ctx.cmd(Cmd::edit(take_apart));
        }
    });
}
