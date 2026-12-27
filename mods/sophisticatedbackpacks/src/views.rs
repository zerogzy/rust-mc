//! 截图自测 `--ui-test sophisticatedbackpacks:<…>` 要摆的东西。
//!
//! `pack:<背包>[:<卡>…][:set<页>]`：快捷栏里一个装了些东西的背包，打开；有卡就开着第一张卡的页，`set<页>` 是打开存储设置的第几页。
//! `packs`：面前摆一排五档背包，前四个正面展示东西，钻石的装两个储罐、染了色。

use crate::defs::{NS, TIERS};
use crate::packs::{num, with_colors};
use crate::server::Host;
use crate::work::Where;
use modapi::{EditCx, IVec3, Stack, reg};

fn own(n: &str) -> Option<Stack> {
    Stack::named(&format!("{NS}{n}"), 1)
}

pub fn show(h: &Host, what: &str, cx: &mut EditCx) {
    let mut parts = what.split(':');
    match parts.next() {
        Some("pack") => pack(h, &parts.collect::<Vec<_>>(), cx),
        Some("packs") => row(h, cx),
        _ => {}
    }
}

fn pack(h: &Host, parts: &[&str], cx: &mut EditCx) {
    let set = parts.iter().any(|p| p.starts_with("set"));
    let names: Vec<&str> = parts.iter().copied().filter(|p| !p.starts_with("set")).collect();
    let Some(mut s) = names.first().and_then(|n| own(n)) else { return };
    let store = h.store_of(cx);
    {
        let mut lv = store.lock();
        let Some(i) = lv.pack_of(&mut s) else { return };
        let mut cards: Vec<Stack> = names[1..].iter().filter_map(|n| own(n)).collect();
        cards.iter_mut().for_each(|u| {
            lv.upgrade_of(u);
        });
        let p = &mut lv.backpacks[i];
        p.tab = !cards.is_empty() as u8;
        for (to, u) in p.upgrades.iter_mut().zip(cards) {
            *to = Some(u);
        }
        for (k, (n, count)) in [("cobblestone", 64), ("iron_ingot", 30), ("oak_log", 12), ("bread", 5), ("torch", 64), ("diamond", 3)].into_iter().enumerate() {
            p.items[k * 2] = Stack::named(n, 1).map(|s| (s, count));
        }
        if set {
            p.no_sort = vec![0, 1];
            p.memory = [(4, "oak_log"), (7, "apple")].into_iter().filter_map(|(i, n)| Some((i, Stack::named(n, 1)?))).collect();
            p.display = vec![2];
            p.display_rot = 1;
        }
        lv.refresh_look(i);
    }
    cx.items.slots[2] = Some(s);
    h.open(Where::Main(2), cx);
}

fn row(h: &Host, cx: &mut EditCx) {
    // 朝 +z 三格外
    let at = cx.player.pos.floor().as_ivec3() + IVec3::new(-2, 0, 3);
    let store = h.store_of(cx);
    for (k, (n, ..)) in TIERS.iter().enumerate() {
        let Some(mut s) = own(n) else { continue };
        {
            let mut lv = store.lock();
            let Some(i) = lv.pack_of(&mut s) else { continue };
            // 草方块、转 45° 的钻石剑、往外挪的苹果、空格子记住的火把
            let shown = [("grass_block", 0, 0), ("diamond_sword", 1, 0), ("apple", 0, 8), ("torch", 0, 0)];
            if let Some(&(what, rot, z)) = shown.get(k)
                && let Some(w) = Stack::named(what, 1)
            {
                let p = &mut lv.backpacks[i];
                if k == 3 {
                    p.memory.push((0, w));
                } else {
                    p.items[0] = Some((w, 1));
                }
                p.display = vec![0];
                (p.display_rot, p.display_z) = (rot, z);
            } else {
                s = with_colors(s, [0xB02E26, 0xFED83D]);
                for (slot, fluid) in ["water", "lava"].into_iter().enumerate() {
                    let Some(mut t) = own("tank_upgrade") else { continue };
                    let Some(u) = lv.upgrade_of(&mut t) else { continue };
                    lv.upgrades[u].text = fluid.into();
                    lv.upgrades[u].set_num(num::TANK, 3000);
                    lv.backpacks[i].upgrades[slot] = Some(t);
                }
            }
            lv.refresh_look(i);
        }
        let Some(id) = reg().default_of(&format!("{NS}{n}")) else { continue };
        let q = at + IVec3::X * k as i32;
        cx.level().set(q, reg().with(id, "facing", "north"));
        cx.level().set_item(q, 0, Some(s));
    }
}
