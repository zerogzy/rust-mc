//! 模组事件在权威一侧的事：触发左键、右键、使用物品、玩家每刻这些事件，执行交给玩家的命令
//! （给物品、扣血、着火、药水、提示）。事件和命令的定义在 `sim::hooks`；启动时建事件总线在 `client`。

use crate::access::{EditWorld, Sight, edit};
use crate::drops::Drops;
use crate::inventory::Inventory;
use sim::commands::{Done, Hit, Trigger};
use sim::enchantment_helper::on_item;
use sim::experience::Gain;
use sim::hooks::command::Text;
use sim::hooks::{Actor, Cancel, Cmd, EditCx, Event, Living, LivingExperienceDrop, PlayerItems};
use sim::item::{Slot, Stack};
use sim::level::{Event as Ev, Level};
use sim::mob::monster::EquipmentSlot;
use sim::player::Player;

/// 事件里的玩家：主手、副手、四格盔甲从物品栏拿。
pub fn actor<'a>(p: &'a Player, inv: &Inventory) -> Actor<'a> {
    Actor { player: p, held: inv.selected_stack(), offhand: inv.offhand.clone(), armor: inv.armor.clone() }
}

/// 在 client 触发一个事件（第 1 层）。交出的命令放进 `lv.events`（`Event::Cmd`），这一刻里由 `drain` 执行。
/// 返回事件是不是被取消了。
pub fn fire<E: Event>(lv: &mut Level, w: &impl EditWorld, ev: &mut E::Of<'_>) -> bool {
    fire_near::<E>(lv, w, None, ev)
}

/// 同 [`fire`]，处理器还能看世界里的生物（carryon-logic design.md D1）。
pub fn fire_near<E: Event>(lv: &mut Level, w: &impl EditWorld, mobs: Option<&sim::mob::Mobs>, ev: &mut E::Of<'_>) -> bool {
    if !lv.hooks.has::<E>() {
        return false;
    }
    let cmds = lv.fire_near::<E>(&Sight(w), mobs, ev);
    lv.events.extend(cmds.into_iter().map(Ev::Cmd));
    ev.cancelled()
}

/// 把刚触发的事件交出的 [`Cmd::Edit`] 当场做掉：打人、挖方块之前换手上的东西，要赶在算伤害、算速度之前
/// （NeoForge 的处理器本来就是当场改；sophisticatedbackpacks-mod design.md D4）。`from` 是触发之前 `lv.events` 有几条，
/// 别的命令照旧等 `drain`。
pub fn edits_now(from: usize, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level) {
    if !lv.events[from.min(lv.events.len())..].iter().any(|e| matches!(e, Ev::Cmd(Cmd::Edit(_)))) {
        return;
    }
    let mut now = Vec::new();
    for e in lv.events.split_off(from) {
        match e {
            Ev::Cmd(c @ Cmd::Edit(_)) => now.push(c),
            e => lv.events.push(e),
        }
    }
    let mut note = None;
    apply(now, p, inv, w, lv, &mut note);
    lv.events.extend(note.map(|m| Ev::Cmd(Cmd::Overlay(m))));
}

/// 按顺序执行命令：方块命令（换方块、拆方块、扔物品）交给 `Edits::run`，玩家命令改玩家、物品栏和快捷栏上方的提示。
/// 给的物品放不下的掉在玩家脚下；扣血按魔法伤害；着火取较长的；药水是（效果，刻，等级）。
/// 玩家死着时命令照常执行在他身上；执行任何命令之前、每条扣血之后先 [`settle_death`]，命令看到的是已经掉空的物品栏
/// （vanilla-parity design.md D3）。
pub fn apply(cmds: Vec<Cmd>, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<Text>) {
    settle_death(p, inv, &*w, lv);
    let mut blocks = Vec::new();
    for c in cmds {
        if !c.for_player() {
            blocks.push(c);
            continue;
        }
        // 方块命令和玩家命令按交出的顺序：先把攒着的方块命令做掉
        if !blocks.is_empty() {
            let list = std::mem::take(&mut blocks);
            edit(w, lv, |e| e.run(list));
        }
        match c {
            Cmd::Give(s) => {
                // Inventory.add：创造模式放不下的直接没了
                let left = inv.add(s.clone(), p.mode == sim::player::GameMode::Creative);
                if let Some(s) = s.with(left) {
                    lv.events.push(Ev::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
                }
            }
            Cmd::Damage(d) if d > 0.0 => {
                p.hurt_in(&Sight(&*w), sim::vitals::Cause::Magic, d);
                settle_death(p, inv, &*w, lv);
            }
            Cmd::Hurt { cause, amount } if amount > 0.0 => {
                p.hurt_in(&Sight(&*w), cause, amount);
                settle_death(p, inv, &*w, lv);
            }
            Cmd::Fire(secs) if secs > 0 => p.ignite(secs.saturating_mul(20)),
            Cmd::Potion(e, ticks, amp) => p.affect(e, ticks, amp),
            Cmd::Message(m) => *note = Some(Text::Literal(m)),
            Cmd::SetData { holder: sim::hooks::Holder::Player, key, value } => {
                p.attachments.set_any(key, &*value.0);
            }
            Cmd::InventoryAdd { item, count, or_else } => {
                if !inv.add_count(item, count, p.mode == sim::player::GameMode::Creative) {
                    apply(or_else, p, inv, w, lv, note);
                }
            }
            Cmd::SpawnAtPlayer { item, count, dy } => spawn_at(p, item, count, dy, lv),
            Cmd::RemoveEffect(e) => p.remove_effect(e),
            Cmd::AddEffect(e) => p.add_effect(e),
            Cmd::InstantEffect { effect, amplifier, scale } => p.apply_instant(effect, amplifier, scale),
            Cmd::Freeze(ticks) => p.vitals.frozen = ticks.max(0),
            Cmd::Swing { offhand } => lv.events.push(Ev::Swing { offhand, ticks: 6 }),
            // ftb-essentials-mod（design.md D2）：头三种要动整局游戏或者要翻译，放进 `asks` 由 `Game::answer` 当场做
            c @ (Cmd::Teleport { .. } | Cmd::OpenMenu { .. } | Cmd::Overlay(_) | Cmd::EditMobs(_) | Cmd::To(..)) => lv.asks.push(c),
            Cmd::SetHealth(h) => p.vitals.health = h.clamp(0.0, p.vitals.max_health()),
            Cmd::SetSaturation(s) => p.vitals.saturation = s.clamp(0.0, p.vitals.food as f32),
            Cmd::Eat { food, saturation } => {
                let v = &mut p.vitals;
                v.food = v.food.saturating_add(food).clamp(0, 20);
                v.saturation = (v.saturation + food as f32 * saturation * 2.0).clamp(0.0, v.food as f32);
            }
            Cmd::Consume(s) => {
                if let Some(f) = sim::vitals::food(s.name()) {
                    p.consume(s.name(), &f);
                }
            }
            Cmd::Hide(on) => p.hidden = on,
            Cmd::Exhaust(n) => p.tire(n),
            Cmd::ClearFire => p.vitals.fire = p.vitals.fire.min(0),
            Cmd::RemoveAllEffects => {
                let all: Vec<_> = p.vitals.effects.iter().map(|e| e.0).collect();
                all.into_iter().for_each(|e| p.remove_effect(e));
            }
            Cmd::SetAbilities(a) => {
                p.wings = a.may_fly.unwrap_or(p.wings);
                p.flying = a.flying.unwrap_or(p.flying);
                p.god = a.invulnerable.unwrap_or(p.god);
            }
            Cmd::SetSpeedModifier { id, amount } => p.set_speed_modifier(id, amount),
            Cmd::SetInventorySlot { slot, stack } => {
                let cell = match slot {
                    0..36 => Some(&mut inv.items[slot]),
                    36..40 => Some(&mut inv.armor[slot - 36]),
                    40 => Some(&mut inv.offhand),
                    _ => None,
                };
                if let Some(s) = cell {
                    *s = stack.filter(|s| s.count > 0);
                }
            }
            Cmd::PlaceBlock { pos, state, entity, hit, sneaking, then, or_else } => {
                let done = edit(w, lv, |e| e.place_with(pos, state, entity.as_deref(), &hit, sneaking, &actor(p, inv)));
                apply(if done { then } else { or_else }, p, inv, w, lv, note);
            }
            Cmd::Edit(step) => {
                let mut items = items_of(inv);
                let (next, open) = edit(w, lv, |edits| {
                    let mut cx = EditCx { edits, player: p, items: &mut items, cmds: Vec::new() };
                    step.run(&mut cx);
                    let next = cx.cmds;
                    (next, edits.take_open())
                });
                lv.open = open.or(lv.open);
                put_items(inv, items);
                apply(next, p, inv, w, lv, note);
            }
            _ => {}
        }
    }
    if !blocks.is_empty() {
        edit(w, lv, |e| e.run(blocks));
    }
    inv.hands = lv.hooks.hands(&p.attachments);
}

/// 物品栏拿给模组改的那一份。
pub fn items_of(inv: &Inventory) -> PlayerItems {
    PlayerItems {
        armor: inv.armor.clone(),
        carried: inv.carried.clone(),
        extra: inv.extra.clone(),
        hands_busy: inv.hands.busy,
        ..PlayerItems::new(&inv.items, inv.offhand.clone(), inv.selected)
    }
}

/// 改完写回来。
pub(crate) fn put_items(inv: &mut Inventory, items: PlayerItems) {
    inv.items.clone_from_slice(&items.slots[..36]);
    inv.offhand = items.slots[PlayerItems::OFFHAND].clone();
    (inv.armor, inv.carried, inv.extra) = (items.armor, items.carried, items.extra);
}

/// `SpawnAtPlayer` 最多拆成几个掉落物（每个最多 255 个）；规则里写了离谱的数量时不卡死（vanilla-parity design.md D4）。
pub const SPAWN_SPLIT_MAX: i32 = 64;

/// 照 26.3 `Entity.spawnAtLocation(ItemStack, float)`：在玩家坐标加 `(0, dy, 0)` 生成掉落物，初速度 x、z 各在 [-0.1, 0.1)、
/// y 是 0.2（`ItemEntity` 的构造），拾取延迟 10 刻（`fx` 处理 `Throw` 时给）。数量小于等于 0 什么也不做（空的物品）。
/// 一个掉落物最多 255 个，多的拆开，位置相同、初速度各自随机；最多拆 [`SPAWN_SPLIT_MAX`] 个，再多的丢掉、写一条警告。
#[doc(hidden)]
pub fn spawn_at(p: &Player, item: sim::item::Stack, count: i32, dy: f32, lv: &mut Level) {
    let pos = p.pos + glam::DVec3::new(0.0, dy as f64, 0.0);
    let mut left = count;
    for _ in 0..SPAWN_SPLIT_MAX {
        if left <= 0 {
            return;
        }
        let n = left.min(255);
        let vx = lv.float() as f64 * 0.2 - 0.1;
        let vz = lv.float() as f64 * 0.2 - 0.1;
        lv.events.push(Ev::Throw { pos, vel: glam::DVec3::new(vx, 0.2, vz), stack: sim::item::Stack { count: n as u8, ..item.clone() } });
        left -= n;
    }
    if left > 0 {
        world::log::warn(format!("在玩家身上生成 {} 个 {} 超过上限 {}，多出的 {left} 个丢掉", count, item.name(), SPAWN_SPLIT_MAX * 255));
    }
}

/// 玩家已经死了、物品栏还没掉过时，把物品栏每一格（主栏、盔甲、副手、鼠标上拿着的、合成格、模组加的格子）取出来，
/// 每一叠交一个 `Event::Scatter` 掉出去，并记下"掉过了"（照 26.3 `ServerPlayer.die` 当场 `dropAllDeathLoot`，
/// openspec 变更 vanilla-parity 的 design.md D3）。活着或已经掉过时什么也不做。旁观者不掉（`die` 里 `!isSpectator()`）。
/// 东西掉完再在脚下给经验（experience-orbs design.md D6）。
pub fn settle_death(p: &mut Player, inv: &mut Inventory, w: &impl EditWorld, lv: &mut Level) {
    if p.alive() || inv.death_dropped {
        return;
    }
    inv.death_dropped = true;
    // 挨最后一下掉的耐久先写回去，坏了的不掉出来
    crate::gear::settle(p, inv);
    // 规则 `keep_inventory` 开着时不掉（`Player.dropEquipment`）
    if p.mode == sim::player::GameMode::Spectator || lv.game_rules.on(sim::gamerules::Rule::KEEP_INVENTORY) {
        return;
    }
    let pos = p.pos + glam::DVec3::new(0.0, p.eye_height_target() as f64 - 0.3, 0.0);
    // Player.destroyVanishingCursedItems：主栏、副手、盔甲、模组的格子里有消失诅咒的没了；鼠标上、合成格里的照掉
    let enchantments = lv.enchantments.clone();
    let vanishes = |s: &sim::item::Stack| on_item(s, &enchantments, EquipmentSlot::MainHand).iter().any(|h| h.enchantment.works.prevent_equipment_drop);
    for s in inv.items.iter_mut().chain([&mut inv.offhand]).chain(&mut inv.armor).chain(&mut inv.extra.slots) {
        *s = s.clone().filter(|s| !vanishes(s));
    }
    // 顺序照 `Inventory.dropAll`：主栏，再按 `EquipmentSlot` 副手、盔甲（脚到头）；原版不在这里掉的排在最后
    let all = inv.items.iter_mut().chain([&mut inv.offhand]).chain(&mut inv.armor).chain([&mut inv.carried]).chain(&mut inv.craft).chain(&mut inv.extra.slots);
    for stack in all.filter_map(Option::take) {
        lv.events.push(Ev::Scatter { pos, stack });
    }
    // Player.getBaseExperienceReward；玩家总是给（`isAlwaysExperienceDropper`），不看谁打死的、不看规则 `mob_drops`
    let original = p.xp.level.saturating_mul(7).min(100);
    let who = actor(p, inv);
    let mut ev = LivingExperienceDrop { entity: Living::Player(&who), attacking_player: None, original, amount: original, cancel: false };
    if !fire::<LivingExperienceDrop>(lv, w, &mut ev) && ev.amount > 0 {
        // 本刻的世界事件可能已结算完，死亡当场生成，不能等下一次 settle。
        lv.award(w, p.pos, ev.amount);
    }
}

/// 把 `lv.events` 里的命令取出来执行，别的事件留着、顺序不变。
pub fn drain(p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<Text>) {
    // 玩家受伤、死亡事件交出的命令（mod-entity-ai design.md D9）
    let hurt = p.take_bus_cmds();
    if !hurt.is_empty() {
        apply(hurt, p, inv, w, lv, note);
    }
    // 方块命令执行时引起的事件只会再交出玩家命令（方块命令在 Edits 里就做掉了），所以最多两轮
    while lv.events.iter().any(|e| matches!(e, Ev::Cmd(_))) {
        let mut cmds = Vec::new();
        let mut rest = Vec::with_capacity(lv.events.len());
        for e in std::mem::take(&mut lv.events) {
            match e {
                Ev::Cmd(c) => cmds.push(c),
                e => rest.push(e),
            }
        }
        lv.events = rest;
        apply(cmds, p, inv, w, lv, note);
    }
}

/// 玩家每刻事件：每刻触发一次，死着、睡着时也照常触发（26.3 `ServerPlayer.doTick` 每刻都调 `Player.tick()`，
/// vanilla-parity design.md D2），交出的命令当场执行。`n` 是游戏刻。
pub fn player_tick(n: u64, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<Text>) {
    player_tick_near(n, None, p, inv, w, lv, note);
}

/// 同 [`player_tick`]，处理器还能看世界里的生物（carryon-logic design.md D1）。
pub fn player_tick_near(n: u64, mobs: Option<&sim::mob::Mobs>, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<Text>) {
    if !lv.hooks.has::<sim::hooks::PlayerTick>() {
        return;
    }
    let cmds = {
        let who = actor(p, inv);
        let mut ev = sim::hooks::PlayerTick { actor: &who, tick: n };
        lv.fire_near::<sim::hooks::PlayerTick>(&Sight(&*w), mobs, &mut ev)
    };
    apply(cmds, p, inv, w, lv, note);
}

/// 右键第 `i` 只生物的事件（design.md D2、D4）：没人订阅时不建事件、返回 false。返回事件是不是被取消了；交出的命令进 `lv.events`。
pub fn entity_interact(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, mobs: &sim::mob::Mobs, i: usize) -> bool {
    if !lv.hooks.has::<sim::hooks::EntityInteract>() {
        return false;
    }
    let who = actor(p, inv);
    fire_near::<sim::hooks::EntityInteract>(lv, w, Some(mobs), &mut sim::hooks::EntityInteract { actor: &who, target: &mobs.list[i], cancel: false })
}

/// 挖掘速度事件（design.md D5）：`speed` 是算上工具、效果、水下、离地以后的速度。返回处理器给的新速度；取消了是 None
/// （挖不动）。调用方先判过有人订阅。
#[allow(clippy::too_many_arguments)]
pub fn break_speed(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, state: world::BlockId, pos: glam::IVec3, speed: f32) -> Option<f32> {
    let who = actor(p, inv);
    let mut ev = sim::hooks::BreakSpeed { actor: &who, state, pos, original_speed: speed, new_speed: speed, cancel: false };
    if fire::<sim::hooks::BreakSpeed>(lv, w, &mut ev) {
        return None;
    }
    Some(ev.new_speed)
}

/// 攻击实体事件（design.md D2、D4）：同 [`entity_interact`]。
pub fn attack_entity(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, target: &sim::mob::Mob) -> bool {
    if !lv.hooks.has::<sim::hooks::AttackEntity>() {
        return false;
    }
    let who = actor(p, inv);
    fire::<sim::hooks::AttackEntity>(lv, w, &mut sim::hooks::AttackEntity { actor: &who, target, cancel: false })
}

/// 受伤、死亡、重生事件（design.md D6）：每刻在玩家每刻事件之前调一次。取走 `p.hurts`，经 `sim::hooks::life_events`
/// 按受伤 → 死亡 → 重生触发，交出的命令当场执行。重生时 `Controller::respawn` 已经把旧玩家记进 `life`。
pub fn life_tick(life: &mut sim::hooks::Life, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<Text>) {
    let hurts = std::mem::take(&mut p.hurts);
    for cause in std::mem::take(&mut p.deflected) {
        let hit = Hit { cause: Some(cause), blocked: true, ..Hit::default() };
        lv.notes.add(Trigger::EntityHurtPlayer, || Done { hit: Some(hit), ..Done::default() });
    }
    // 受伤时当场触发的事件（受伤前、扣血前、死亡）交出的命令排在前面（mod-entity-ai design.md D9）
    let mut cmds = p.take_bus_cmds();
    cmds.extend({
        let who = actor(p, inv);
        sim::hooks::life_events(lv, &Sight(&*w), life, &who, hurts)
    });
    if !cmds.is_empty() {
        apply(cmds, p, inv, w, lv, note);
    }
    // 命令可能换了手上的东西、附件，做完再同步给下一次受伤用
    p.sync_bus(lv, inv.selected_stack(), inv.offhand.clone(), inv.armor.clone());
}

/// 客户端到服务端的消息送达（design.md D12）：每刻在 [`life_tick`] 之后、[`player_tick`] 之前调，经
/// `sim::hooks::deliver_payloads` 按发出的先后交给处理器，交出的命令当场执行。队列空时什么也不做。
pub fn payload_tick(p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<Text>) {
    let cmds = {
        let who = actor(p, inv);
        sim::hooks::deliver_payloads(lv, &Sight(&*w), &who)
    };
    if !cmds.is_empty() {
        apply(cmds, p, inv, w, lv, note);
    }
}

impl crate::Game {
    /// 联机时到的一条（openspec 变更 mod-payloads），轮到发它的人时调；处理器回的写上他的名字。
    pub fn payload(&mut self, kind: usize, value: &sim::hooks::PayloadValue, sender: &str, w: &mut impl EditWorld) {
        let cmds = {
            let who = actor(&self.player, &self.inv);
            sim::hooks::deliver_payload(&mut self.lv, &Sight(&*w), &who, kind, value)
        };
        if !cmds.is_empty() {
            apply(cmds, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        }
        self.answer(w);
        self.lv.hooks.address_replies(sender);
    }
}

/// 捡起之前的事件（design.md D7，NeoForge `ItemEntityPickupEvent.Pre`）：返回处理器定的 `can_pickup` 和它拿剩下几个。
/// 调用方先判过有人订阅。
pub fn pickup_pre(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, stack: Stack, pickup_delay: u32) -> (sim::hooks::TriState, u8) {
    let who = actor(p, inv);
    let mut ev = sim::hooks::ItemEntityPickupPre { actor: &who, stack: stack.clone(), pickup_delay, can_pickup: sim::hooks::TriState::Default };
    fire::<sim::hooks::ItemEntityPickupPre>(lv, w, &mut ev);
    (ev.can_pickup, ev.stack.count.min(stack.count))
}

/// 给玩家经验，先问 `XpChange`、`LevelChange`（experience-orbs design.md D4）。
pub fn gain(lv: &mut Level, w: &impl EditWorld, p: &mut Player, inv: &Inventory, g: Gain) {
    use sim::hooks::{LevelChange, XpChange};
    if !lv.hooks.has::<XpChange>() && !lv.hooks.has::<LevelChange>() {
        return p.gain(g);
    }
    p.gain_asking(g, &mut |p, g| {
        let who = actor(p, inv);
        match g {
            Gain::Points(amount) => {
                let mut ev = XpChange { actor: &who, amount, cancel: false };
                (!fire::<XpChange>(lv, w, &mut ev)).then_some(ev.amount)
            }
            Gain::Levels(levels) => {
                let mut ev = LevelChange { actor: &who, levels, cancel: false };
                (!fire::<LevelChange>(lv, w, &mut ev)).then_some(ev.levels)
            }
        }
    });
}

/// 捡东西之前问模组要不要拿附近的（[`sim::hooks::NearbyItems`]）。
pub fn nearby_items(items: &mut Drops, lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory) {
    use sim::hooks::{NearItem, NearbyItems};
    if !lv.hooks.has::<NearbyItems>() {
        return;
    }
    let near = |it: &&mut crate::drops::ItemEntity| {
        it.stack.count > 0 && it.picked.is_none() && !it.no_magnet && (it.pos - p.pos).abs().max_element() <= NearbyItems::REACH
    };
    let list = items.list.iter_mut().filter(near).map(|it| NearItem { pos: it.pos, stack: it.stack.clone() }).collect();
    let who = actor(p, inv);
    let mut ev = NearbyItems { actor: &who, items: list };
    fire::<NearbyItems>(lv, w, &mut ev);
    for (it, left) in items.list.iter_mut().filter(near).zip(ev.items) {
        it.stack.count = left.stack.count.min(it.stack.count);
    }
}

/// 捡到以后的事件（design.md D7，NeoForge `ItemEntityPickupEvent.Post`）：`current_stack` 是地上剩下的（全捡完时数量 0）。
pub fn pickup_post(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, original_stack: Stack, current_stack: Stack) {
    if !lv.hooks.has::<sim::hooks::ItemEntityPickupPost>() {
        return;
    }
    let who = actor(p, inv);
    fire::<sim::hooks::ItemEntityPickupPost>(lv, w, &mut sim::hooks::ItemEntityPickupPost { actor: &who, original_stack, current_stack });
}

/// 把物品丢到世界里（mod-interaction-events design.md D7）：有人订阅就先触发 `ItemToss`，取消了掉落物不出现
/// （物品已经从物品栏拿走，就没了，照 NeoForge `CommonHooks.onPlayerTossEvent`）；没取消或没人订阅照旧 `items.throw`。
/// 处理器交出的命令进 `lv.events`，下一次 `drain` 执行。返回掉落物有没有出现。
pub fn toss(items: &mut Drops, lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, stack: Stack) -> bool {
    if lv.hooks.has::<sim::hooks::ItemToss>() {
        let who = actor(p, inv);
        if fire::<sim::hooks::ItemToss>(lv, w, &mut sim::hooks::ItemToss { actor: &who, stack: stack.clone(), cancel: false }) {
            return false;
        }
    }
    items.throw(p, stack);
    true
}

/// 吃完、喝完以后（farmers-dislikes-mod design.md D4）：有人订阅就触发 `UseItemFinish`，返回手里最后是什么。
/// 处理器交出的命令进 `lv.events`，下一次 `drain` 执行。
pub fn use_item_finish(lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &Inventory, item: Stack, result_stack: Slot) -> Slot {
    if !lv.hooks.has::<sim::hooks::UseItemFinish>() {
        return result_stack;
    }
    let who = actor(p, inv);
    let mut ev = sim::hooks::UseItemFinish { actor: &who, item, result_stack };
    fire::<sim::hooks::UseItemFinish>(lv, w, &mut ev);
    ev.result_stack
}

/// 丢弃键：从主手拿出最多 `n` 个，经 [`toss`] 丢出去。主手是空的返回 false（调用方拿到 true 才挥手）。
pub fn drop_held(items: &mut Drops, lv: &mut Level, w: &impl EditWorld, p: &Player, inv: &mut Inventory, n: u8) -> bool {
    let Some(st) = inv.take(false, n) else { return false };
    toss(items, lv, w, p, inv, st);
    true
}

/// 挥手命令（mod-interaction-events design.md D10）：`lv.events` 里有没有处理器（或 `swing` 命令）交出的 `Event::Swing`：(挥几刻, 副手的？)。不取走事件。
/// `Game::tick` 在 `Game::settle` 取走世界事件之前看一眼，有就让本地一侧的挥手动画从头开始（照 `LivingEntity.swing`）。
pub fn swing(lv: &Level) -> Option<(u32, bool)> {
    lv.events.iter().find_map(|e| if let sim::level::Event::Swing { ticks, offhand } = e { Some((*ticks, *offhand)) } else { None })
}
