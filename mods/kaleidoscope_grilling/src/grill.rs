//! 烤架（GrillBlock、GrillBlockEntity、GrillAutomationApi）。
//! 方块实体：items 3 串；data[0] = 阶段（0 放串、1 刷了油在翻、2 翻好了、3 烤糊了）| 撒了调料 << 4 | 翻了几次 << 8；时间、油、调料在 [`Kit`](crate::kit::Kit) 里。

use kaleidoscope_cookery::hand::*;
use kaleidoscope_cookery::stove::{oil_of, oil_pot};
use modapi::{BlockCtx, BlockId, IVec3, InteractionResult, Slot, Stack};

use crate::kit::{kit, msg, n as num_text, voice};
use crate::rec::{Rec, edit, heat_ticks, put, rec};
use crate::skewer::{cooked_of, grillable, make, own};
use crate::spice;

/// 翻好、撒好以后多久没拿走就糊；糊了多久变木炭。
const FINISHED: u16 = 800;
const BURNT: u16 = 400;
pub const FLIPS: u16 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grill {
    pub phase: u16,
    pub seasoned: bool,
    pub flips: u16,
}

impl Grill {
    pub fn of(d: u16) -> Self {
        Self { phase: d & 15, seasoned: d >> 4 & 1 != 0, flips: d >> 8 }
    }

    pub fn bits(&self) -> u16 {
        self.phase | (self.seasoned as u16) << 4 | self.flips << 8
    }
}

fn grill(c: &mut BlockCtx, p: IVec3) -> Grill {
    Grill::of(be(c, p).data[0])
}

fn set_grill(c: &mut BlockCtx, p: IVec3, g: Grill) {
    be(c, p).data[0] = g.bits();
}

/// 翻面的冷却留着（原模组也不清）。
fn reset(c: &mut BlockCtx, p: IVec3) {
    be(c, p).data = [0; 4];
    let k = kit(c, p);
    (k.timer, k.heat, k.season) = (0, 0, Vec::new());
}

fn count(items: &[Slot]) -> usize {
    items.iter().flatten().count()
}

/// GrillBlockEntity.tick：点着、有串时计时。
pub fn tick(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    let k = kit(c, p);
    k.cool = k.cool.saturating_sub(1);
    if !on(id, "lit") || count(&be(c, p).items) == 0 {
        return;
    }
    let k = kit(c, p);
    k.timer += 1;
    let t = k.timer;
    let mut g = grill(c, p);
    if g.phase <= 2 && t >= FINISHED {
        g.phase = 3;
        kit(c, p).timer = 0;
        set_grill(c, p, g);
    } else if g.phase == 3 && t >= BURNT {
        let n = 1 + c.random(2) as u8;
        c.drop(p, Stack::named("charcoal", n).expect("原版有木炭"));
        be(c, p).items.fill(None);
        reset(c, p);
    }
}

/// FailedSkewerData.create：记着是哪种生串烤坏的，样子跟着变。
fn failed(what: &str, input: &Stack) -> Stack {
    let from = if own(input) == "secret_skewer" { "custom" } else { input.name() };
    put(make(what, 1), &Rec { failed: from.to_string(), ..Rec::default() })
}

/// GrillBlockEntity.cookedOutput：一串烤出来是什么。
fn output(g: Grill, k: &crate::kit::Kit, now: u64, input: &Stack) -> Stack {
    if g.phase == 3 {
        return failed("dark_grilling", input);
    }
    let r = rec(input);
    let mut out = if own(input) == "secret_skewer" {
        put(Stack { count: 1, ..input.clone() }, &Rec { cooked: true, ..r })
    } else if let Some(s) = cooked_of(input.name()).and_then(|n| Stack::named(n, 1)) {
        put(s, &Rec { ings: r.ings, var: r.var, ..Rec::default() })
    } else {
        failed("mysterious_skewer", input)
    };
    let until = now + k.heat;
    edit(&mut out, |r| {
        r.season = k.season.clone();
        r.hot = until - until % 100;
    });
    out
}

/// GrillBlock.useItemOn、useWithoutItem。
pub fn use_grill(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    const DONE: InteractionResult = InteractionResult::Success;
    let h = held(c);
    let lit = on(id, "lit");
    if name_of(h.clone()) == "flint_and_steel" {
        if lit {
            return InteractionResult::Consume;
        }
        c.set(p, withb(id, "lit", true));
        let pitch = c.random_float() * 0.4 + 0.8;
        sound(c, p, "item.flintandsteel.use", 1.0, pitch);
        c.hurt_held(1);
        return DONE;
    }
    if lit && is(h.clone(), "kaleidoscope_cookery:extinguish_stove") {
        c.set(p, withb(id, "lit", false));
        let pitch = 2.6 + spread(c) * 0.8;
        sound(c, p, "block.fire.extinguish", 0.5, pitch);
        return DONE;
    }
    let n = count(&be(c, p).items);
    let mut g = grill(c, p);
    if let Some(s) = h {
        // 刷油（brushOil）：每串一份
        if s.name() == "kaleidoscope_cookery:oil_pot" {
            let (have, ty) = oil_of(&s);
            if g.phase != 0 || n == 0 {
                say(c, msg!("no_brushable_skewers"), vec![]);
            } else if (have as usize) < n {
                say(c, msg!("not_enough_oil"), vec![]);
            } else {
                g.phase = 1;
                set_grill(c, p, g);
                let k = kit(c, p);
                (k.timer, k.heat) = (0, heat_ticks(ty));
                if !c.creative() {
                    c.set_held(Some(oil_pot(s, have - n as u16, ty)));
                }
                sound(c, p, voice!("grill_flip"), 0.75, 1.0);
                say(c, msg!("oiled"), vec![num_text(n)]);
            }
            return DONE;
        }
        // 撒料（season）：一瓶 16 次，每串一次
        if own(&s) == "special_seasoning" {
            if g.phase != 2 || g.seasoned || n == 0 {
                say(c, msg!("no_seasonable_skewers"), vec![]);
            } else if spice::left(&s) < n {
                say(c, msg!("not_enough_seasoning"), vec![]);
            } else {
                g.seasoned = true;
                set_grill(c, p, g);
                kit(c, p).season = rec(&s).season;
                if !c.creative() {
                    c.set_held(Some(spice::used(s, n)));
                }
                sound(c, p, voice!("season"), 0.85, 1.0);
                say(c, msg!("grill_ready_to_take"), vec![]);
            }
            return DONE;
        }
        // 放生串（insertSkewer）：点着、还在放串的阶段、有空位
        if grillable(&s) {
            if !lit {
                say(c, msg!("grill_need_heat"), vec![]);
                return DONE;
            }
            if g.phase == 0 && n < 3 {
                if let Some(slot) = be(c, p).items.iter_mut().find(|x| x.is_none()) {
                    *slot = s.with(1);
                }
                spend(c, 1);
                sound(c, p, voice!("action_success"), 0.65, 1.0);
                return DONE;
            }
        }
    }
    // 翻面
    if g.phase == 1 && kit(c, p).cool == 0 {
        g.flips += 1;
        if g.flips >= FLIPS {
            g.phase = 2;
        }
        set_grill(c, p, g);
        let k = kit(c, p);
        (k.timer, k.cool) = (0, 20);
        sound(c, p, voice!("grill_flip"), 0.75, 1.0);
        say(c, msg!("grill_wait_flip"), vec![num_text(g.flips), num_text(FLIPS)]);
        return DONE;
    }
    if g.phase == 0 && n > 0 {
        say(c, msg!("grill_need_oil"), vec![]);
        return DONE;
    }
    if g.phase == 2 && !g.seasoned {
        say(c, msg!("grill_need_seasoning"), vec![]);
        return DONE;
    }
    if g.phase < 2 {
        return InteractionResult::Pass;
    }
    // 拿出来一串，潜行全拿
    let all = shift(c);
    let (k, now) = (kit(c, p).clone(), c.game_time());
    let mut got = 0;
    while let Some(input) = be(c, p).items.iter_mut().find_map(Option::take) {
        let out = output(g, &k, now, &input);
        c.give(out);
        got += 1;
        if !all {
            break;
        }
    }
    if got > 0 {
        sound(c, p, voice!("pickup_item"), 0.8, 1.0);
    }
    if count(&be(c, p).items) == 0 {
        reset(c, p);
    }
    DONE
}

/// GrillBlockEntity.dropForBreak：还没刷油的原样掉，撒好料的掉熟串，糊的掉黑串，半生不熟的掉神秘串。
pub fn drops(d: &[u16; 4], k: &crate::kit::Kit, now: u64, items: &[Slot]) -> Vec<Stack> {
    let g = Grill::of(d[0]);
    let one = |s: &Stack| match g.phase {
        0 => s.clone(),
        2 if g.seasoned => output(g, k, now, s),
        3 => output(g, k, now, s),
        _ => failed("mysterious_skewer", s),
    };
    items.iter().flatten().map(one).collect()
}
