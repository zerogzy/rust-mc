//! 鸡笼：装一只养熟的鸡，笼里有种子就吃，按时下蛋、拉粪便；拆掉时鸡放出来。
// 照抄 Farmers Dislikes（农夫琐事2）block/ChickenCageBlock.java、block/entity/ChickenCageBlockEntity.java、menu/ChickenCageMenu.java
// 改动：每 100 刻算一次账；笼子物品里只记饱几分和血，不记整只鸡

use crate::feed::SEEDS;
use crate::util::*;
use modapi::client::menu::{MenuScreen, MenuScreenRegistrar};
use modapi::{
    BlockBehaviour, BlockCtx, BlockEntityData, BlockEntityType, BlockId, BlockProps, Cmd, DVec3, HandlerView, Hit, IVec3, InteractionResult, ItemHandler, ItemProps, MenuKey, MenuSlot, MenuType, MoveTo,
    PlaceBlock, PlaceCtx, Player, Prio, Property, Push, Registrar, Slot, SoundType, Stack, Tag, reg,
};

pub const CAGE: &str = "farmers_dislikes:chicken_cage";

/// 饿一次隔多久、饿着多久掉一次血、鸡最多多饱、下蛋至少隔多久。
pub const HUNGER: u32 = 6000;
pub const STARVE: u32 = 6000;
pub const FULL: u16 = 5;
const EGG: u32 = 9000;

/// 笼子物品里装着的鸡：饱几分、血（半点一格）。0 = 空笼子。
pub fn tag(food: u16, health: f32) -> u32 {
    1 << 31 | (food as u32) << 8 | ((health * 2.0).ceil() as u32).clamp(1, 255)
}

fn caged(tag: u32) -> Option<(u16, u16)> {
    (tag >> 31 == 1).then_some(((tag >> 8 & 255) as u16, (tag & 255) as u16))
}

/// 笼子里那只鸡的账。`health` 是 0 就是空笼子。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hen {
    pub food: u16,
    /// 半点一格。
    pub health: u16,
    hunger: u32,
    starve: u32,
    egg: u32,
}

impl BlockEntityData for Hen {
    fn load_additional(&mut self, t: &Tag) {
        let n = |k: &str| t.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        *self = Self { food: n("food") as u16, health: n("health") as u16, hunger: n("hunger"), starve: n("starve"), egg: n("egg") };
    }

    fn save_additional(&self, t: &mut Tag) {
        for (k, v) in [("food", self.food as u32), ("health", self.health as u32), ("hunger", self.hunger), ("starve", self.starve), ("egg", self.egg)] {
            t.insert(k.into(), v.into());
        }
    }
}

fn next_egg(food: u16, roll: u32) -> u32 {
    let n = EGG + roll;
    if food == 1 { n * 2 } else { n }
}

fn is_seed(s: &Stack) -> bool {
    SEEDS.contains(&s.name())
}

struct Cage(MenuKey);

impl BlockBehaviour for Cage {
    fn use_without_item(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3, _: &Player, _: Hit) -> InteractionResult {
        c.open_menu(pos, self.0);
        InteractionResult::Success
    }

    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(reg().with(c.default, "facing", dir_name(opposite(c.horizontal_direction()))))
    }

    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
        if !reg().same_block(state, old) {
            c.schedule(pos, 100);
        }
    }

    /// 每 100 刻一次：吃、饿、拉、下蛋。
    fn tick(&self, c: &mut BlockCtx, id: BlockId, p: IVec3) {
        c.schedule(p, 100);
        if !reg().is(id, "occupied", "true") {
            return;
        }
        let Some(mut hen) = c.data::<Hen>(p).cloned() else { return };
        let mid = p.as_dvec3() + 0.5;
        let (a, b) = (c.random(if hen.food < 2 { 3 } else { 6 }), c.random_float());
        if a < 2 {
            c.sound_at(mid, "entity.chicken.ambient", 0.7, 0.9 + b * 0.2);
        }
        if hen.food < FULL
            && let Some(s) = c.items(p).first().cloned().flatten().filter(is_seed)
        {
            c.set_item(p, 0, s.with(s.count - 1));
            hen.food += 1;
        }
        hen.hunger = hen.hunger.saturating_sub(100);
        if hen.hunger == 0 {
            hen.hunger = HUNGER;
            if hen.food > 0 {
                hen.food -= 1;
                put(c, p, 2, "farmers_dislikes:dung_block");
            }
        }
        let mut dead = false;
        if hen.food == 0 {
            hen.starve = hen.starve.saturating_sub(100);
            if hen.starve == 0 {
                hen.starve = STARVE;
                hen.health = hen.health.saturating_sub(4);
                dead = hen.health == 0;
            }
        } else {
            hen.starve = STARVE;
            hen.egg = hen.egg.saturating_sub(100);
            if hen.egg == 0 && put(c, p, 1, "egg") {
                hen.egg = next_egg(hen.food, c.random(EGG as i32 + 1) as u32);
            }
        }
        if let Some(d) = c.data::<Hen>(p) {
            *d = hen;
        }
        if dead {
            c.sound_at(mid, "entity.chicken.death", 0.8, 1.0);
            c.puff("smoke", p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5), DVec3::new(0.2, 0.25, 0.2), 8);
            for n in ["feather", "chicken"] {
                if let Some(s) = one(n) {
                    c.drop(p, s);
                }
            }
            c.set(p, reg().with(id, "occupied", "false"));
        }
    }
}

/// 往第 `k` 格放一个 `name`；放不下返回 false。
fn put(c: &mut BlockCtx, p: IVec3, k: usize, name: &str) -> bool {
    let Some(new) = one(name) else { return false };
    let s = match c.items(p).get(k).cloned().flatten() {
        None => Some(new),
        Some(s) if s.same(&new) && s.count < s.max() => s.with(s.count + 1),
        Some(_) => return false,
    };
    c.set_item(p, k, s)
}

/// 侧面、上面的漏斗放种子。
struct Food;
/// 底下的漏斗拿鸡蛋、粪便。
struct Out;

impl ItemHandler for Food {
    fn size(&self, _: &HandlerView) -> usize {
        1
    }
    fn is_valid(&self, _: &HandlerView, _: usize, s: &Stack) -> bool {
        is_seed(s)
    }
    fn extract(&self, _: &mut modapi::HandlerCtx, _: usize, _: &Stack, _: u32) -> u32 {
        0
    }
}

impl ItemHandler for Out {
    fn size(&self, _: &HandlerView) -> usize {
        2
    }
    fn get(&self, c: &HandlerView, k: usize) -> Slot {
        c.items().get(k + 1).cloned().flatten()
    }
    fn is_valid(&self, _: &HandlerView, _: usize, _: &Stack) -> bool {
        false
    }
    fn extract(&self, c: &mut modapi::HandlerCtx, k: usize, s: &Stack, amount: u32) -> u32 {
        let Some(cur) = self.get(&c.view(), k).filter(|x| x.same(s)) else { return 0 };
        let (n, pos) = (amount.min(cur.count as u32), c.pos);
        if n > 0 && c.level().set_item(pos, k + 1, cur.with(cur.count - n as u8)) { n } else { 0 }
    }
}

fn quick_move(k: usize, s: &Stack) -> Vec<MoveTo> {
    match k {
        0..3 => vec![MoveTo::new(3, 39, true)],
        _ if is_seed(s) => vec![MoveTo::new(0, 1, false)],
        3..30 => vec![MoveTo::new(30, 39, false)],
        _ => vec![MoveTo::new(3, 30, false)],
    }
}

pub fn register(r: &mut Registrar, all: &mut Vec<BlockId>) {
    let none: fn(&Stack) -> bool = |_| false;
    let slot = |k: u8| MenuSlot::container(k, 24 + k as i16 * 36, 31).may_place(if k == 0 { is_seed } else { none });
    let menu = r.menu_type("chicken_cage", MenuType::new((0..3).map(slot).collect(), quick_move).standard_inventory_slots(8, 74));
    r.menu_screen(menu, crate::client::cage_screen(MenuScreen::new("farmers_dislikes:textures/gui/container/chicken_cage.png").image_size(176, 156)));

    let p = BlockProps::of()
        .prop(Property::bool("occupied"))
        .prop(Property::of("facing", &["south", "north", "west", "east"]))
        .default_value("occupied", "false")
        .sound(SoundType::WOOD)
        .map_color(13)
        .no_occlusion()
        .push_reaction(Push::Block);
    let b = r.block("chicken_cage", p, Cage(menu));
    all.push(r.block_item_with(b, ItemProps::of().stacks_to(1), crate::items::Hint(&["chicken_cage.capture", "chicken_cage.care", "chicken_cage.automation", "chicken_cage.starvation"])).item);
    // 引擎的方块实体最少 9 格，只用前三格
    let ty = BlockEntityType::new(vec![b], 9, "farmers_dislikes.gui.chicken_cage").data::<Hen>().synced().not_container().pre_remove_side_effects(|c, p, state| {
        let Some(hen) = c.data::<Hen>(p).cloned() else { return };
        if reg().is(state, "occupied", "true") && hen.health > 0 {
            c.cmd(crate::animals::freed(p.as_dvec3() + DVec3::new(0.5, 0.05, 0.5), hen.food, hen.health as f32 / 2.0));
        }
    });
    r.block_entity("chicken_cage", ty);
    r.item_handler_block_entity(CAGE, |_, side| Some(if side == Some(DOWN) { &Out } else { &Food }));

    // 放下装着鸡的笼子：接着养
    r.on::<PlaceBlock>(Prio::Late, |ev, ctx| {
        let held = [ev.actor.held.clone(), ev.actor.offhand.clone()].into_iter().flatten().find(|s| s.name() == CAGE);
        let Some((food, health)) = held.and_then(|s| caged(s.tag)).filter(|_| is(ev.state, CAGE) && !ev.cancel) else { return };
        let (p, roll) = (ev.pos, (ctx.random() * (EGG + 1) as f32) as u32);
        ctx.cmd(Cmd::edit(move |cx| {
            let mut c = cx.level();
            let id = c.get(p);
            if !is(id, CAGE) {
                return;
            }
            c.set(p, reg().with(id, "occupied", "true"));
            if let Some(h) = c.data::<Hen>(p) {
                *h = Hen { food: food.min(FULL), health, hunger: HUNGER, starve: STARVE, egg: next_egg(food, roll) };
            }
        }));
    });
}

