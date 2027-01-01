//! 升级卡每刻干的活（各 UpgradeWrapper.tick）和捡东西时先进背包（IPickupResponseUpgrade）。
//! 原版每张卡把冷却时刻写在物品数据里；这里放在内存（不存档），重进游戏冷却从头算。

use crate::packs::{self as bp, Active, Kind, Pack, Packs, flag, num};
use modapi::building::sim::item::{name, weapon};
use modapi::building::sim::rules::{can_harvest, mine_speed};
use modapi::player::Player;
use modapi::{AIR, BlockId, Cmd, DVec3, GameMode, IVec3, NearItem, PlayerItems, Slot, Stack, WorldRules, food, reg};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 饰品的背饰格（curios）。
pub const BACK: &str = "curios:back";
pub const CHEST: usize = 2;

/// 打开着的背包在哪。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Where {
    /// 物品栏第几格（0..9 快捷栏，含手上拿着的）。
    Main(usize),
    Off,
    /// 胸甲栏。
    Chest,
    /// 饰品的背饰格。
    Back,
    /// 放在地上的。
    Block(#[serde(with = "cell")] IVec3),
}

impl Where {
    /// 身上那一格（地上的不在身上）。
    pub fn slot<'a>(&self, inv: &'a mut PlayerItems) -> Option<&'a mut Slot> {
        Some(match *self {
            Where::Main(i) => inv.slots[..PlayerItems::OFFHAND].get_mut(i)?,
            Where::Off => &mut inv.slots[PlayerItems::OFFHAND],
            Where::Chest => &mut inv.armor[CHEST],
            Where::Back => return inv.extra.slot_mut(BACK),
            Where::Block(_) => return None,
        })
    }

    pub fn get(&self, inv: &PlayerItems) -> Slot {
        match *self {
            Where::Main(i) => inv.slots[..PlayerItems::OFFHAND].get(i).cloned().flatten(),
            Where::Off => inv.slots[PlayerItems::OFFHAND].clone(),
            Where::Chest => inv.armor[CHEST].clone(),
            Where::Back => inv.extra.get(BACK),
            Where::Block(_) => None,
        }
    }
}

/// 往物品栏里加（Inventory.add）：先叠到手上、副手、别的格子，再找空格。返回剩下几个。
pub fn add(inv: &mut PlayerItems, s: Stack) -> u8 {
    let mut left = s.count;
    let order = || [inv.selected, PlayerItems::OFFHAND].into_iter().chain(0..PlayerItems::OFFHAND);
    for i in order().collect::<Vec<_>>() {
        if let Some(d) = inv.slots[i].clone().filter(|d| d.same(&s)) {
            let k = d.max().saturating_sub(d.count).min(left);
            inv.slots[i] = d.with(d.count + k);
            left -= k;
        }
    }
    for slot in inv.slots[..PlayerItems::OFFHAND].iter_mut().filter(|s| s.is_none()) {
        let k = s.max().min(left);
        *slot = s.with(k);
        left -= k;
    }
    left
}

mod cell {
    use modapi::IVec3;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(p: &IVec3, s: S) -> Result<S::Ok, S::Error> {
        p.to_array().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<IVec3, D::Error> {
        <[i32; 3]>::deserialize(d).map(IVec3::from)
    }
}

/// 装满液体的容器是什么液体。
pub fn bucket_fluid(id: BlockId) -> Option<&'static str> {
    match name(id) {
        "water_bucket" => Some("water"),
        "lava_bucket" => Some("lava"),
        _ => None,
    }
}

#[derive(Default)]
pub struct Work {
    /// 每张卡（[`Packs::upgrades`] 的编号）下次能动的时刻。
    cool: HashMap<usize, u64>,
    /// 自动熔炼的三个小冷却：放成品、拿燃料、拿原料（outputCooldown / fuelCooldown / inputCooldown）。
    auto: HashMap<usize, [u32; 3]>,
    /// 界面里也起作用的销毁 / 压缩：上一刻背包各格的样子，变了的格子才处理（ISlotChangeResponseUpgrade.onSlotChange）。
    seen: HashMap<usize, Vec<Option<(Stack, u32)>>>,
    /// 现在第几刻。
    now: u64,
}

/// 身上所有背包（PlayerInventoryProvider：饰品、盔甲、副手、物品栏）。
pub fn worn(inv: &PlayerItems) -> Vec<Where> {
    let is = |s: Slot| s.is_some_and(|s| bp::is_backpack(s.id));
    [Where::Back, Where::Chest, Where::Off].into_iter().chain((0..36).map(Where::Main)).filter(|w| is(w.get(inv))).collect()
}

/// 开过的背包（没开过的里面是空的，升级也没装，不用管）。
fn opened(inv: &PlayerItems, lv: &Packs, w: Where) -> Option<usize> {
    w.get(inv).and_then(|s| bp::pack_index(s.tag)).filter(|&i| i < lv.backpacks.len())
}

/// 身上开过的背包，按上面的先后。
pub fn worn_packs(inv: &PlayerItems, lv: &Packs) -> Vec<u32> {
    worn(inv).into_iter().filter_map(|w| opened(inv, lv, w)).map(|i| i as u32).collect()
}

/// 捡到地上的东西：先给身上背包里的拾取 / 磁铁升级（PickupUpgradeWrapper.pickup）。返回剩下几个。
pub fn pickup(worn: &[u32], lv: &mut Packs, s: Stack) -> u8 {
    let mut left = s.count as u32;
    for i in on_hand(worn, lv) {
        for a in lv.chain_upgrades(i) {
            let ok = match a.info.kind {
                Kind::Pickup => true,
                Kind::Magnet => !lv.upgrades[a.up].flag(flag::NO_PICKUP),
                _ => false,
            };
            if ok && lv.contents_match(&a, &s) {
                left = lv.io_insert(a.pack, s.clone(), left);
                if left == 0 {
                    return 0;
                }
            }
        }
    }
    left as u8
}

fn on_hand(worn: &[u32], lv: &Packs) -> Vec<usize> {
    worn.iter().map(|&i| i as usize).filter(|&i| i < lv.backpacks.len()).collect()
}

/// 每游戏刻：身上每个背包的升级都动一下（磁铁另见 [`magnets`]）。
pub fn tick(now: u64, p: &Player, inv: &mut PlayerItems, lv: &mut Packs, recipes: &WorldRules, cmds: &mut Vec<Cmd>) {
    if !p.alive() {
        return;
    }
    lv.work.now = now;
    for i in worn_packs(inv, lv) {
        let i = i as usize;
        // 正面展示的东西跟着格子变（捡到、吃掉、补货之后），一秒对一次
        if now % 20 == 0 {
            lv.refresh_look(i);
        }
        for a in lv.chain_upgrades(i) {
            gui_work(lv, &a);
            if a.info.kind == Kind::Magnet || lv.work.cool.get(&a.up).is_some_and(|&t| now < t) {
                continue;
            }
            let wait = match a.info.kind {
                Kind::Feeding => feed(p, inv, lv, &a, cmds),
                Kind::Refill => {
                    refill(inv, lv, &a);
                    5
                }
                Kind::Smelting => {
                    if lv.upgrades[a.up].cook_in(recipes) { 0 } else { 10 }
                }
                Kind::AutoSmelting => auto_smelt(lv, &a, recipes),
                Kind::Tank => tank(lv, &a),
                _ => 0,
            };
            if wait > 0 {
                lv.work.cool.insert(a.up, now + wait);
            }
        }
    }
}

/// 身上的磁铁升级都吸一遍。`random` 给声音的高低用。
pub fn magnets(worn: &[u32], pos: DVec3, lv: &mut Packs, items: &mut [NearItem], random: &mut dyn FnMut() -> f32, cmds: &mut Vec<Cmd>) {
    let now = lv.work.now;
    for i in on_hand(worn, lv) {
        for a in lv.chain_upgrades(i) {
            if a.info.kind == Kind::Magnet && lv.work.cool.get(&a.up).is_none_or(|&t| now >= t) {
                let wait = magnet(pos, lv, &a, items, random, cmds);
                lv.work.cool.insert(a.up, now + wait);
            }
        }
    }
}

/// MagnetUpgradeWrapper.pickupItems：半径内的掉落物直接吸进背包。返回冷却。
fn magnet(pos: DVec3, lv: &mut Packs, a: &Active, items: &mut [NearItem], random: &mut dyn FnMut() -> f32, cmds: &mut Vec<Cmd>) -> u64 {
    if lv.upgrades[a.up].flag(flag::NO_PICKUP) {
        return 40;
    }
    let r = a.info.radius;
    let b = pos.floor();
    let (lo, hi) = (b - r, b + 1.0 + r);
    let mut any = false;
    let mut cool = 40;
    for it in items.iter_mut() {
        if it.stack.count == 0 || it.pos.cmplt(lo).any() || it.pos.cmpgt(hi).any() {
            continue;
        }
        any = true;
        if !lv.contents_match(a, &it.stack) {
            continue;
        }
        let left = lv.io_insert(a.pack, it.stack.clone(), it.stack.count as u32) as u8;
        if left < it.stack.count {
            it.stack.count = left;
            let pitch = (random() - random()) * 1.4 + 2.0;
            cmds.push(Cmd::PlaySound { name: modapi::Identifier::of("minecraft", "entity.item.pickup").expect("合法的名字"), pos, volume: 0.2, pitch });
            cool = 10;
        }
    }
    if any { cool } else { 10 }
}

/// FeedingUpgradeWrapper：饿了就从背包里拿吃的直接吃。返回冷却（还饿 10，不饿 100）。
fn feed(p: &Player, inv: &mut PlayerItems, lv: &mut Packs, a: &Active, cmds: &mut Vec<Cmd>) -> u64 {
    let hunger = 20 - p.vitals.food;
    if hunger <= 0 {
        return 100;
    }
    // 同一刻别的背包已经喂过：等它吃下去再看
    if cmds.iter().any(|c| matches!(c, Cmd::Consume(_))) {
        return 1;
    }
    let u = &lv.upgrades[a.up];
    let (mode, hurt_ok) = (u.num(num::HUNGER), !u.flag(flag::NO_HURT));
    let hurt = p.vitals.health < p.vitals.max_health() - 0.1;
    for j in lv.pack_chain(a.pack) {
        for c in 0..lv.backpacks[j].items.len() {
            let Some((s, _)) = lv.backpacks[j].items[c].clone() else { continue };
            let Some(f) = food(s.name()) else { continue };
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
            cmds.push(Cmd::Consume(s.with(1).unwrap_or(s)));
            if let Some(r) = f.left.and_then(|n| Stack::named(n, 1))
                && lv.io_insert(a.pack, r.clone(), 1) > 0
                && add(inv, r.clone()) > 0
            {
                cmds.push(Cmd::Give(r));
            }
            return if p.vitals.food + f.nutrition < 20 { 10 } else { 100 };
        }
    }
    100
}

/// RefillUpgradeWrapper.tryRefillFilter：过滤格里每样东西补满一组（目标：任意处 / 主手 / 副手 / 快捷栏第几格）。
fn refill(inv: &mut PlayerItems, lv: &mut Packs, a: &Active) {
    let u = &lv.upgrades[a.up];
    let wants: Vec<(Stack, u8)> = u.filter.items.iter().enumerate().filter_map(|(k, f)| f.clone().map(|f| (f, if a.info.advanced { u.targets.get(k).copied().unwrap_or(0) } else { 0 }))).collect();
    for (f, t) in wants {
        let max = f.max() as i64;
        let same = |s: Slot| s.filter(|s| s.same(&f));
        let target: Option<Slot> = match t {
            0 => None,
            1 if inv.hands_busy => continue,
            1 => Some(inv.selected_stack()),
            2 => Some(inv.slots[PlayerItems::OFFHAND].clone()),
            k => Some(inv.slots[..9].get(k as usize - 3).cloned().flatten()),
        };
        let mut missing = match target {
            None => {
                let have: i64 = inv.slots.iter().chain(inv.armor.iter()).filter_map(|s| same(s.clone())).map(|s| s.count as i64).sum();
                (max - have).max(0)
            }
            Some(s) => max - same(s).map_or(0, |s| s.count as i64),
        };
        if let Some(c) = same(inv.carried.clone()) {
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
            0 => n - add(inv, Stack { count: n, ..f.clone() }),
            _ => {
                let slot = match t {
                    1 => &mut inv.slots[inv.selected],
                    2 => &mut inv.slots[PlayerItems::OFFHAND],
                    k => &mut inv.slots[(k as usize - 3).min(8)],
                };
                match slot.clone() {
                    None => {
                        *slot = Some(Stack { count: n, ..f.clone() });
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
fn auto_smelt(lv: &mut Packs, a: &Active, recipes: &WorldRules) -> u64 {
    let mut cd = lv.work.auto.get(&a.up).copied().unwrap_or_default();
    // 成品（还有烧剩的空桶之类）放回背包
    if cd[0] > 0 {
        cd[0] -= 1;
    } else {
        let mut moved = false;
        for k in [2, 1] {
            let Some(s) = lv.upgrades[a.up].slots[k].clone() else { continue };
            if k == 1 && recipes.is_fuel(s.id) {
                continue;
            }
            let left = lv.io_insert(a.pack, s.clone(), s.count as u32) as u8;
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
        } else if !pull(lv, a, k, recipes) {
            cd[i] = 60;
        }
    }
    lv.work.auto.insert(a.up, cd);
    let burning = lv.upgrades[a.up].cook_in(recipes);
    let idle = !burning && cd.iter().all(|&c| c == 0) && lv.upgrades[a.up].num(num::COOK) == 0;
    if idle { 10 } else { 0 }
}

/// tryPullingGetUnsucessful：格子空就拿背包里第一样能用的一组，不满就补满。返回拿到没有。
fn pull(lv: &mut Packs, a: &Active, k: usize, recipes: &WorldRules) -> bool {
    let chain = lv.pack_chain(a.pack);
    let u = &lv.upgrades[a.up];
    let valid = |s: &Stack| {
        if k == 1 {
            recipes.is_fuel(s.id) && u.fuel.matches(s, true)
        } else {
            recipes.cook_in("furnace", s.id).is_some() && u.filter.matches(s, false)
        }
    };
    let cur = u.slots[k].clone();
    let want = match &cur {
        Some(s) if s.count >= s.max() || !valid(s) => return false,
        Some(s) => Some(s.clone()),
        None => chain.iter().find_map(|&j| lv.backpacks[j].items.iter().flatten().map(|c| c.0.clone()).find(|s| valid(s))),
    };
    let Some(w) = want else { return false };
    let room = w.max() - cur.as_ref().map_or(0, |c| c.count);
    let got = lv.io_extract(a.pack, &w, room as u32) as u8;
    if got == 0 {
        return false;
    }
    lv.upgrades[a.up].slots[k] = Some(Stack { count: cur.map_or(0, |c| c.count) + got, ..w });
    true
}

/// TankUpgradeWrapper.tick：0 格的满桶倒进储罐（空桶到 2 格），1 格的空桶装出来（满桶到 3 格）。干了活冷却 20 刻。
fn tank(lv: &mut Packs, a: &Active) -> u64 {
    let cap = lv.tank_capacity(a.pack);
    let u = &mut lv.upgrades[a.up];
    if u.slots.len() < 4 {
        return 0;
    }
    let mut did = false;
    let bucket = Stack::named("bucket", 1);
    if let (Some(s), Some(b)) = (u.slots[0].clone(), bucket)
        && let Some(fl) = bucket_fluid(s.id)
    {
        let amount = u.num(num::TANK);
        let out_ok = u.slots[2].clone().is_none_or(|o| o.same(&b) && o.count < o.max());
        if (amount == 0 || u.text == fl) && amount + 1000 <= cap && out_ok {
            u.text = fl.to_string();
            u.set_num(num::TANK, amount + 1000);
            u.slots[0] = s.with(s.count - 1);
            u.slots[2] = Some(Stack { count: u.slots[2].clone().map_or(0, |o| o.count) + 1, ..b });
            did = true;
        }
    }
    if let Some(s) = u.slots[1].clone()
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
fn gui_work(lv: &mut Packs, a: &Active) {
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
    let before = lv.work.seen.insert(a.up, now.clone());
    let Some(before) = before else { return };
    for (c, cell) in now.iter().enumerate() {
        if before.get(c) == Some(cell) {
            continue;
        }
        let Some((s, _)) = cell.clone() else { continue };
        if a.info.kind == Kind::Void {
            if lv.upgrades[a.up].filter.matches(&s, false) {
                lv.backpacks[a.pack].items[c] = None;
            }
        } else {
            lv.compact_slot(a, c);
        }
    }
    let now = lv.backpacks[a.pack].items.clone();
    lv.work.seen.insert(a.up, now);
}

// ------------------------------------------------------------ 工具切换（ToolSwapperUpgradeWrapper）

fn is_sword(s: &Stack) -> bool {
    s.name().ends_with("_sword")
}

fn is_tool(s: &Stack) -> bool {
    let n = s.name();
    n == "shears" || ["_pickaxe", "_axe", "_shovel", "_hoe"].iter().any(|t| n.ends_with(t))
}

/// isGoodAtBreakingBlock：挖得下来，而且挖得快（速度 > 1.5 或者一下就碎）。
fn good_at(s: Slot, id: BlockId) -> bool {
    let b = reg().block(id);
    (!b.needs_tool || can_harvest(s.clone(), id)) && (mine_speed(s, id) > 1.5 || b.hardness == 0.0)
}

fn swappers(inv: &PlayerItems, lv: &mut Packs) -> Vec<Active> {
    let mut v = Vec::new();
    for w in worn(inv) {
        if let Some(i) = opened(inv, lv, w) {
            v.extend(lv.chain_upgrades(i).into_iter().filter(|a| a.info.kind == Kind::ToolSwapper));
        }
    }
    v
}

/// 背包里 c 格那件换到主手，主手原来那件放回背包。
fn swap_in(inv: &mut PlayerItems, lv: &mut Packs, pack: usize, c: usize, main: Stack) -> bool {
    let p = &lv.backpacks[pack];
    let Some((tool, n)) = p.items[c].clone() else { return false };
    if p.room(&main) < main.count as u64 && n > 1 {
        return false;
    }
    lv.backpacks[pack].take(c, 1);
    let left = lv.pack_put(pack, main.clone(), main.count as u32) as u8;
    inv.slots[inv.selected] = Some(Stack { count: 1, ..tool });
    if let Some(r) = main.with(left) {
        add(inv, r);
    }
    true
}

/// 开始挖方块（onBlockClick）：手上是工具或剑时，换成背包里挖这个最快的工具。
/// `last` = 这个玩家上次挖的方块（lastMinedBlock）：同一种方块接着挖、手上的又好用，就不换。
pub fn swap_for_block(p: &Player, inv: &mut PlayerItems, lv: &mut Packs, id: BlockId, last: &mut BlockId) {
    if matches!(p.mode, GameMode::Creative | GameMode::Spectator) || inv.hands_busy || id == AIR {
        return;
    }
    let Some(main) = inv.slots[inv.selected].clone() else { return };
    if bp::is_backpack(main.id) || !(is_sword(&main) || is_tool(&main)) {
        return;
    }
    let b = reg().block(id);
    for a in swappers(inv, lv) {
        let u = &lv.upgrades[a.up];
        let mode = u.num(num::TOOL);
        if mode == 2 || mode == 1 && is_sword(&main) || !u.filter.matches(&main, false) {
            continue;
        }
        let mut best = 0.0;
        if good_at(Some(main.clone()), id) {
            if *last == id || b.hardness == 0.0 {
                return;
            }
            best = mine_speed(Some(main.clone()), id);
        }
        *last = id;
        let mut pick = None;
        for (c, cell) in lv.backpacks[a.pack].items.iter().enumerate() {
            let Some((s, _)) = cell.clone() else { continue };
            if !u.filter.matches(&s, false) || !good_at(Some(s.clone()), id) {
                continue;
            }
            let speed = mine_speed(Some(s), id);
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
            && swap_in(inv, lv, a.pack, c, main.clone())
        {
            return;
        }
    }
}

/// 打生物（onAttackEntity）：手上是工具（不是剑）时换成背包里最疼的剑，没有剑就换最疼的斧头。
pub fn swap_for_mob(inv: &mut PlayerItems, lv: &mut Packs) {
    let Some(main) = inv.slots[inv.selected].clone() else { return };
    if inv.hands_busy || is_sword(&main) || !is_tool(&main) || bp::is_backpack(main.id) {
        return;
    }
    for a in swappers(inv, lv) {
        let chain = lv.pack_chain(a.pack);
        let u = &lv.upgrades[a.up];
        if u.flag(flag::NO_SWAP_WEAPON) || !u.filter.matches(&main, false) {
            continue;
        }
        let dmg = |s: &Stack| weapon(s.name()).0;
        let mut axe: Option<(Option<(usize, usize)>, f32)> = main.name().ends_with("_axe").then_some((None, dmg(&main)));
        let mut sword: Option<(Option<(usize, usize)>, f32)> = None;
        for j in chain {
            for (c, cell) in lv.backpacks[j].items.iter().enumerate() {
                let Some((s, _)) = cell.clone() else { continue };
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
            && swap_in(inv, lv, j, c, main.clone())
        {
            return;
        }
    }
}

/// 换工具键（高级工具切换，onBlockInteract）：换成背包里对着的方块用得上的下一件工具。
pub fn swap_key(inv: &mut PlayerItems, lv: &mut Packs, id: BlockId) -> bool {
    let main = inv.slots[inv.selected].clone();
    if main.clone().is_some_and(|m| bp::is_backpack(m.id)) || inv.hands_busy {
        return false;
    }
    let held = main.clone().map(|m| m.id);
    for a in swappers(inv, lv) {
        if !a.info.advanced {
            continue;
        }
        let chain = lv.pack_chain(a.pack);
        let u = &lv.upgrades[a.up];
        let pick = chain.into_iter().find_map(|j| {
            lv.backpacks[j].items.iter().enumerate().find_map(|(c, cell)| cell.clone().filter(|(s, _)| Some(s.id) != held && is_tool(s) && u.filter.matches(s, false) && good_at(Some(s.clone()), id)).map(|_| (j, c)))
        });
        if let Some((j, c)) = pick {
            let Some(main) = main else {
                let Some((tool, _)) = lv.backpacks[j].take(c, 1) else { return false };
                inv.slots[inv.selected] = Some(Stack { count: 1, ..tool });
                return true;
            };
            return swap_in(inv, lv, j, c, main);
        }
    }
    false
}

/// 按 K 打开哪个（PlayerInventoryProvider 的顺序：饰品 → 盔甲 → 副手 → 物品栏）。
pub fn first(inv: &PlayerItems) -> Option<Where> {
    let is = |s: Slot| s.is_some_and(|s| bp::is_backpack(s.id));
    [Where::Back, Where::Chest, Where::Off].into_iter().find(|w| is(w.get(inv))).or_else(|| (0..36).map(Where::Main).find(|w| is(w.get(inv))))
}

/// Alt + Z / X…：开关身上第一个背包第 k 个升级格里的卡（UpgradeTogglePayload）。返回提示的键和那张卡。
pub fn toggle(inv: &PlayerItems, lv: &mut Packs, k: usize) -> Option<(&'static str, Stack)> {
    let s = first(inv)?.get(inv)?;
    let pack = bp::pack_index(s.tag).filter(|&i| i < lv.backpacks.len())?;
    let card = lv.backpacks[pack].upgrades.get(k).cloned().flatten()?;
    let kind = bp::upgrade_info(card.id)?.kind;
    if !Pack::can_disable(kind) {
        return None;
    }
    let u = bp::upgrade_index(card.tag).filter(|&u| u < lv.upgrades.len())?;
    let up = &mut lv.upgrades[u];
    up.off = !up.off;
    Some((if up.off { "gui.sophisticatedbackpacks.status.upgrade_switched_off" } else { "gui.sophisticatedbackpacks.status.upgrade_switched_on" }, card))
}
