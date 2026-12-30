//! 物品：熟肥、镰刀、瓶子和没装满的桶、吃的，加上提示框里的说明；潜行右键把鸡蛋、桶放到地上。
// 照抄 Farmers Dislikes（农夫琐事2）item/{SickleItem,MatureCompostItem,PartialBucketItem}.java、event/ItemPlacementEvents.java

use crate::util::*;
use crate::{blocks, bucket, crops, tips};
use modapi::{BlockCtx, BlockId, Cmd, CreativeTab, FinishUse, FoodProps, GRAY, Hit, HoverText, InteractionResult, ItemBehaviour, ItemProps, ItemUse, Prio, Registrar, Slot, Stack, UseItemFinish, UseItemOn};

/// 只有几行说明的。
pub struct Hint(pub &'static [&'static str]);

pub fn lines(t: &mut HoverText, keys: &[&str]) {
    for k in keys {
        t.translatable(&format!("farmers_dislikes.tip.{k}"), GRAY);
    }
}

impl ItemBehaviour for Hint {
    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        lines(t, self.0);
    }
}

/// 熟肥。
struct Compost;

impl ItemBehaviour for Compost {
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        let Some(full) = crops::compost_field(c, hit.pos) else { return InteractionResult::Pass };
        if full {
            u.cmd(tips::say("farmers_dislikes.msg.crop_final_stage_natural", &[]));
        }
        u.consume(1);
        InteractionResult::Success
    }

    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        lines(t, &["mature_compost"]);
    }
}

/// 镰刀，割边长几格的一片。
struct Sickle(i32);

impl ItemBehaviour for Sickle {
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        if crops::reap(c, u, hit.pos, self.0) { InteractionResult::Success } else { InteractionResult::Pass }
    }

    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        let n = self.0.to_string();
        t.translatable_args("farmers_dislikes.tip.sickle.range", &[&n, &n], GRAY);
        lines(t, &["sickle.inventory"]);
    }
}

/// 奶瓶、没装满的奶桶：喝一份恢复 1 点饥饿值，清掉效果。
struct Milk;

/// 桶的说明；瓶子不是桶，是 None。
fn bucket_lines(s: &Stack, t: &mut HoverText) -> Option<()> {
    let (what, n) = bucket::contents(s.name())?;
    if n == 1 || n == 2 {
        t.translatable_args(&format!("farmers_dislikes.tip.partial_{what}_bucket"), &[&n.to_string(), "3"], GRAY);
    }
    lines(t, &["placed_bucket"]);
    Some(())
}

impl ItemBehaviour for Milk {
    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        f.consume();
        f.cmd(Cmd::RemoveAllEffects);
        f.stack()
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        if bucket_lines(s, t).is_none() {
            lines(t, &["milk_bottle"]);
        }
    }
}

/// 没装满的水桶。
struct Water;

impl ItemBehaviour for Water {
    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        bucket_lines(s, t);
    }
}

/// 几层镰刀：名字、耐久、割多大一块。
const SICKLES: [(&str, u16, i32); 6] = [("wooden", 59, 2), ("stone", 131, 3), ("copper", 190, 3), ("iron", 250, 3), ("golden", 32, 4), ("diamond", 1561, 4)];

pub fn register(r: &mut Registrar, all: &mut Vec<BlockId>) {
    let food = |n, m| ItemProps::of().food(FoodProps::of(n, m));
    let sip = |n, m| ItemProps::of().food(FoodProps { can_always_eat: true, ..FoodProps::of(n, m) }).drink();

    all.push(r.item_with("mature_compost", ItemProps::of(), Compost).item);
    all.push(r.item("truffle", food(3, 0.6)).item);
    all.push(r.item("fried_egg", food(4, 0.4)).item);
    all.push(r.item_with("milk_bottle", sip(1, 0.2).stacks_to(16).using_converts_to("minecraft:glass_bottle"), Milk).item);
    all.push(r.item("water_bottle", sip(0, 0.0).stacks_to(16).using_converts_to("minecraft:glass_bottle")).item);
    all.push(r.item("sugar_syrup", ItemProps::of().stacks_to(16)).item);
    // 没装满的桶要靠挤奶、分装才有，不进物品页
    r.item_with("partial_milk_bucket_1", sip(1, 0.2).stacks_to(1).using_converts_to("minecraft:bucket"), Milk);
    r.item_with("partial_milk_bucket_2", sip(1, 0.2).stacks_to(1).using_converts_to("farmers_dislikes:partial_milk_bucket_1"), Milk);
    r.item_with("partial_water_bucket_1", ItemProps::of().stacks_to(1), Water);
    r.item_with("partial_water_bucket_2", ItemProps::of().stacks_to(1), Water);
    for (n, wear, size) in SICKLES {
        // `SickleItem` 是 `SwordItem`
        all.push(r.item_with(&format!("{n}_sickle"), ItemProps::of().durability(wear).damage_per_block(2).damage_per_attack(1), Sickle(size)).item);
    }

    // 原版的奶桶也分三份喝：头一份喝完剩两份
    r.on::<UseItemFinish>(Prio::Normal, |ev, ctx| {
        if ev.item.name() != "milk_bucket" {
            return;
        }
        ctx.cmd(Cmd::Eat { food: 1, saturation: 0.2 });
        if !ev.actor.creative() {
            ev.result_stack = one("farmers_dislikes:partial_milk_bucket_2");
        }
    });

    // 潜行右键：鸡蛋、桶放到地上
    r.on::<UseItemOn>(Prio::Late, |ev, ctx| {
        let Some(s) = ev.actor.held.clone().filter(|_| ev.actor.player.crouching && !ev.cancel) else { return };
        let face = (0..6).find(|&d| vec(d) == ev.face).unwrap_or(UP);
        let (name, pos) = (s.name(), ev.pos);
        if blocks::set_down(&|q| ctx.block(q), name, pos, face).is_none() {
            return;
        }
        ev.cancel = true;
        let creative = ev.actor.creative();
        ctx.cmd(Cmd::edit(move |cx| {
            let k = cx.items.selected;
            let Some(s) = cx.items.slots[k].clone().filter(|s| s.name() == name) else { return };
            let mut c = cx.level();
            let Some((at, id, sound, [volume, pitch])) = blocks::set_down(&|q| c.get(q), name, pos, face) else { return };
            c.set(at, id);
            c.sound_at(at.as_dvec3() + 0.5, sound, volume, pitch);
            if !creative {
                cx.items.slots[k] = s.with(s.count - 1);
            }
        }));
        ctx.cmd(Cmd::Swing { offhand: false });
    });
}

/// 自己的物品页：`all` 是按登记顺序的物品，头一个当图标。
pub fn tab(r: &mut Registrar, all: Vec<BlockId>) {
    let icon = all.first().copied().unwrap_or(modapi::AIR);
    r.creative_tab("farmers_dislikes", CreativeTab { title: "itemGroup.farmers_dislikes".into(), icon, items: all });
}
