//! 遗留：属于森罗厨房 / 森罗烧烤，迁食物模组时搬进 `mods/`；别照抄这种注册方式。
//!
//! 框架内的两个掉落事件处理器（design.md D11）：瞬间熔炼、草帽割草。`build` 在所有模组之前注册它们（模组位置 -1），
//! 优先级用 `First`，和改写前一样：别的处理器看到的是已经烧好、加好的列表。

use super::{BlockDrops, Ctx, Prio, Registrar};
use crate::item::Stack;
use crate::player::GameMode;
use crate::vitals::Effect;
use world::blocks::reg;

/// 注册瞬间熔炼和草帽两个处理器。
pub fn register(r: &mut Registrar) {
    // 合成一个处理器：每次掉落少一次间接调用；不是玩家挖的（爆炸、命令）第一行就返回
    r.on::<BlockDrops>(Prio::First, |ev, ctx| {
        if ev.actor.is_none() {
            return;
        }
        instant_smelting(ev, ctx);
        straw_hat(ev, ctx);
    });
}

/// 森罗厨房 InstantSmeltingEffect.onGetDrops：带瞬间熔炼（等级 a）挖矿，掉落里前 a+1 个能烧的换成熔炼结果。
fn instant_smelting(ev: &mut BlockDrops, _ctx: &mut Ctx) {
    let Some(amp) = ev.actor.and_then(|a| a.player.vitals.amp(Effect::InstantSmelting)) else { return };
    let name = reg().block(ev.state).name;
    if name.ends_with("_ore") || name == "ancient_debris" {
        ev.drops = smelted(std::mem::take(&mut ev.drops), amp.saturating_add(1));
    }
}

/// 前 n 个能烧的换成熔炼结果，换出来的排在前面，剩下的照掉。
fn smelted(mut list: Vec<Stack>, n: u8) -> Vec<Stack> {
    let mut left = n;
    let mut out = Vec::new();
    for s in &mut list {
        if left == 0 {
            break;
        }
        if let Some((r, _)) = crate::rules::rules().smelt(s.id) {
            let k = left.min(s.count);
            s.count -= k;
            left -= k;
            out.push(Stack::new(r, k));
        }
    }
    if out.is_empty() {
        return list;
    }
    out.extend(list.into_iter().filter(|s| s.count > 0));
    out
}

/// 森罗烧烤 CropDropHandler.onBlockBreak：戴草帽在生存模式割矮草，油菜籽、红薯、洋葱各 1/8 多掉一个（没有时运）。
fn straw_hat(ev: &mut BlockDrops, ctx: &mut Ctx) {
    let Some(a) = ev.actor else { return };
    let hat = a.armor[3].is_some_and(|s| matches!(s.name(), "straw_hat" | "straw_hat_flower"));
    if !hat || a.player.mode == GameMode::Creative || reg().block(ev.state).name != "short_grass" {
        return;
    }
    for n in ["canola_seeds", "sweet_potato", "grilling_onion"] {
        if ctx.random() < 0.125
            && let Some(s) = Stack::named(n, 1)
        {
            ev.drops.push(s);
        }
    }
}
