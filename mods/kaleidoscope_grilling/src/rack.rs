//! 高级厨具架（AdvancedRackBlockEntity、AdvancedRackMenu、RackCommand）。
//! 方块实体 items：0..9 九个仓位（前 5 格调料、后 4 格厨具），9..18 每格记住的“过滤”（头一次放进去的东西，一件）。

use kaleidoscope_cookery::hand::{be, num, set_num, sound};
use kaleidoscope_cookery::stove::oil_of;
use modapi::building::sim::item::max_stack;
use modapi::serde_json;
use modapi::{AttachKey, AttachmentType, BlockCtx, Cmd, DVec3, EditCx, Holder, IVec3, MenuKey, MenuSlot, MenuType, MoveTo, Registrar, Slot, Stack, command::Text, item_tag};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

use crate::blocks::{K, kind};
use crate::kit::{kit, msg};
use crate::spice::is_bottle;

/// 仓位数（COMPARTMENT_COUNT）。
pub const RACK: usize = 9;

/// 每个快捷栏格子上次从哪个厨具架的哪一格拿的（KaleidoscopeGrillingRackMemory）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Memory(pub [Option<([i32; 3], u8)>; 9]);

static MEMORY: OnceLock<AttachKey<Memory>> = OnceLock::new();
static MENU: OnceLock<MenuKey> = OnceLock::new();

pub fn memory(p: &modapi::building::sim::player::Player) -> Memory {
    MEMORY.get().and_then(|&k| p.attachments.get(k)).cloned().unwrap_or_default()
}

fn remember(m: Memory) -> Cmd {
    Cmd::set_data(Holder::Player, *MEMORY.get().expect("附件在启动时登记"), m)
}

/// AdvancedRackCompatApi.canPlace：前 5 格放调料，后 4 格放厨具。
pub fn can(slot: usize, s: &Stack) -> bool {
    slot < RACK && item_tag(s, if slot < 5 { "kaleidoscope_grilling:advanced_rack_seasonings" } else { "kaleidoscope_grilling:advanced_rack_tools" })
}

/// canShareCategory：调料瓶算一类，油壶按装的油分，会坏的工具只看是哪一种，别的要一模一样。
fn share(a: &Stack, b: &Stack) -> bool {
    if is_bottle(a) && is_bottle(b) {
        return true;
    }
    if a.id != b.id {
        return false;
    }
    if a.name() == "kaleidoscope_cookery:oil_pot" {
        let (x, y) = (oil_of(a), oil_of(b));
        return x.0 == 0 || y.0 == 0 || x.1 == y.1;
    }
    a.durability() > 0 || a.same(b)
}

/// canPlaceItem：这格放得进（没有过滤，或者同一类）。
pub fn may(items: &[Slot], slot: usize, s: &Stack) -> bool {
    can(slot, s) && items.get(RACK + slot).cloned().flatten().is_none_or(|f| share(&f, s))
}

/// setItem：放进去的东西没过滤就记成过滤；不够 18 格补上。
fn record(items: &mut Vec<Slot>) {
    items.resize(RACK * 2, None);
    for i in 0..RACK {
        if items[RACK + i].is_none() {
            items[RACK + i] = items[i].clone().and_then(|s| s.with(1));
        }
    }
}

/// 还放得下几个这样的。
fn room(x: Slot, s: &Stack) -> u8 {
    match x {
        None => max_stack(s.id),
        Some(x) if x.same(s) => max_stack(x.id).saturating_sub(x.count),
        _ => 0,
    }
}

/// 往一格里放，返回放进去几件。
fn put(x: &mut Slot, s: Stack) -> u8 {
    let n = s.count.min(room(x.clone(), &s));
    if n > 0 {
        *x = s.with(x.clone().map_or(0, |x| x.count) + n);
    }
    n
}

/// depositMatching：快捷栏上记着是从这个架子拿的先放回原格，然后背包里（快捷栏上没记着的）跟过滤同类的都收进去。
pub fn deposit(items: &mut Vec<Slot>, at: IVec3, bag: &mut [Slot], mem: &mut Memory) -> bool {
    record(items);
    let mut changed = false;
    for h in 0..9 {
        let (Some(s), Some((_, k))) = (bag[h].clone(), mem.0[h].filter(|m| m.0 == at.to_array())) else { continue };
        let k = k as usize;
        if may(items, k, &s) {
            let n = put(&mut items[k], s.clone());
            if n > 0 {
                bag[h] = s.with(s.count - n);
                mem.0[h] = None;
                changed = true;
            }
        }
    }
    for i in 0..36 {
        let Some(s) = bag[i].clone().filter(|_| i >= 9 || mem.0[i].is_none()) else { continue };
        let Some(k) = (0..RACK).find(|&k| items[RACK + k].is_some() && may(items, k, &s) && room(items[k].clone(), &s) > 0) else { continue };
        let n = put(&mut items[k], s.clone());
        bag[i] = s.with(s.count - n);
        changed = true;
    }
    record(items);
    changed
}

/// canFitInInventory：除了 `skip` 那格，背包里放得下 `s`。
fn fits(bag: &[Slot], skip: usize, s: &Stack) -> bool {
    let left: u32 = (0..36).filter(|&i| i != skip).map(|i| room(bag[i].clone(), s) as u32).sum();
    left >= s.count as u32
}

/// storeInInventory：先叠到一样的上，再放空格。
fn store(bag: &mut [Slot], skip: usize, mut s: Stack) {
    for empty in [false, true] {
        for i in (0..36).filter(|&i| i != skip) {
            if bag[i].is_none() != empty {
                continue;
            }
            let n = put(&mut bag[i], s.clone());
            match s.with(s.count - n) {
                Some(r) => s = r,
                None => return,
            }
        }
    }
}

fn total(items: &[Slot]) -> u16 {
    items.iter().take(RACK).flatten().map(|s| s.count as u16).sum()
}

/// 架子里的东西变了：没过滤的记上，按前 5 格有几格放了东西换架子上摆的调料（updateDisplayState）；下一刻不再为这次响。
pub fn sync(c: &mut BlockCtx, p: IVec3) {
    let b = be(c, p);
    record(&mut b.items);
    let had = total(&b.items);
    let n = b.items[..5].iter().flatten().count().min(4) as u32;
    kit(c, p).had = had;
    let id = c.get(p);
    if num(id, "spice_level") != n {
        c.set(p, set_num(id, "spice_level", n));
    }
}

/// 在界面里放进去、拿出来：响一声，摆的样子跟着变。
pub fn tick(c: &mut BlockCtx, p: IVec3) {
    let now = total(&be(c, p).items);
    let had = kit(c, p).had;
    if now != had {
        sync(c, p);
        sound(c, p, if now > had { "entity.item_frame.add_item" } else { "entity.item_frame.remove_item" }, 1.0, 1.0);
    }
}

/// 架子在不在、离人 8 格以内（findBoundRack / validRack）。
fn near(c: &BlockCtx, p: IVec3, at: DVec3) -> bool {
    kind(c.get(p)) == K::Rack && (p.as_dvec3() + 0.5).distance_squared(at) <= 64.0
}

/// canReceiveReturned：这格收得下手上这叠。
fn takes(c: &mut BlockCtx, p: IVec3, k: usize, s: &Stack) -> bool {
    let items = &mut be(c, p).items;
    record(items);
    k < RACK && may(items, k, s) && room(items[k].clone(), s) >= s.count
}

fn fail(cx: &mut EditCx, key: &'static str) {
    cx.cmds.push(Cmd::Overlay(Text::with(key, Vec::new())));
}

/// 空着的格子点一下：忘掉这格的过滤（clearFilter）。
pub fn forget(cx: &mut EditCx, p: IVec3, k: usize) {
    let at = cx.player.pos;
    let c = &mut cx.level();
    if near(c, p, at) && k < RACK {
        let items = &mut be(c, p).items;
        record(items);
        if items[k].is_none() {
            items[RACK + k] = None;
        }
    }
}

/// 回收按钮（depositMatching）。
pub fn deposit_all(cx: &mut EditCx, p: IVec3) {
    let (at, mut mem, mut bag) = (cx.player.pos, memory(cx.player), cx.items.slots.clone());
    let c = &mut cx.level();
    if !near(c, p, at) {
        return fail(cx, msg!("rack_not_found"));
    }
    if !deposit(&mut be(c, p).items, p, &mut bag, &mut mem) {
        return fail(cx, msg!("rack_nothing_to_deposit"));
    }
    sync(c, p);
    sound(c, p, "entity.item_frame.add_item", 1.0, 1.0);
    cx.items.slots = bag;
    cx.cmds.push(remember(mem));
}

/// swapWithHotbar：把第 `k` 格拿到手上（快捷栏选中那格）；手上原来的先还回上次拿它的架子 / 这个架子里同类的空位，
/// 都不行就塞进背包。
pub fn swap(cx: &mut EditCx, p: IVec3, k: usize) {
    let (at, sel, mut mem, mut bag) = (cx.player.pos, cx.items.selected, memory(cx.player), cx.items.slots.clone());
    let c = &mut cx.level();
    if !near(c, p, at) {
        return fail(cx, msg!("rack_not_found"));
    }
    if !swapped(c, p, k, sel, &mut bag, &mut mem, at) {
        return fail(cx, msg!("rack_swap_failed"));
    }
    cx.items.slots = bag;
    cx.cmds.push(remember(mem));
}

fn swapped(c: &mut BlockCtx, p: IVec3, k: usize, sel: usize, bag: &mut [Slot], mem: &mut Memory, at: DVec3) -> bool {
    if k >= RACK || sel >= 9 {
        return false;
    }
    record(&mut be(c, p).items);
    let Some(want) = be(c, p).items[k].clone() else { return false };
    let taken = |c: &mut BlockCtx| sound(c, p, "entity.item_frame.remove_item", 1.0, 1.0);
    let held = bag[sel].clone();
    if let Some(h) = held.clone().filter(|h| h.same(&want)) {
        let n = want.count.min(max_stack(h.id).saturating_sub(h.count));
        if n > 0 {
            bag[sel] = h.with(h.count + n);
            be(c, p).items[k] = want.with(want.count - n);
            taken(c);
        }
        mem.0[sel] = Some((p.to_array(), k as u8));
        sync(c, p);
        return true;
    }
    let mut back = None;
    if let (Some(h), Some((q, j))) = (held.clone(), mem.0[sel]) {
        let (q, j) = (IVec3::from(q), j as usize);
        if near(c, q, at) && (q != p || j != k) && takes(c, q, j, &h) {
            back = Some((q, j));
        }
    }
    // findReturnSlot：这个架子里别的、有过滤、收得下的格子
    if let (Some(h), None) = (held.clone(), back) {
        back = (0..RACK).find(|&j| j != k && be(c, p).items[RACK + j].is_some() && takes(c, p, j, &h)).map(|j| (p, j));
    }
    if held.clone().is_some_and(|h| back.is_none() && !fits(bag, sel, &h)) {
        return false;
    }
    be(c, p).items[k] = None;
    if let Some(h) = held {
        match back {
            Some((q, j)) => {
                put(&mut be(c, q).items[j], h);
                sync(c, q);
            }
            None => {
                bag[sel] = None;
                store(bag, sel, h);
            }
        }
    }
    bag[sel] = Some(want);
    mem.0[sel] = Some((p.to_array(), k as u8));
    sync(c, p);
    taken(c);
    true
}

// ---- 界面 ----

/// 九个仓位在界面里的位置（AdvancedRackMenu）。
pub const CELLS: [[i16; 2]; RACK] = [[26, 29], [59, 29], [90, 29], [121, 29], [153, 29], [24, 110], [60, 110], [108, 110], [144, 110]];

fn menu_type() -> MenuType {
    /// 每格一个普通函数：菜单类型里只放得下函数指针。
    fn rule<const K: usize>(s: &Stack, items: &[Slot]) -> bool {
        may(items, K, s)
    }
    const RULES: [fn(&Stack, &[Slot]) -> bool; RACK] = [rule::<0>, rule::<1>, rule::<2>, rule::<3>, rule::<4>, rule::<5>, rule::<6>, rule::<7>, rule::<8>];
    fn quick_move(i: usize, _: &Stack) -> Vec<MoveTo> {
        vec![if i < RACK { MoveTo::new(RACK, RACK + 36, true) } else { MoveTo::new(0, RACK, false) }]
    }
    let mut slots: Vec<MenuSlot> = CELLS.iter().zip(RULES).enumerate().map(|(i, ([x, y], f))| MenuSlot::container(i as u8, *x, *y).can_place_item(f)).collect();
    slots.extend((0..27).map(|i| MenuSlot::player(9 + i as u8, 26 + i % 9 * 18, 153 + i / 9 * 18)));
    slots.extend((0..9).map(|i| MenuSlot::player(i as u8, 26 + i * 18, 210)));
    MenuType::new(slots, quick_move)
}

pub fn open(c: &mut BlockCtx, p: IVec3) {
    if let Some(&k) = MENU.get() {
        c.open_menu(p, k);
    }
}

pub fn register(r: &mut Registrar) -> MenuKey {
    let _ = MEMORY.set(r.attachment("rack_memory", AttachmentType::builder(Memory::default).serialize().sync(|m, out| out.extend(serde_json::to_vec(m).unwrap_or_default()), |b| serde_json::from_slice(b).ok()).build()));
    let key = r.menu_type("advanced_rack", menu_type());
    let _ = MENU.set(key);
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: IVec3 = IVec3::new(1, 2, 3);

    fn installed() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let mut jars = modjar::Jars::empty();
            jars.add_bundled("kaleidoscope_cookery", kaleidoscope_cookery::RESOURCES);
            jars.add_bundled("kaleidoscope_grilling", crate::RESOURCES);
            modjar::install(jars).expect("装得上自带的数据");
        });
        modtest::install_test_mods_with(&[&kaleidoscope_cookery::MOD, &crate::MOD]);
    }

    fn st(n: &str, k: u8) -> Slot {
        Some(Stack::named(n, k).unwrap_or_else(|| panic!("没有 {n}")))
    }

    fn g(n: &str) -> String {
        format!("kaleidoscope_grilling:{n}")
    }

    #[test]
    fn rack_filters_and_deposit() {
        installed();
        let mut items = vec![st("kaleidoscope_cookery:oil_pot", 1), None, None, None, None, st("flint_and_steel", 1), None, None, None];
        record(&mut items);
        assert_eq!(items.len(), 2 * RACK);
        assert_eq!(items[RACK].clone().map(|s| s.name()), Some("kaleidoscope_cookery:oil_pot"));
        // 前 5 格只收调料，后 4 格只收厨具；有过滤的格子只收同类
        assert!(may(&items, 1, &st(&g("pending_seasoning"), 1).unwrap()));
        assert!(!may(&items, 1, &st("flint_and_steel", 1).unwrap()));
        assert!(!may(&items, 0, &st(&g("empty_seasoning_bottle"), 1).unwrap()));
        items[1] = st(&g("empty_seasoning_bottle"), 1);
        record(&mut items);
        assert!(may(&items, 1, &st(&g("special_seasoning"), 1).unwrap()));
        // 拿走以后过滤还在：回收时背包里同类的放回去，快捷栏记着的放回原格
        items[1] = None;
        items[5] = None;
        let mut bag: [Slot; 36] = [const { None }; 36];
        bag[0] = st("flint_and_steel", 1);
        bag[20] = st(&g("pending_seasoning"), 1);
        bag[21] = st("stone", 10);
        let mut mem = Memory::default();
        mem.0[0] = Some((AT.to_array(), 5));
        assert!(deposit(&mut items, AT, &mut bag, &mut mem));
        assert_eq!(items[5].clone().map(|s| s.name()), Some("flint_and_steel"));
        assert_eq!(items[1].clone().map(|s| s.name().to_string()), Some(g("pending_seasoning")));
        assert!(bag[0].is_none() && bag[20].is_none() && bag[21].is_some() && mem.0[0].is_none());
        assert!(!deposit(&mut items, AT, &mut bag, &mut mem));
    }
}
