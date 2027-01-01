//! 转化便当袋（TransmutationLunchBagItem）：24 格，只装能吃的和药水；在格子上右键装进、拿出，对着果篮整袋倒，按住右键一直吃到饱。

use modapi::{BlockCtx, Cmd, FinishUse, IVec3, InteractionResult, ItemUse, Slot, Stack, StackClick};

use crate::blocks::{K, kind};
use crate::hand::*;
use crate::shelf::{BASKET, fill};

pub const SLOTS: usize = 24;

pub fn items(s: &Stack) -> Vec<Slot> {
    unpack(s, SLOTS)
}

/// 有 `FOOD` 组件的：茶、奶茶、便当袋自己这种营养是 0 的不算。
fn food(s: &Stack) -> bool {
    modapi::food(s.name()).is_some_and(|f| f.nutrition > 0)
}

/// 装得进去的：能吃的、带药水成分的，还得能放进容器。
pub fn can_add(s: &Stack) -> bool {
    fits(s) && (food(s) || matches!(s.name(), "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow"))
}

/// 往袋子里塞，返回塞进去几个。
pub fn add(items: &mut [Slot], s: Stack) -> u8 {
    if can_add(&s) { s.count - fill(items, s) } else { 0 }
}

/// 第一格不空的整组拿出来（`removeOne`）。
pub fn take(items: &mut [Slot]) -> Slot {
    items.iter_mut().find_map(Option::take)
}

/// 袋子里有没有能吃、能喝的（`canConsume`）。
pub fn edible(s: &Stack) -> bool {
    items(s).iter().flatten().any(|s| food(s) || s.name() == "potion")
}

/// 吃到饱：能吃的一格一格吃到饥饿值满，药水全喝掉，容器还给人。
pub fn eat(f: &mut FinishUse) -> Slot {
    let bag = f.stack()?;
    let mut inside = items(&bag);
    for x in &mut inside {
        while let Some(s) = x.clone() {
            if !(food(&s) && f.food_level() < 20 || s.name() == "potion") {
                break;
            }
            *x = s.with(s.count - 1);
            if let Some(left) = f.finish_other(s).filter(|_| !f.creative()) {
                f.cmd(Cmd::Give(left));
            }
        }
    }
    Some(pack(bag, &inside))
}

/// 袋子在鼠标上，右键点格子：空格倒出第一组，有能装的就装进来。
pub fn on_other(c: &mut StackClick) -> bool {
    if c.me.count != 1 {
        return false;
    }
    let mut inside = items(&c.me);
    match c.other.clone() {
        None => {
            c.sound = Some(("item.bundle.remove_one", 0.8));
            if let Some(s) = take(&mut inside) {
                let n = s.count.min((c.room)(&s));
                c.other = s.with(n);
                if let Some(rest) = s.with(s.count - n) {
                    fill(&mut inside, rest);
                }
            }
        }
        Some(s) => {
            let n = add(&mut inside, s.clone());
            if n > 0 {
                c.other = s.with(s.count - n);
                c.sound = Some(("item.bundle.insert", 0.8));
            }
        }
    }
    c.me = pack(c.me.clone(), &inside);
    true
}

/// 袋子在格子里，拿着东西右键点它：装进去；空着手拿出第一组。
pub fn on_me(c: &mut StackClick) -> bool {
    if c.me.count != 1 {
        return false;
    }
    let mut inside = items(&c.me);
    match c.other.clone() {
        None => {
            c.other = take(&mut inside);
            if c.other.is_some() {
                c.sound = Some(("item.bundle.remove_one", 0.8));
            }
        }
        Some(s) => {
            let n = add(&mut inside, s.clone());
            if n > 0 {
                c.other = s.with(s.count - n);
                c.sound = Some(("item.bundle.insert", 0.8));
            }
        }
    }
    c.me = pack(c.me.clone(), &inside);
    true
}

/// 对着果篮：袋子有东西、果篮空着就倒进果篮，不然把果篮里能吃的装进袋子。
pub fn use_on_basket(c: &mut BlockCtx, u: &mut ItemUse, p: IVec3) -> InteractionResult {
    let Some(bag) = u.stack().filter(|_| kind(c.get(p)) == K::Fruit) else { return InteractionResult::Pass };
    let mut inside = items(&bag);
    let basket = &mut be(c, p).items[..BASKET];
    let name = if packed(&bag) && basket.iter().all(Option::is_none) {
        for x in inside.iter_mut() {
            *x = x.clone().and_then(|s| s.clone().with(fill(basket, s)));
        }
        "item.bundle.remove_one"
    } else {
        for x in basket.iter_mut() {
            *x = x.clone().and_then(|s| s.clone().with(s.count - add(&mut inside, s)));
        }
        "item.bundle.drop_contents"
    };
    u.set_stack(Some(pack(bag, &inside)));
    let pitch = 0.8 + c.random_float() * 0.4;
    sound(c, u.player().pos.floor().as_ivec3(), name, 0.8, pitch);
    InteractionResult::Success
}
