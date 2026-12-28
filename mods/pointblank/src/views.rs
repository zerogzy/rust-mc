//! 截图自测 `--ui-test pointblank:<东西>[,<词>…]`：手里拿着这件，前面一堵木板墙，到点了做一个动作。
//!
//! `with=<配件>+<配件>` 装上配件，`off=<枪>` 副手也拿一把，`cows` 前面三头牛，`drop` 地上摆几样；
//! 枪都装满了子弹，`reload` 的是空枪、包里有子弹；
//! 第 3.5 秒 `aim` 瞄准、`reload` 换弹、`inspect` 检视、`parts` 打开改枪界面，第 4.5 秒 `fire` 开火，第 8 秒 `late` 开火；
//! `print=<第几条>` 旁边放打印机和工作台，走近开了以后打开它、选好这一条（`print=no` 只放着），`craft` 是按住制作。

use crate::client::app::Shared;
use crate::client::{Press, ui};
use crate::data::{data, full, gun_of};
use crate::net::Ask;
use crate::{items, stack};
use modapi::client::event::{ClientEvents, UiTest};
use modapi::trees::Event;
use modapi::{Cmd, DVec3, EditCx, Kind, IVec3, Payload, PlayerItems, Prio, Registrar, Stack, reg};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// 这个进程是带着 `--ui-test` 开的：服务端只认自己这边的截图自测，不听别的客户端说摆就摆。
pub static ON: AtomicBool = AtomicBool::new(false);

fn word<'a>(what: &'a str, k: &str) -> Option<&'a str> {
    what.split(',').find_map(|w| w.strip_prefix(k))
}

fn on(what: &str, k: &str) -> bool {
    what.split(',').any(|w| w == k)
}

fn item(n: &str) -> Option<Stack> {
    Stack::named(&full(n), 1)
}

/// 装满子弹（`empty` 不装）；不是枪的不动。
fn fill(s: &mut Stack, empty: bool) {
    if !empty && gun_of(s.id).is_some() {
        stack::change(s, |b| b.load(b.capacity()));
    }
}

/// 第几条配方。
fn recipe(what: &str) -> Option<usize> {
    word(what, "print=")?.parse().ok().filter(|k| *k < data().prints.len())
}

/// 打印机放在脚边这么远。
const PRINTER: IVec3 = IVec3::new(-1, 0, 3);

pub fn register(r: &mut Registrar, app: &Shared, ask: Payload<Ask>) {
    let app = app.clone();
    r.on_client::<UiTest>(Prio::Normal, move |ev| {
        if ev.mod_id != crate::MOD.id {
            return;
        }
        let what = ev.what;
        ON.store(true, Relaxed);
        ask.send_to_server(Ask::Test(what.to_owned()));
        let mut a = app.lock();
        for (at, k, p) in [
            (3.5, "aim", Press::Right(true)),
            (3.5, "reload", Press::Reload),
            (3.5, "inspect", Press::Inspect),
            (4.5, "fire", Press::Left(true)),
            (8.0, "late", Press::Left(true)),
        ] {
            if on(what, k) {
                a.later.push((at, Later::Press(p)));
            }
        }
        if on(what, "parts") {
            a.later.push((3.5, Later::Parts));
        }
        if let Some(k) = recipe(what) {
            a.later.push((5.0, Later::Print(k, on(what, "craft"))));
        }
    });
}

/// 过几秒要做的（截图自测）。
pub enum Later {
    Press(Press),
    Parts,
    Print(usize, bool),
}

/// 服务端摆东西。
pub fn stage(what: &str, cx: &mut EditCx) {
    if !ON.load(Relaxed) {
        return;
    }
    let feet = cx.player.pos;
    let p = feet.floor().as_ivec3();
    if let Some(mut s) = what.split(',').next().and_then(item) {
        if let Some(w) = word(what, "with=") {
            stack::change(&mut s, |b| {
                b.parts.extend(w.split('+').filter_map(item).map(|n| (*stack::fresh(n.id)).clone()));
                b.settle();
            });
        }
        let empty = on(what, "reload");
        fill(&mut s, empty);
        if empty {
            cx.items.slots[9] = stack::build(&s).rounds().first().and_then(|n| item(n)).map(|a| Stack { count: a.max(), ..a });
        }
        cx.items.slots[cx.items.selected] = Some(s);
    }
    cx.items.slots[PlayerItems::OFFHAND] = word(what, "off=").and_then(item).map(|mut s| {
        fill(&mut s, false);
        s
    });
    let set = |cx: &mut EditCx, p: IVec3, id| cx.edits.set(p, id);
    // 铲平铺上石头，天然地形和树不挡着
    let floor = reg().default_of("smooth_stone").unwrap_or(modapi::AIR);
    for (x, z) in (-5..6).flat_map(|x| (1..14).map(move |z| (x, z))) {
        set(cx, p + IVec3::new(x, -1, z), floor);
        for y in 0..7 {
            set(cx, p + IVec3::new(x, y, z), modapi::AIR);
        }
    }
    if let Some(wall) = reg().default_of("oak_planks") {
        for (x, y) in (-5..6).flat_map(|x| (0..5).map(move |y| (x, y))) {
            set(cx, p + IVec3::new(x, y, 14), wall);
        }
    }
    if on(what, "cows") {
        cx.cmds.push(Cmd::edit_mobs(move |cx| {
            for x in -1..2 {
                cx.mobs.spawn(Kind::Cow, feet + DVec3::new(x as f64 * 1.6, 0.0, 6.0), false, false);
            }
        }));
    }
    if on(what, "drop") {
        for (k, n) in ["ak47", "ammo556", "grenade", "acog", "m4a1", "printer"].into_iter().enumerate() {
            if let Some(stack) = item(n) {
                cx.edits.lv.events.push(Event::Throw { pos: feet + DVec3::new(k as f64 * 0.9 - 2.2, 0.3, 4.0), vel: DVec3::ZERO, stack });
            }
        }
    }
    if on(what, "parts") {
        for (k, n) in ["acog", "ak_suppressor", "m203launcher", "stubbygrip"].into_iter().enumerate() {
            cx.items.slots[10 + k * 3] = item(n);
        }
    }
    if word(what, "print=").is_some() {
        for (i, n) in [items::PRINTER, items::WORKSTATION].into_iter().enumerate() {
            if let Some(id) = reg().default_of(n) {
                set(cx, p + PRINTER + IVec3::X * 2 * i as i32, reg().with(id, "facing", "north"));
            }
        }
        // 创造也要材料，先给够
        for (i, (n, c)) in recipe(what).iter().flat_map(|k| &data().prints[*k].need).enumerate() {
            cx.items.slots[10 + i] = ui::choices(n).first().and_then(|s| s.with((*c).min(64) as u8));
        }
    }
}

/// 打印机在哪。
pub fn printer_at(feet: DVec3) -> IVec3 {
    feet.floor().as_ivec3() + PRINTER
}
