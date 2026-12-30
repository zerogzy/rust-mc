//! 摆在桌上的吃的：派（切、咬）、宴席（一份一份盛）、拿刀切蛋糕。

use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::{AIR, BlockCtx, BlockId, Cmd, DVec3, IVec3, InteractionResult, Stack, command::Text, reg, rules};

use crate::hand::*;
use crate::plants::bits;
use crate::table::{NS, TABLE, block_name, st};

type Did = InteractionResult;

/// 派切一块是什么。
pub fn slice(id: BlockId) -> Option<Stack> {
    st(&format!("{}_slice", block_name(id)?), 1)
}

fn bite(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let b = num(id, "bites");
    c.set(p, if b < 3 { set_num(id, "bites", b + 1) } else { AIR });
    bits(c.edits(), p, id, 0.3);
}

pub fn use_pie(c: &mut BlockCtx, p: IVec3, id: BlockId) -> Did {
    let Some(slice) = slice(id) else { return Did::Pass };
    if knife(held(c)) {
        bite(c, p, id);
        let f = vec(opposite(from_yaw(c.player_look().map_or(0.0, |l| l.0)))).as_dvec3();
        let e = c.edits();
        throw(e, p.as_dvec3() + DVec3::new(0.5, 0.3, 0.5), DVec3::new(f.x * 0.15, 0.05, f.z * 0.15), slice);
        sound(e, p, "farmersdelight:block.food.slice", 0.8, 0.8);
        return Did::Success;
    }
    if !c.eat(slice.clone()) {
        return Did::Pass;
    }
    // 端着整块咬的：效果自己加
    if let Some(it) = TABLE.items.iter().find(|i| slice.name().strip_prefix(NS) == Some(&i.name)) {
        for x in crate::items::affect(&it.effects, &mut || c.random_float()) {
            c.cmd(x);
        }
    }
    bite(c, p, id);
    sound(c.edits(), p, "entity.generic.eat", 0.8, 0.8);
    Did::Success
}

/// 一桌菜怎么盛。
pub struct Feast {
    /// 剩 n 份时盛出来的是什么。
    pub serving: fn(BlockId, u32) -> Option<Stack>,
    /// 盛完了盘子还在，再点一下收掉。
    pub leftovers: bool,
}

/// 饭团拼盘按剩几份换着给。
pub fn serving(id: BlockId, left: u32) -> Option<Stack> {
    let name = block_name(id)?;
    if name == "rice_roll_medley_block" {
        return st(["cod_roll", "salmon_roll", "kelp_roll_slice"][match left {
            0..=2 => 0,
            3..=5 => 1,
            _ => 2,
        }], 1);
    }
    st(name.strip_suffix("_block")?, 1)
}

/// FeastBlock.takeServing：拿着碗（份装食物的容器）盛一份；盛完了再点一下收掉盘子。
pub fn take_serving(c: &mut BlockCtx, p: IVec3, id: BlockId, f: &Feast) -> Did {
    let n = num(id, "servings");
    if n == 0 {
        sound(c.edits(), p, "block.wood.break", 0.8, 0.8);
        c.destroy_block(p, true);
        return Did::Success;
    }
    // 不用容器的（饭团）原模组写错了，盛不出来
    let Some(serving) = (f.serving)(id, n) else { return Did::Pass };
    let Some(want) = rules().remainder(serving.id) else { return Did::Pass };
    if held(c).is_none_or(|s| s.id != want.id) {
        c.cmd(Cmd::Overlay(Text::with("block.farmersdelight.feast.use_container", vec![Text::ItemName(want)])));
        return Did::Pass;
    }
    spend(c);
    c.give(serving);
    let s = set_num(id, "servings", n - 1);
    c.set(p, s);
    if n == 1 && !f.leftovers {
        c.destroy_block(p, true);
    }
    sound(c.edits(), p, "farmersdelight:block.food.take_portion", 1.0, 1.0);
    bits(c.edits(), p, id, 0.5);
    Did::Success
}

/// KnifeItem.onCakeInteraction：拿刀右键蛋糕切一块；插蜡烛的先变回切了一刀的蛋糕、蜡烛掉出来。返回切了没有。
pub fn cut_cake(e: &mut Edits, p: IVec3) -> bool {
    let id = e.get(p);
    let x = if tag(id, "farmersdelight:drops_cake_slice") {
        e.set(p, set_num(base_vanilla("cake"), "bites", 1));
        for s in e.drops(p, id, None) {
            e.pop(p, s);
        }
        0.0
    } else if reg().block(id).name == "cake" {
        let b = num(id, "bites");
        e.set(p, if b < 6 { set_num(id, "bites", b + 1) } else { AIR });
        b as f64 * 0.1
    } else {
        return false;
    };
    if let Some(s) = st("cake_slice", 1) {
        throw(e, p.as_dvec3() + DVec3::new(x, 0.2, 0.5), DVec3::new(-0.05, 0.0, 0.0), s);
    }
    sound(e, p, "farmersdelight:block.food.slice", 0.8, 0.8);
    true
}
