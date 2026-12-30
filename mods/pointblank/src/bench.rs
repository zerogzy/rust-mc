//! 枪的工作台、打印机：界面发来的动作由服务端查了再做。

use modapi::building::sim::level::Event;
use modapi::{BlockId, DVec3, EditCx, IVec3, PlayerItems, Slot, Stack, reg, rules};

use super::act::{add, take};
use super::data::{data, def, short};
use super::stack::{self, Build};

/// 能不能放上工作台改。
pub fn stands(s: &Stack) -> bool {
    def(s.id).is_some_and(|d| d.gun.is_some() || d.part.is_some()) && stack::build(s).hosts()
}

/// 把东西变成配件的样子再变回来。
pub fn item_of(b: &Build) -> Stack {
    let mut s = Stack::new(b.id, 1);
    stack::put(&mut s, b);
    s
}

pub fn find<'a>(b: &'a Build, path: &str) -> Option<&'a Build> {
    path.split('/').filter(|n| !n.is_empty()).try_fold(b, |b, n| b.parts.iter().find(|p| p.name() == n))
}

pub fn category(id: BlockId) -> Option<&'static str> {
    Some(&def(id)?.part.as_ref()?.category)
}

/// 材料写的名字是不是这件东西。
pub fn matches(need: &str, s: &Stack) -> bool {
    match need.strip_prefix('#') {
        Some("forge:ingots/copper") => s.name() == "copper_ingot",
        Some(t) => rules().tag(t).contains(&s.id),
        None => s.name() == need || short(s.name()) == Some(need),
    }
}

/// 材料够不够。
pub fn enough(items: &PlayerItems, need: &(String, u32)) -> bool {
    items.slots[..36].iter().flatten().filter(|s| matches(&need.0, s)).map(|s| s.count as u32).sum::<u32>() >= need.1
}

/// 这件东西上现在能不能再装一个 `id`：装得上，而且同类的还没装。
pub fn takes(host: &Build, id: BlockId) -> bool {
    def(id).is_some_and(|d| host.fits(d)) && !host.parts.iter().any(|p| category(p.id) == category(id))
}

fn push(held: &mut Stack, path: &str, s: &Stack) {
    let b = (*stack::build(s)).clone();
    stack::change(held, |g| {
        if let Some(h) = g.at_mut(path) {
            h.parts.push(b);
        }
    });
}

/// 点了一格配件，`at` = 那格里现在装着哪一类：空手是拆下来（`shift` 直接进背包），手上有东西是装上去，或者和装着的对换。
pub fn part(inv: &mut PlayerItems, path: &str, at: Option<&str>, shift: bool) {
    let Some(mut held) = inv.selected_stack().filter(stands) else { return };
    let root = stack::build(&held);
    let Some(host) = find(&root, path) else { return };
    let old = at.and_then(|k| host.parts.iter().find(|p| category(p.id) == Some(k))).map(item_of);
    if at.is_some() != old.is_some() {
        return;
    }
    match inv.carried.clone() {
        None if old.is_none() => return,
        Some(s) if !takes(host, s.id) || old.is_some() && s.count > 1 => return,
        _ => {}
    }
    if old.is_some() {
        stack::change(&mut held, |g| {
            if let Some(h) = g.at_mut(path) {
                h.parts.retain(|p| category(p.id) != at);
            }
        });
    }
    let bare = inv.carried.is_none();
    inv.carried = match inv.carried.clone() {
        Some(s) => {
            push(&mut held, path, &s);
            s.with(s.count - 1).or(old.clone())
        }
        None => old.clone(),
    };
    inv.slots[inv.selected] = Some(held);
    if shift && bare && let Some(s) = old {
        inv.carried = None;
        let left = add(inv, s.clone());
        inv.carried = s.with(left);
    }
}

/// Shift 点背包里的配件：直接装到 `path` 那件东西上。
pub fn part_quick(inv: &mut PlayerItems, from: usize, path: &str) {
    let Some(mut held) = inv.selected_stack().filter(stands) else { return };
    let Some(s) = inv.slots[..36].get(from).cloned().flatten().filter(|_| from != inv.selected) else { return };
    if find(&stack::build(&held), path).is_some_and(|h| takes(h, s.id)) {
        push(&mut held, path, &s);
        inv.slots[inv.selected] = Some(held);
        take(&mut inv.slots[from], 1);
    }
}

/// 点背包的一格（`AbstractContainerMenu.doClick` 的 PICKUP、SWAP）。
pub fn click(inv: &mut PlayerItems, slot: usize, right: bool, swap: Option<usize>) {
    if slot >= 36 {
        return;
    }
    if let Some(k) = swap {
        if k < 9 || k == PlayerItems::OFFHAND && super::act::off_ok(inv.slots[slot].clone()) {
            inv.slots.swap(slot, k);
        }
        return;
    }
    let (here, held) = (&mut inv.slots[slot], &mut inv.carried);
    match (here.clone(), held.clone()) {
        (None, None) => {}
        (Some(s), None) => *held = take(here, if right { s.count.div_ceil(2) } else { s.count }),
        (old, Some(c)) if old.clone().is_none_or(|s| s.same(&c)) => {
            let have = old.map_or(0, |s| s.count);
            let n = c.max().saturating_sub(have).min(if right { 1 } else { c.count });
            if n > 0 {
                *here = c.with(have + n);
                *held = c.with(c.count - n);
            }
        }
        _ => std::mem::swap::<Slot>(here, held),
    }
}

/// 打印机做好一样：扣材料，给成品，放不下的掉在打印机上面。按住多久由本地算。
pub fn print(cx: &mut EditCx, pos: IVec3, recipe: usize) {
    let Some(p) = data().prints.get(recipe) else { return };
    let there = cx.edits.loaded_at(pos) && reg().block(cx.edits.get(pos)).name == super::items::PRINTER;
    if !there || !p.need.iter().all(|n| enough(cx.items, n)) {
        return;
    }
    for (n, c) in &p.need {
        let mut left = *c;
        for s in &mut cx.items.slots[..36] {
            if left > 0 && s.clone().is_some_and(|s| matches(n, &s)) {
                left -= take(s, left.min(255) as u8).map_or(0, |s| s.count as u32);
            }
        }
    }
    let mut left = p.count;
    while left > 0 {
        let one = Stack::new(p.id, left.min(Stack::new(p.id, 1).max() as u32) as u8);
        left -= one.count as u32;
        let over = add(cx.items, one.clone());
        if let Some(stack) = one.with(over) {
            cx.edits.lv.events.push(Event::Throw { pos: pos.as_dvec3() + DVec3::new(0.5, 1.25, 0.5), vel: DVec3::ZERO, stack });
        }
    }
}
