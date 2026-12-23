//! InControl：按 `rules/*.json` 的规则拒绝或改动生成、掉落、挖、放、左右键和玩家身上的效果（design.md D10）。
//!
//! 规则的解析和匹配在 [`rules`]；这里在启动时读规则，订阅 7 个事件，把规则的动作换成命令。

pub mod rules;

use modapi::{Actor, AttachKey, AttachmentType, BreakBlock, Cmd, Ctx, Holder, IVec3, LeftClickBlock, MobDrops, MobSpawn, ModDef, PlaceBlock, PlayerTick, Prio, Registrar, Stack, UseItemOn, Who, Why};
use rules::{Ask, List, Rule, Rules, Someone, Verdict};
use std::sync::Arc;

/// InControl 模组。
pub static MOD: ModDef = ModDef { id: "incontrol", deps: &[], init };

/// 从规则目录读 7 个文件（没有目录就建好空文件），用 `Arc<Rules>` 订阅 7 个事件，优先级都是 `Normal`：
/// `breakevents` → 破坏方块，`placeevents` → 放置，`leftclicks` → 左键方块，`rightclicks` → 右键方块，
/// `effects` → 玩家每刻，`spawn` → 自然生成的生物生成，`loot` → 生物掉落。规则写错的打印出来。
pub fn init(r: &mut Registrar) {
    // 玩家效果规则的刻数（原模组 `ForgeEventHandlers.tickCounters`）：挂在世界上，不存档，总是注册（design.md D5）
    let counter = r.attachment("tick_counter", AttachmentType::builder(|| 0i32).build());
    let (rules, said) = rules::load(r.rules_dir());
    for m in said {
        eprintln!("InControl：{m}");
    }
    let rules = Arc::new(rules);
    // 没写规则的事件不订阅：没有处理器时事件总线直接跳过
    if !rules.breaks.is_empty() {
        let k = rules.clone();
        r.on::<BreakBlock>(Prio::Normal, move |ev, ctx| ev.cancel |= player_rule(&k.breaks, ev.pos, None, ev.actor, ctx));
    }
    if !rules.places.is_empty() {
        let k = rules.clone();
        r.on::<PlaceBlock>(Prio::Normal, move |ev, ctx| ev.cancel |= player_rule(&k.places, ev.pos, Some(ev.state), ev.actor, ctx));
    }
    if !rules.left.is_empty() {
        let k = rules.clone();
        r.on::<LeftClickBlock>(Prio::Normal, move |ev, ctx| ev.cancel |= player_rule(&k.left, ev.pos, None, ev.actor, ctx));
    }
    if !rules.right.is_empty() {
        let k = rules.clone();
        r.on::<UseItemOn>(Prio::Normal, move |ev, ctx| ev.cancel |= player_rule(&k.right, ev.pos, None, ev.actor, ctx));
    }
    if !rules.effects.is_empty() {
        let k = rules.clone();
        r.on::<PlayerTick>(Prio::Normal, move |ev, ctx| effects(&k, counter, ev.actor, ctx));
    }
    if !rules.spawn.is_empty() {
        let k = rules.clone();
        r.on::<MobSpawn>(Prio::Normal, move |ev, ctx| spawn(&k.spawn, ev, ctx));
    }
    if !rules.loot.is_empty() {
        let k = rules;
        r.on::<MobDrops>(Prio::Normal, move |ev, ctx| loot(&k.loot, ev, ctx));
    }
}

fn someone(w: Who) -> Someone {
    (w.pos, w.held, w.off, w.worn)
}

/// 破坏、放置、左键、右键：第一条对上的规则；动作不论允许拒绝都做。返回要不要取消。
fn player_rule(list: &List, pos: IVec3, placing: Option<modapi::BlockId>, actor: &Actor, ctx: &mut Ctx) -> bool {
    let mut a = Ask { pos, spot: pos, mob: None, player: Some(someone(actor.who())), placing: placing.map(|id| (pos, id)), ctx };
    let Some(r) = list.iter().find(|r| r.matches(&mut a)) else { return false };
    rules::commands(&r.acts, pos, ctx);
    r.result == Verdict::Deny
}

/// effects.json（`ForgeEventHandlers.onPlayerTick`）：刻数加 1 写回，只看间隔能整除刻数的规则，第一条对上的做。
/// 死着、睡着照常看（design.md D5）。
fn effects(k: &Rules, counter: AttachKey<i32>, actor: &Actor, ctx: &mut Ctx) {
    let n = ctx.data(Holder::Level, counter).wrapping_add(1);
    ctx.cmd(Cmd::set_data(Holder::Level, counter, n));
    // Java int 的 %：负数取余的正负不影响是不是 0
    let due = |r: &&Rule| n as i64 % r.timeout as i64 == 0;
    if !k.effects.iter().any(|r| due(&r)) {
        return;
    }
    let pos = actor.player.pos.floor().as_ivec3();
    let mut a = Ask { pos, spot: pos, mob: None, player: Some(someone(actor.who())), placing: None, ctx };
    if let Some(r) = k.effects.iter().filter(due).find(|r| r.matches(&mut a)) {
        rules::commands(&r.acts, pos, ctx);
    }
}

/// spawn.json（只管自然生成）：对上的记下动作，deny 记下拒绝，没写 continue 就停。
fn spawn(list: &List, ev: &mut MobSpawn, ctx: &mut Ctx) {
    if ev.why != Why::Natural {
        return;
    }
    let at = ev.pos.floor().as_ivec3();
    let mut a = Ask { pos: at, spot: at - IVec3::Y, mob: Some((ev.kind.spec().name, ev.baby)), player: ev.near.map(someone), placing: None, ctx };
    let mut hits = Vec::new();
    let mut deny = false;
    for r in list {
        if r.matches(&mut a) {
            hits.push(r);
            deny |= r.result == Verdict::Deny;
            if !r.cont {
                break;
            }
        }
    }
    if deny {
        ev.cancel = true;
        return;
    }
    for r in hits {
        let [set, mul, add] = r.acts.health;
        ev.health = set.unwrap_or(ev.health) * mul.unwrap_or(1.0) + add.unwrap_or(0.0);
        if r.acts.keep {
            ev.keep = true;
        }
    }
}

/// loot.json：对上的规则全部做，一条一条：先去掉，再加上。
fn loot(list: &List, ev: &mut MobDrops, ctx: &mut Ctx) {
    let at = ev.pos.floor().as_ivec3();
    let player = if ev.by_player { ev.near.map(someone) } else { None };
    let mob = Some((ev.kind.spec().name, ev.baby));
    for r in list {
        let hit = r.matches(&mut Ask { pos: at, spot: at - IVec3::Y, mob, player, placing: None, ctx });
        if !hit {
            continue;
        }
        let acts = &r.acts;
        ev.drops.retain(|s| !(acts.remove_all || acts.remove.item(Some(s.name()))));
        for (n, lo, hi) in &acts.add {
            let span = (*hi - *lo) as f32 + 1.0;
            let k = *lo + ((ctx.random() * span) as u8).min(*hi - *lo);
            if k > 0
                && let Some(s) = Stack::named(n, k)
            {
                ev.drops.push(s);
            }
        }
    }
}
