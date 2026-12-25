//! 升级卡每刻干的活（各 UpgradeWrapper.tick）和捡东西时先进背包（IPickupResponseUpgrade）。
//! 原版每张卡把冷却时刻写在物品数据里；这里放在内存（不存档），重进游戏冷却从头算。

use crate::drops::ItemEntity;
use crate::inventory::{Inventory, Slot, Stack};
use glam::IVec3;
use sim::backpack::{self as bp, Active, Kind, flag, num};
use sim::level::Level;
use sim::player::Player;
use std::collections::HashMap;

/// 打开着的背包在哪。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Where {
    /// 物品栏第几格（0..9 快捷栏，含手上拿着的）。
    Main(usize),
    Off,
    /// 胸甲栏。
    Chest,
    /// 饰品的背饰格。
    Back,
    /// 放在地上的。
    Block(IVec3),
}

impl Where {
    /// 身上那一格（地上的不在身上）。
    pub fn slot<'a>(&self, inv: &'a mut Inventory) -> Option<&'a mut Slot> {
        Some(match *self {
            Where::Main(i) => &mut inv.items[i],
            Where::Off => &mut inv.offhand,
            Where::Chest => &mut inv.armor[2],
            Where::Back => &mut inv.curios.slots[crate::curio::BACK],
            Where::Block(_) => return None,
        })
    }

    pub fn get(&self, inv: &Inventory) -> Slot {
        match *self {
            Where::Main(i) => inv.items[i],
            Where::Off => inv.offhand,
            Where::Chest => inv.armor[2],
            Where::Back => inv.curios.slots[crate::curio::BACK],
            Where::Block(_) => None,
        }
    }
}

/// 装满液体的容器是什么液体。
pub fn bucket_fluid(id: world::BlockId) -> Option<&'static str> {
    match sim::item::name(id) {
        "water_bucket" => Some("water"),
        "lava_bucket" => Some("lava"),
        _ => None,
    }
}

#[derive(Default)]
pub struct Work {
    /// 每张卡（Level::upgrades 的编号）下次能动的时刻。
    cool: HashMap<usize, u64>,
    /// 自动熔炼的三个小冷却：放成品、拿燃料、拿原料（outputCooldown / fuelCooldown / inputCooldown）。
    auto: HashMap<usize, [u32; 3]>,
    /// 界面里也起作用的销毁 / 压缩：上一刻背包各格的样子，变了的格子才处理（ISlotChangeResponseUpgrade.onSlotChange）。
    seen: HashMap<usize, Vec<Option<(Stack, u32)>>>,
}

/// 身上所有背包（PlayerInventoryProvider：饰品、盔甲、副手、物品栏）。
pub fn worn(inv: &Inventory) -> Vec<Where> {
    let is = |s: Slot| s.is_some_and(|s| bp::is_backpack(s.id));
    [Where::Back, Where::Chest, Where::Off].into_iter().chain((0..36).map(Where::Main)).filter(|w| is(w.get(inv))).collect()
}

/// 开过的背包（没开过的里面是空的，升级也没装，不用管）。
fn opened(inv: &Inventory, lv: &Level, w: Where) -> Option<usize> {
    w.get(inv).and_then(|s| bp::pack_index(s.tag)).filter(|&i| i < lv.backpacks.len())
}

/// 捡到地上的东西：先给身上背包里的拾取 / 磁铁升级（PickupUpgradeWrapper.pickup）。返回剩下几个。
pub fn pickup(inv: &Inventory, lv: &mut Level, s: Stack) -> u8 {
    let mut left = s.count as u32;
    for w in worn(inv) {
        let Some(i) = opened(inv, lv, w) else { continue };
        for a in lv.chain_upgrades(i) {
            let ok = match a.info.kind {
                Kind::Pickup => true,
                Kind::Magnet => !lv.upgrades[a.up].flag(flag::NO_PICKUP),
                _ => false,
            };
            if ok && lv.contents_match(&a, &s) {
                left = lv.io_insert(a.pack, s, left);
                if left == 0 {
                    return 0;
                }
            }
        }
    }
    left as u8
}

/// 每游戏刻：身上每个背包的升级都动一下。
pub fn tick(work: &mut Work, now: u64, p: &mut Player, inv: &mut Inventory, lv: &mut Level, items: &mut [ItemEntity]) {
    if !p.alive() {
        return;
    }
    let mut packs = Vec::new();
    for w in worn(inv) {
        if let Some(i) = opened(inv, lv, w) {
            packs.push(i);
        }
    }
    for i in packs {
        // 正面展示的东西跟着格子变（捡到、吃掉、补货之后），一秒对一次
        if now % 20 == 0 {
            lv.refresh_look(i);
        }
        for a in lv.chain_upgrades(i) {
            gui_work(work, lv, &a);
            if work.cool.get(&a.up).is_some_and(|&t| now < t) {
                continue;
            }
            let wait = match a.info.kind {
                Kind::Magnet => magnet(p, inv, lv, &a, items),
                Kind::Feeding => feed(p, inv, lv, &a),
                Kind::Refill => {
                    refill(inv, lv, &a);
                    5
                }
                Kind::Smelting => {
                    if lv.upgrades[a.up].cook() { 0 } else { 10 }
                }
                Kind::AutoSmelting => auto_smelt(work, lv, &a),
                Kind::Tank => tank(lv, &a),
                _ => 0,
            };
            if wait > 0 {
                work.cool.insert(a.up, now + wait);
            }
        }
    }
}

/// MagnetUpgradeWrapper.pickupItems：半径内的掉落物直接吸进背包。返回冷却。
fn magnet(p: &mut Player, inv: &Inventory, lv: &mut Level, a: &Active, items: &mut [ItemEntity]) -> u64 {
    let _ = inv;
    if lv.upgrades[a.up].flag(flag::NO_PICKUP) {
        return 40;
    }
    let r = a.info.radius;
    let b = p.pos.floor();
    let (lo, hi) = (b - r, b + 1.0 + r);
    let mut any = false;
    let mut cool = 40;
    for it in items.iter_mut() {
        let q = it.pos;
        if it.stack.count == 0 || it.picked.is_some() || it.no_magnet || q.x < lo.x || q.y < lo.y || q.z < lo.z || q.x > hi.x || q.y > hi.y || q.z > hi.z {
            continue;
        }
        any = true;
        if !lv.contents_match(a, &it.stack) {
            continue;
        }
        let left = lv.io_insert(a.pack, it.stack, it.stack.count as u32) as u8;
        if left < it.stack.count {
            it.stack.count = left;
            p.sound("entity.item.pickup", 0.2, 2.0, 1.4);
            cool = 10;
        }
    }
    if any { cool } else { 10 }
}

/// FeedingUpgradeWrapper：饿了就从背包里拿吃的直接吃。返回冷却（还饿 10，不饿 100）。
fn feed(p: &mut Player, inv: &mut Inventory, lv: &mut Level, a: &Active) -> u64 {
    let hunger = 20 - p.vitals.food;
    if hunger <= 0 {
        return 100;
    }
    let u = &lv.upgrades[a.up];
    let (mode, hurt_ok) = (u.num(num::HUNGER), !u.flag(flag::NO_HURT));
    let hurt = p.vitals.health < p.vitals.max_health() - 0.1;
    for j in lv.pack_chain(a.pack) {
        for c in 0..lv.backpacks[j].items.len() {
            let Some((s, _)) = lv.backpacks[j].items[c] else { continue };
            let Some(f) = sim::vitals::food(s.name()) else { continue };
            if f.nutrition < 1 || !lv.upgrades[a.up].filter.matches(&s, false) || !p.can_eat(f.always) {
                continue;
            }
            let enough = match mode {
                0 => true,
                1 => f.nutrition / 2 <= hunger,
                _ => f.nutrition <= hunger,
            };
            if !(enough || hurt_ok && hurt) {
                continue;
            }
            lv.backpacks[j].take(c, 1);
            p.consume(s.name(), &f);
            if let Some(r) = f.left.and_then(|n| Stack::named(n, 1))
                && lv.io_insert(a.pack, r, 1) > 0
                && inv.add(r, false) > 0
            {
                lv.events.push(sim::level::Event::Pop { pos: p.pos.floor().as_ivec3(), stack: r });
            }
            return if p.vitals.food < 20 { 10 } else { 100 };
        }
    }
    100
}

/// RefillUpgradeWrapper.tryRefillFilter：过滤格里每样东西补满一组（目标：任意处 / 主手 / 副手 / 快捷栏第几格）。
fn refill(inv: &mut Inventory, lv: &mut Level, a: &Active) {
    let u = &lv.upgrades[a.up];
    let wants: Vec<(Stack, u8)> = u.filter.items.iter().enumerate().filter_map(|(k, f)| f.map(|f| (f, if a.info.advanced { u.targets.get(k).copied().unwrap_or(0) } else { 0 }))).collect();
    for (f, t) in wants {
        let max = f.max() as i64;
        let same = |s: Slot| s.filter(|s| s.same(&f));
        let target: Option<Slot> = match t {
            0 => None,
            1 if inv.carry.is_some() => continue,
            1 => Some(inv.items[inv.selected]),
            2 => Some(inv.offhand),
            k => Some(inv.items[(k - 3) as usize]),
        };
        let mut missing = match target {
            None => {
                let have: i64 = inv.items.iter().chain(inv.armor.iter()).chain(std::iter::once(&inv.offhand)).filter_map(|&s| same(s)).map(|s| s.count as i64).sum();
                (max - have).max(0)
            }
            Some(s) => max - same(s).map_or(0, |s| s.count as i64),
        };
        if let Some(c) = same(inv.carried) {
            missing -= missing.min(c.count as i64);
        }
        if missing <= 0 {
            continue;
        }
        // 先看背包里有多少，放得下多少再真拿
        let have: u64 = lv.pack_chain(a.pack).iter().map(|&j| lv.backpacks[j].count(&f)).sum();
        let n = (missing as u64).min(have) as u8;
        if n == 0 {
            continue;
        }
        let put = match t {
            0 => n - inv.add(Stack { count: n, ..f }, false),
            _ => {
                let slot = match t {
                    1 => &mut inv.items[inv.selected],
                    2 => &mut inv.offhand,
                    k => &mut inv.items[(k - 3) as usize],
                };
                match *slot {
                    None => {
                        *slot = Some(Stack { count: n, ..f });
                        n
                    }
                    Some(s) if s.same(&f) => {
                        *slot = Some(Stack { count: s.count + n, ..s });
                        n
                    }
                    _ => 0,
                }
            }
        };
        if put > 0 {
            lv.io_extract(a.pack, &f, put as u32);
        }
    }
}

/// AutoCookingUpgradeWrapper.tick：成品放回背包、从背包拿燃料和原料，再烧。返回冷却。
fn auto_smelt(work: &mut Work, lv: &mut Level, a: &Active) -> u64 {
    let cd = work.auto.entry(a.up).or_default();
    // 成品（还有烧剩的空桶之类）放回背包
    if cd[0] > 0 {
        cd[0] -= 1;
    } else {
        let mut moved = false;
        for k in [2, 1] {
            let Some(s) = lv.upgrades[a.up].slots[k] else { continue };
            if k == 1 && sim::rules::rules().fuel(s.id) > 0 {
                continue;
            }
            let left = lv.io_insert(a.pack, s, s.count as u32) as u8;
            if left < s.count {
                lv.upgrades[a.up].slots[k] = s.with(left);
                moved |= k == 2;
            }
        }
        if !moved {
            cd[0] = 60;
        }
    }
    for (k, i) in [(1usize, 1usize), (0, 2)] {
        if cd[i] > 0 {
            cd[i] -= 1;
        } else if !pull(lv, a, k) {
            cd[i] = 60;
        }
    }
    let burning = lv.upgrades[a.up].cook();
    let idle = !burning && cd.iter().all(|&c| c == 0) && lv.upgrades[a.up].num(num::COOK) == 0;
    if idle { 10 } else { 0 }
}

/// tryPullingGetUnsucessful：格子空就拿背包里第一样能用的一组，不满就补满。返回拿到没有。
fn pull(lv: &mut Level, a: &Active, k: usize) -> bool {
    let chain = lv.pack_chain(a.pack);
    let u = &lv.upgrades[a.up];
    let valid = |s: &Stack| {
        if k == 1 {
            sim::rules::rules().fuel(s.id) > 0 && u.fuel.matches(s, true)
        } else {
            sim::rules::rules().smelt(s.id).is_some() && u.filter.matches(s, false)
        }
    };
    let cur = u.slots[k];
    let want = match cur {
        Some(s) if s.count >= s.max() || !valid(&s) => return false,
        Some(s) => Some(s),
        None => chain.iter().find_map(|&j| lv.backpacks[j].items.iter().flatten().map(|c| c.0).find(|s| valid(s))),
    };
    let Some(w) = want else { return false };
    let room = w.max() - cur.map_or(0, |c| c.count);
    let got = lv.io_extract(a.pack, &w, room as u32) as u8;
    if got == 0 {
        return false;
    }
    lv.upgrades[a.up].slots[k] = Some(Stack { count: cur.map_or(0, |c| c.count) + got, ..w });
    true
}

/// TankUpgradeWrapper.tick：0 格的满桶倒进储罐（空桶到 2 格），1 格的空桶装出来（满桶到 3 格）。干了活冷却 20 刻。
fn tank(lv: &mut Level, a: &Active) -> u64 {
    let cap = lv.tank_capacity(a.pack);
    let u = &mut lv.upgrades[a.up];
    if u.slots.len() < 4 {
        return 0;
    }
    let mut did = false;
    let bucket = Stack::named("bucket", 1);
    if let (Some(s), Some(b)) = (u.slots[0], bucket)
        && let Some(fl) = bucket_fluid(s.id)
    {
        let amount = u.num(num::TANK);
        let out_ok = u.slots[2].is_none_or(|o| o.same(&b) && o.count < o.max());
        if (amount == 0 || u.text == fl) && amount + 1000 <= cap && out_ok {
            u.text = fl.to_string();
            u.set_num(num::TANK, amount + 1000);
            u.slots[0] = s.with(s.count - 1);
            u.slots[2] = Some(Stack { count: u.slots[2].map_or(0, |o| o.count) + 1, ..b });
            did = true;
        }
    }
    if let Some(s) = u.slots[1]
        && s.name() == "bucket"
        && u.num(num::TANK) >= 1000
        && u.slots[3].is_none()
        && let Some(full) = Stack::named(&format!("{}_bucket", u.text), 1)
    {
        u.set_num(num::TANK, u.num(num::TANK) - 1000);
        u.slots[1] = s.with(s.count - 1);
        u.slots[3] = Some(full);
        did = true;
    }
    if did {
        lv.refresh_look(a.pack);
        20
    } else {
        0
    }
}

/// 销毁（总是销毁那档）、压缩开了“界面里也起作用”：这刻变了的格子马上处理。
fn gui_work(work: &mut Work, lv: &mut Level, a: &Active) {
    let u = &lv.upgrades[a.up];
    let on = match a.info.kind {
        Kind::Void => u.flag(flag::WORK_IN_GUI) && u.num(num::VOID) == 0,
        Kind::Compacting => u.flag(flag::WORK_IN_GUI),
        _ => false,
    };
    if !on {
        return;
    }
    let now = lv.backpacks[a.pack].items.clone();
    let before = work.seen.insert(a.up, now.clone());
    let Some(before) = before else { return };
    for (c, cell) in now.iter().enumerate() {
        if before.get(c) == Some(cell) {
            continue;
        }
        let Some((s, _)) = *cell else { continue };
        if a.info.kind == Kind::Void {
            if lv.upgrades[a.up].filter.matches(&s, false) {
                lv.backpacks[a.pack].items[c] = None;
            }
        } else {
            lv.compact_slot(a, c);
        }
    }
    work.seen.insert(a.up, lv.backpacks[a.pack].items.clone());
}

// ------------------------------------------------------------ 工具切换（ToolSwapperUpgradeWrapper）

thread_local! {
    /// lastMinedBlock：同一种方块接着挖、手上的又好用，就不换。
    static LAST: std::cell::Cell<world::BlockId> = const { std::cell::Cell::new(world::AIR) };
}

fn is_sword(s: &Stack) -> bool {
    s.name().ends_with("_sword")
}

fn is_tool(s: &Stack) -> bool {
    let n = s.name();
    n == "shears" || ["_pickaxe", "_axe", "_shovel", "_hoe"].iter().any(|t| n.ends_with(t))
}

/// isGoodAtBreakingBlock：挖得下来，而且挖得快（速度 > 1.5 或者一下就碎）。
fn good_at(s: Slot, id: world::BlockId) -> bool {
    let b = world::blocks::reg().block(id);
    (!b.needs_tool || sim::rules::can_harvest(s, id)) && (sim::rules::mine_speed(s, id) > 1.5 || b.hardness == 0.0)
}

fn swappers(inv: &Inventory, lv: &mut Level) -> Vec<Active> {
    let mut v = Vec::new();
    for w in worn(inv) {
        if let Some(i) = opened(inv, lv, w) {
            v.extend(lv.chain_upgrades(i).into_iter().filter(|a| a.info.kind == Kind::ToolSwapper));
        }
    }
    v
}

/// 背包里 c 格那件换到主手，主手原来那件放回背包。
fn swap_in(inv: &mut Inventory, lv: &mut Level, pack: usize, c: usize, main: Stack) -> bool {
    let p = &lv.backpacks[pack];
    let Some((tool, n)) = p.items[c] else { return false };
    if p.room(&main) < main.count as u64 && n > 1 {
        return false;
    }
    lv.backpacks[pack].take(c, 1);
    let left = lv.pack_put(pack, main, main.count as u32) as u8;
    inv.items[inv.selected] = Some(Stack { count: 1, ..tool });
    if let Some(r) = main.with(left) {
        inv.add(r, false);
    }
    true
}

/// 开始挖方块（onBlockClick）：手上是工具或剑时，换成背包里挖这个最快的工具。
pub fn swap_for_block(p: &Player, inv: &mut Inventory, lv: &mut Level, id: world::BlockId) {
    use sim::player::GameMode;
    if matches!(p.mode, GameMode::Creative | GameMode::Spectator) || inv.carry.is_some() || id == world::AIR {
        return;
    }
    let Some(main) = inv.items[inv.selected] else { return };
    if bp::is_backpack(main.id) || !(is_sword(&main) || is_tool(&main)) {
        return;
    }
    let b = world::blocks::reg().block(id);
    for a in swappers(inv, lv) {
        let u = &lv.upgrades[a.up];
        let mode = u.num(num::TOOL);
        if mode == 2 || mode == 1 && is_sword(&main) || !u.filter.matches(&main, false) {
            continue;
        }
        let mut best = 0.0;
        if good_at(Some(main), id) {
            if LAST.get() == id || b.hardness == 0.0 {
                return;
            }
            best = sim::rules::mine_speed(Some(main), id);
        }
        LAST.set(id);
        let mut pick = None;
        for (c, cell) in lv.backpacks[a.pack].items.iter().enumerate() {
            let Some((s, _)) = *cell else { continue };
            if !u.filter.matches(&s, false) || !good_at(Some(s), id) {
                continue;
            }
            let speed = sim::rules::mine_speed(Some(s), id);
            if speed >= 30.0 * b.hardness {
                pick = Some(c);
                break;
            }
            if speed > best {
                best = speed;
                pick = Some(c);
            }
        }
        if let Some(c) = pick
            && swap_in(inv, lv, a.pack, c, main)
        {
            return;
        }
    }
}

/// 打生物（onAttackEntity）：手上是工具（不是剑）时换成背包里最疼的剑，没有剑就换最疼的斧头。
pub fn swap_for_mob(inv: &mut Inventory, lv: &mut Level) {
    let Some(main) = inv.items[inv.selected] else { return };
    if inv.carry.is_some() || is_sword(&main) || !is_tool(&main) || bp::is_backpack(main.id) {
        return;
    }
    for a in swappers(inv, lv) {
        let chain = lv.pack_chain(a.pack);
        let u = &lv.upgrades[a.up];
        if u.flag(flag::NO_SWAP_WEAPON) || !u.filter.matches(&main, false) {
            continue;
        }
        let dmg = |s: &Stack| crate::access::weapon(s.name()).0;
        let mut axe: Option<(Option<(usize, usize)>, f32)> = main.name().ends_with("_axe").then_some((None, dmg(&main)));
        let mut sword: Option<(Option<(usize, usize)>, f32)> = None;
        for j in chain {
            for (c, cell) in lv.backpacks[j].items.iter().enumerate() {
                let Some((s, _)) = *cell else { continue };
                if !u.filter.matches(&s, false) {
                    continue;
                }
                let d = dmg(&s);
                let slot = if s.name().ends_with("_axe") { &mut axe } else if is_sword(&s) { &mut sword } else { continue };
                if slot.is_none_or(|b| d > b.1) {
                    *slot = Some((Some((j, c)), d));
                }
            }
        }
        if let Some((Some((j, c)), _)) = sword.or(axe)
            && swap_in(inv, lv, j, c, main)
        {
            return;
        }
    }
}

/// 换工具键（高级工具切换，onBlockInteract）：换成背包里对着的方块用得上的下一件工具。
pub fn swap_key(inv: &mut Inventory, lv: &mut Level, id: world::BlockId) -> bool {
    let main = inv.items[inv.selected];
    if main.is_some_and(|m| bp::is_backpack(m.id)) || inv.carry.is_some() {
        return false;
    }
    let held = main.map(|m| m.id);
    for a in swappers(inv, lv) {
        if !a.info.advanced {
            continue;
        }
        let chain = lv.pack_chain(a.pack);
        let u = &lv.upgrades[a.up];
        let pick = chain.into_iter().find_map(|j| {
            lv.backpacks[j].items.iter().enumerate().find_map(|(c, cell)| cell.filter(|(s, _)| Some(s.id) != held && is_tool(s) && u.filter.matches(s, false) && good_at(Some(*s), id)).map(|_| (j, c)))
        });
        if let Some((j, c)) = pick {
            let Some(main) = main else {
                let Some((tool, _)) = lv.backpacks[j].take(c, 1) else { return false };
                inv.items[inv.selected] = Some(Stack { count: 1, ..tool });
                return true;
            };
            return swap_in(inv, lv, j, c, main);
        }
    }
    false
}

/// 按 K 打开哪个（PlayerInventoryProvider 的顺序：饰品 → 盔甲 → 副手 → 物品栏）。
pub fn first(inv: &Inventory) -> Option<Where> {
    let is = |s: Slot| s.is_some_and(|s| bp::is_backpack(s.id));
    [Where::Back, Where::Chest, Where::Off].into_iter().find(|w| is(w.get(inv))).or_else(|| (0..36).map(Where::Main).find(|w| is(w.get(inv))))
}

/// Alt + Z / X…：开关身上第一个背包第 k 个升级格里的卡（UpgradeTogglePayload）。返回提示的键和那张卡。
pub fn toggle(inv: &Inventory, lv: &mut Level, k: usize) -> Option<(&'static str, Stack)> {
    let s = first(inv)?.get(inv)?;
    let pack = bp::pack_index(s.tag).filter(|&i| i < lv.backpacks.len())?;
    let card = lv.backpacks[pack].upgrades.get(k).copied().flatten()?;
    let kind = bp::upgrade_info(card.id)?.kind;
    if !bp::Pack::can_disable(kind) {
        return None;
    }
    let u = bp::upgrade_index(card.tag).filter(|&u| u < lv.upgrades.len())?;
    let up = &mut lv.upgrades[u];
    up.off = !up.off;
    Some((if up.off { "gui.sophisticatedbackpacks.status.upgrade_switched_off" } else { "gui.sophisticatedbackpacks.status.upgrade_switched_on" }, card))
}
