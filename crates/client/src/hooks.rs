//! 模组事件在 client 这边的事：启动时建事件总线，触发 client 里的几个事件（左键、右键、使用物品、玩家每刻），
//! 执行交给玩家的命令（给物品、扣血、着火、药水、提示）。事件和命令的定义在 `sim::hooks`。

use crate::interact::{EditWorld, Sight};
use crate::inventory::Inventory;
use sim::hooks::{Actor, Cancel, Cmd, Event, Hooks};
use sim::level::{Event as Ev, Level};
use sim::player::Player;
use std::path::Path;
use std::sync::{Arc, OnceLock};

static HOOKS: OnceLock<Arc<Hooks>> = OnceLock::new();

/// 启动时最先调一次（`modlist::start`）：用 `modlist::ALL`（给了 `only` 就只装其中这些 id，命令行 `--mods`）和规则目录
/// 建事件总线和注册表，装上注册表（冻结）。模组列表有错、`only` 里有不认识的 id、或者之前有代码碰过注册表时返回出错信息。
///
/// 在这之前先扫 `run/mods/` 的模组 jar（design.md D9）：不在选中的模组里的 jar 拿掉并写警告，装进全局（建注册表时合并
/// jar 里的标签要用）；建好以后对声明了要从 jar 读资源的模组检查 jar 在不在、版本对不对（只写警告）。同一个模组两个 jar
/// 时返回错误。
pub fn load(rules: &Path, only: Option<&[&str]>) -> Result<(), String> {
    let ids: Vec<&str> = modlist::selected(only)?.iter().map(|m| m.id).collect();
    let mut jars = modjar::Jars::scan(&crate::paths::mods())?;
    jars.check(&ids, &[]);
    modjar::install(jars)?;
    let hooks = modlist::start(only, &sim::hooks::Env { rules_dir: rules.to_path_buf() })?;
    modjar::get().warn_wanted(hooks.jar_resources());
    // 只在启动时调一次；再调（不会发生）就留着第一次的
    let _ = HOOKS.set(Arc::new(hooks));
    Ok(())
}

/// 建好的事件总线；没调过 `load`（测试、工具）时是空的。进世界时交给 `Level` 和 `Mobs`。
pub fn shared() -> Arc<Hooks> {
    HOOKS.get().cloned().unwrap_or_else(Hooks::shared_empty)
}

/// 事件里的玩家：主手、副手、四格盔甲从物品栏拿。
pub fn actor<'a>(p: &'a Player, inv: &Inventory) -> Actor<'a> {
    Actor { player: p, held: inv.selected_stack(), offhand: inv.offhand, armor: inv.armor }
}

/// 在 client 触发一个事件（第 1 层）。交出的命令放进 `lv.events`（`Event::Cmd`），这一刻里由 `drain` 执行。
/// 返回事件是不是被取消了。
pub fn fire<E: Event>(lv: &mut Level, w: &impl EditWorld, ev: &mut E::Of<'_>) -> bool {
    if !lv.hooks.has::<E>() {
        return false;
    }
    let cmds = lv.fire::<E>(&Sight(w), ev);
    lv.events.extend(cmds.into_iter().map(Ev::Cmd));
    ev.cancelled()
}

/// 按顺序执行命令：方块命令（换方块、拆方块、扔物品）交给 `Edits::run`，玩家命令改玩家、物品栏和快捷栏上方的提示。
/// 给的物品放不下的掉在玩家脚下；扣血按魔法伤害；着火取较长的；药水是（效果，刻，等级）。
/// 玩家死着时命令照常执行在他身上；执行任何命令之前、每条扣血之后先 [`settle_death`]，命令看到的是已经掉空的物品栏
/// （vanilla-parity design.md D3）。
pub fn apply(cmds: Vec<Cmd>, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
    settle_death(p, inv, lv);
    let mut blocks = Vec::new();
    for c in cmds {
        if !c.for_player() {
            blocks.push(c);
            continue;
        }
        // 方块命令和玩家命令按交出的顺序：先把攒着的方块命令做掉
        if !blocks.is_empty() {
            let list = std::mem::take(&mut blocks);
            crate::interact::edit(w, lv, |e| e.run(list));
        }
        match c {
            Cmd::Give(s) => {
                let left = inv.add(s, false);
                if let Some(s) = s.with(left) {
                    lv.events.push(Ev::Pop { pos: p.pos.floor().as_ivec3(), stack: s });
                }
            }
            Cmd::Damage(d) if d > 0.0 => {
                p.hurt(sim::vitals::Cause::Magic, d);
                settle_death(p, inv, lv);
            }
            Cmd::Fire(secs) if secs > 0 => p.vitals.fire = p.vitals.fire.max(secs.saturating_mul(20)),
            Cmd::Potion(e, ticks, amp) => p.affect(e, ticks, amp),
            Cmd::Message(m) => *note = Some(m),
            Cmd::SetData { holder: sim::hooks::Holder::Player, key, value } => {
                p.attachments.set_any(key, &*value.0);
            }
            _ => {}
        }
    }
    if !blocks.is_empty() {
        crate::interact::edit(w, lv, |e| e.run(blocks));
    }
}

/// 玩家已经死了、物品栏还没掉过时，把物品栏每一格（主栏、盔甲、副手、鼠标上拿着的、合成格、饰品格）取出来，
/// 每一叠交一个 `Event::Scatter` 掉出去，并记下"掉过了"（照 26.3 `ServerPlayer.die` 当场 `dropAllDeathLoot`，
/// openspec 变更 vanilla-parity 的 design.md D3）。活着或已经掉过时什么也不做。旁观者不掉（`die` 里 `!isSpectator()`）。
pub fn settle_death(p: &Player, inv: &mut Inventory, lv: &mut Level) {
    if p.alive() || inv.death_dropped {
        return;
    }
    inv.death_dropped = true;
    if p.mode == sim::player::GameMode::Spectator {
        return;
    }
    let pos = p.pos + glam::DVec3::new(0.0, p.eye_height_target() as f64 - 0.3, 0.0);
    // 顺序照 `Inventory.dropAll`：主栏，再按 `EquipmentSlot` 副手、盔甲（脚到头）；原版不在这里掉的排在最后
    let all = inv.items.iter_mut().chain([&mut inv.offhand]).chain(&mut inv.armor).chain([&mut inv.carried]).chain(&mut inv.craft).chain(&mut inv.curios.slots);
    for stack in all.filter_map(Option::take) {
        lv.events.push(Ev::Scatter { pos, stack });
    }
}

/// 把 `lv.events` 里的命令取出来执行，别的事件留着、顺序不变。
pub fn drain(p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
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
pub fn player_tick(n: u64, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
    if !lv.hooks.has::<sim::hooks::PlayerTick>() {
        return;
    }
    let cmds = {
        let who = actor(p, inv);
        let mut ev = sim::hooks::PlayerTick { actor: &who, tick: n };
        lv.fire::<sim::hooks::PlayerTick>(&Sight(&*w), &mut ev)
    };
    apply(cmds, p, inv, w, lv, note);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::player::GameMode;

    fn diamonds(n: u8) -> crate::inventory::Stack {
        crate::inventory::Stack::named("diamond", n).unwrap()
    }

    fn scattered(lv: &Level) -> u32 {
        lv.events.iter().filter_map(|e| if let Ev::Scatter { stack, .. } = e { Some(stack.count as u32) } else { None }).sum()
    }

    /// 活着时不掉；死了掉一次，之后再调不再掉（vanilla-parity design.md D3）。
    #[test]
    fn settle_death_once() {
        let mut p = Player::new(glam::DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let mut inv = Inventory::default();
        let mut lv = Level::new(1);
        inv.items[3] = Some(diamonds(3));
        inv.armor[0] = Some(diamonds(1));
        inv.curios.slots[0] = Some(diamonds(2));
        settle_death(&p, &mut inv, &mut lv);
        assert_eq!(scattered(&lv), 0, "活着不掉");
        p.hurt(sim::vitals::Cause::Magic, f32::MAX);
        assert!(!p.alive());
        settle_death(&p, &mut inv, &mut lv);
        assert_eq!(scattered(&lv), 6, "主栏、盔甲、饰品格都掉");
        assert!(inv.death_dropped && inv.items[3].is_none() && inv.armor[0].is_none() && inv.curios.slots[0].is_none());
        // 死着时又给了东西：不再掉（重生时清掉）
        inv.items[0] = Some(diamonds(1));
        settle_death(&p, &mut inv, &mut lv);
        assert_eq!(scattered(&lv), 6);
        assert!(inv.items[0].is_some());
        // 起点是死的那一刻眼睛下 0.3
        let Some(Ev::Scatter { pos, .. }) = lv.events.first() else { panic!("应有 Scatter") };
        assert!((pos.y - (64.0 + p.eye_height_target() as f64 - 0.3)).abs() < 1e-9, "{pos}");
    }

    /// 旁观者死了也不掉（26.3 `ServerPlayer.die`：`!isSpectator()` 才 `dropAllDeathLoot`）。
    #[test]
    fn spectator_keeps_inventory() {
        let mut p = Player::new(glam::DVec3::ZERO, GameMode::Survival);
        p.hurt(sim::vitals::Cause::Magic, f32::MAX);
        p.mode = GameMode::Spectator;
        let mut inv = Inventory::default();
        inv.items[0] = Some(diamonds(1));
        let mut lv = Level::new(1);
        settle_death(&p, &mut inv, &mut lv);
        assert_eq!(scattered(&lv), 0);
        assert!(inv.items[0].is_some());
    }

    /// 掉出去的顺序：主栏、副手、盔甲（脚到头），再鼠标上、合成格、饰品格（vanilla-parity design.md D3）。
    #[test]
    fn settle_death_order() {
        let mut p = Player::new(glam::DVec3::ZERO, GameMode::Survival);
        p.hurt(sim::vitals::Cause::Magic, f32::MAX);
        let mut inv = Inventory::default();
        inv.curios.slots[0] = Some(diamonds(9));
        inv.craft[0] = Some(diamonds(8));
        inv.carried = Some(diamonds(7));
        inv.armor[3] = Some(diamonds(6));
        inv.armor[0] = Some(diamonds(5));
        inv.offhand = Some(diamonds(4));
        inv.items[35] = Some(diamonds(3));
        inv.items[0] = Some(diamonds(2));
        let mut lv = Level::new(1);
        settle_death(&p, &mut inv, &mut lv);
        let order: Vec<u8> = lv.events.iter().filter_map(|e| if let Ev::Scatter { stack, .. } = e { Some(stack.count) } else { None }).collect();
        assert_eq!(order, [2, 3, 4, 5, 6, 7, 8, 9]);
    }

    /// 死的时候是旁观者：重生后物品栏和选中格整份留着（26.3 `restoreFrom` 在旁观者时 `transferInventoryXpAndScore`）。
    #[test]
    fn spectator_respawn_keeps_inventory() {
        let mut c = crate::camera::Controller::new(glam::DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.inv.selected = 4;
        c.inv.items[2] = Some(diamonds(1));
        c.inv.armor[1] = Some(diamonds(1));
        c.player.hurt(sim::vitals::Cause::Magic, f32::MAX);
        c.player.mode = GameMode::Spectator;
        settle_death(&c.player, &mut c.inv, &mut c.lv);
        c.respawn();
        assert!(c.inv.items[2].is_some() && c.inv.armor[1].is_some());
        assert_eq!(c.inv.selected, 4);
        assert!(!c.inv.death_dropped);
    }

    /// 重生：物品栏每一格清空，"掉过了"清掉，选中的格子回到 0（新玩家是新的物品栏；design D3 原来写"不动"，按源码对照改正）。
    #[test]
    fn respawn_clears_inventory() {
        let mut c = crate::camera::Controller::new(glam::DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.inv.selected = 4;
        c.player.hurt(sim::vitals::Cause::Magic, f32::MAX);
        settle_death(&c.player, &mut c.inv, &mut c.lv);
        c.inv.items[2] = Some(diamonds(1));
        c.inv.offhand = Some(diamonds(1));
        c.inv.carried = Some(diamonds(1));
        c.inv.craft[1] = Some(diamonds(1));
        c.respawn();
        let inv = &c.inv;
        assert!(inv.items.iter().chain(&inv.armor).chain([&inv.offhand, &inv.carried]).chain(&inv.craft).chain(&inv.curios.slots).all(Option::is_none));
        assert!(!inv.death_dropped);
        assert_eq!(inv.selected, 0);
    }
}
