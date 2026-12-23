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
pub fn apply(cmds: Vec<Cmd>, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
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

/// 玩家每刻事件：活着、没在睡觉（`p.vitals.asleep`）时触发一次，交出的命令当场执行。`n` 是游戏刻。
pub fn player_tick(n: u64, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
    if !lv.hooks.has::<sim::hooks::PlayerTick>() || !p.alive() || p.vitals.asleep {
        return;
    }
    let cmds = {
        let who = actor(p, inv);
        let mut ev = sim::hooks::PlayerTick { actor: &who, tick: n };
        lv.fire::<sim::hooks::PlayerTick>(&Sight(&*w), &mut ev)
    };
    apply(cmds, p, inv, w, lv, note);
}

