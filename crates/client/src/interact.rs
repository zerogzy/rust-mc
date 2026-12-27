//! 交互的本地一半：按键、准星，把点击变成动作交给权威一侧（`game::interact`），照原版 26.3：
//! - Minecraft.tick：rightClickDelay 递减 → pick(1.0) → handleKeybinds（先处理排队的点击，再处理按住）→ missTime 递减；
//! - Minecraft.startAttack / continueAttack / startUseItem / pickBlock。
//!
//! 这里只看玩家、背包和世界，不改它们。

pub use ::game::access::{EditWorld, Sight, edit, fluid_at};
pub use ::game::body::Seat;
pub use ::game::interact::{Beasts, Event, Interact as Hands, Look, MOLOTOV, SHAKE, SHAKER, Wire, pick, wrench};

use crate::inventory::Inventory;
use ::game::interact::{ray, reach};
use ::game::{Action, PlayerAct, Pointed};
use glam::{DVec3, IVec3};
use sim::collide::{BlockHit, Blocks, pick_block};
use sim::level::Level;
use sim::player::{GameMode, Player};
use sim::things::Target;

/// 谁来做这些动作：单人是权威的一半，当场做；联机是 `predict::blocks::Predictor`，先在副本上做、再发上去。
pub trait Takes<W> {
    #[allow(clippy::too_many_arguments)]
    fn act(&mut self, a: Action, p: &mut Player, inv: &mut Inventory, w: &mut W, lv: &mut Level, b: &mut Beasts) -> ::game::Outcome;
}

impl<W: EditWorld> Takes<W> for Hands {
    fn act(&mut self, a: Action, p: &mut Player, inv: &mut Inventory, w: &mut W, lv: &mut Level, b: &mut Beasts) -> ::game::Outcome {
        Hands::act(self, a, p, inv, w, lv, b)
    }
}

/// 单人整帧走的时候的权威一半：点击也点得着 `interaction` 实体。
pub struct Whole<'a> {
    pub hands: &'a mut Hands,
    pub engine: &'a mut sim::commands::Commands,
}

impl<W: EditWorld> Takes<W> for Whole<'_> {
    fn act(&mut self, a: Action, p: &mut Player, inv: &mut Inventory, w: &mut W, lv: &mut Level, b: &mut Beasts) -> ::game::Outcome {
        self.hands.click(self.engine, a, p, inv, w, lv, b)
    }
}

#[derive(Default)]
pub struct Interact {
    attack_clicks: u32,
    use_clicks: u32,
    pick_clicks: u32,
    pub attack_down: bool,
    pub use_down: bool,
    miss_time: i32,
    right_click_delay: i32,
    /// 告诉过权威一侧的：按着哪一面在挖；可能挖着，松手时要说一声；右键按着；上次发的输入。
    told: Option<(IVec3, IVec3)>,
    digging: bool,
    using: bool,
    input: Option<(sim::player::Keys, Option<IVec3>, bool, bool, Option<Look>)>,
    /// 按住的键（每刻由 Controller 给；测试台不给，都是松开的）。
    pub keys: sim::player::Keys,
    /// 画面里别的玩家：编号、身体（联机时每刻由 Controller 给，活着又不旁观的）。
    pub people: Vec<(u32, sim::Aabb)>,
    /// 这一刻 pick 的结果（动作用）。
    tick_hit: Option<BlockHit>,
    /// 准星指着的动物（编号）。
    tick_mob: Option<u32>,
    /// 同上，抱起来以后还留着，到下一刻才变（0 = 没有）。
    aimed_mob: u32,
    /// 准星指着的展示框、盔甲架、绳结，和指在哪一点。
    tick_thing: Option<(Pointed, DVec3)>,
    /// 镜头不在眼睛上时从哪看（每帧由 Controller 给）。
    pub look: Option<Look>,
    /// 指着动物、展示框时离多远。
    aimed: Option<f64>,
    /// 遗留：Carry On 的按键按着没有（`modkeys::carry_key_down`，每帧由 main.rs 给）；None 是解绑了，搬起时看潜行（mod-client-render D7）。
    pub carry_key: Option<bool>,
}

impl Interact {
    pub fn press_attack(&mut self) {
        self.attack_clicks += 1;
    }

    pub fn press_use(&mut self) {
        self.use_clicks += 1;
    }

    pub fn press_pick(&mut self) {
        self.pick_clicks += 1;
    }

    /// 测试用：不等右键的 4 刻间隔，下一刻就能再右键。
    #[cfg(test)]
    pub(crate) fn ready_use(&mut self) {
        self.right_click_delay = 0;
    }

    pub fn release_all(&mut self) {
        self.attack_down = false;
        self.use_down = false;
    }

    /// 每个游戏刻调用一次（在玩家物理之前，和原版 Minecraft.tick 的顺序一样）。`hands` 是权威的一半。
    /// 整帧走的时候不用它：`Game::tick` 自己夹着 [`Interact::input`] 和 [`Interact::clicks`] 走（game-tick D1）。
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, hands: &mut Hands, p: &mut Player, shift: bool, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) {
        self.input(hands, p, shift, inv, w, lv, b);
        let busy = hands.begin(p, inv, w, lv, b);
        self.clicks(busy, hands, p, inv, w, lv, b);
        if !busy {
            hands.end(p, inv, w, lv);
        }
    }

    /// 一刻里的前一半：看准星，把变了的输入、松开的右键告诉权威一侧。
    #[allow(clippy::too_many_arguments)]
    pub fn input<W: EditWorld>(&mut self, hands: &mut impl Takes<W>, p: &mut Player, shift: bool, inv: &mut Inventory, w: &mut W, lv: &mut Level, b: &mut Beasts) {
        macro_rules! act {
            ($a:expr) => {
                hands.act($a, p, inv, w, lv, b)
            };
        }
        if self.right_click_delay > 0 {
            self.right_click_delay -= 1;
        }
        self.tick_hit = pick(w, p, 1.0, self.look);
        self.aim(p, lv, b);
        let input = (self.keys, self.tick_hit.map(|h| h.pos), shift, self.carry_key.unwrap_or(shift), self.look);
        if self.input != Some(input) {
            self.input = Some(input);
            act!(Action::PlayerInput { keys: input.0, aim: input.1, shift: input.2, carry: input.3, look: input.4 });
        }
        if self.using && !self.use_down {
            self.using = false;
            act!(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO });
        }
    }

    /// 一刻里的后一半：权威一侧手上的事开了头以后交点击。`busy` = 手上正忙，这一刻的点击不算数。
    #[allow(clippy::too_many_arguments)]
    pub fn clicks<W: EditWorld>(&mut self, busy: bool, hands: &mut impl Takes<W>, p: &mut Player, inv: &mut Inventory, w: &mut W, lv: &mut Level, b: &mut Beasts) {
        macro_rules! act {
            ($a:expr) => {
                hands.act($a, p, inv, w, lv, b)
            };
        }
        // 放弃挖（没在挖就不发）
        macro_rules! abort {
            () => {
                self.told = None;
                if std::mem::take(&mut self.digging) {
                    act!(Action::PlayerAction { action: PlayerAct::AbortDestroyBlock, pos: IVec3::ZERO, direction: IVec3::ZERO });
                }
            };
        }
        if busy {
            (self.attack_clicks, self.use_clicks, self.pick_clicks) = (0, 0, 0);
            abort!();
            return;
        }

        // Carry On：抱着东西不能挖、不能打（hitWhileCarrying 开着就能）、不能中键
        let hit = sim::haul::rules(&lv.hooks).hit_while_carrying;
        if inv.carry.is_some() {
            self.pick_clicks = 0;
            if !hit {
                self.attack_clicks = 0;
                abort!();
            }
        }
        let mut instant = false;
        while self.attack_clicks > 0 {
            self.attack_clicks -= 1;
            if self.miss_time > 0 {
                continue;
            }
            let a = match (self.entity(), self.hit_block(w)) {
                (Some((entity, _)), _) => Action::Attack { entity },
                (None, Some(h)) => {
                    (self.told, self.digging) = (Some((h.pos, h.normal)), true);
                    Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos: h.pos, direction: h.normal }
                }
                (None, None) => {
                    self.told = None;
                    Action::Punch
                }
            };
            let out = act!(a);
            instant |= out.instant;
            if out.missed {
                self.miss_time = 10;
            }
        }
        while self.use_clicks > 0 {
            self.use_clicks -= 1;
            let out = act!(self.use_action(w));
            self.used(out);
        }
        while self.pick_clicks > 0 {
            self.pick_clicks -= 1;
            match (self.entity(), self.hit_block(w)) {
                (Some((entity, _)), _) => _ = act!(Action::PickItemFromEntity { entity }),
                (None, Some(h)) => _ = act!(Action::PickItemFromBlock { pos: h.pos }),
                (None, None) => {}
            }
        }
        if self.use_down && self.right_click_delay == 0 {
            let out = act!(self.use_action(w));
            self.used(out);
        }
        // Minecraft.continueAttack
        let down = !instant && self.attack_down && (inv.carry.is_none() || hit);
        if !down {
            self.miss_time = 0;
        }
        if self.miss_time == 0 {
            match self.hit_block(w).filter(|_| down && p.mode != GameMode::Spectator) {
                Some(h) => {
                    let now = Some((h.pos, h.normal));
                    if self.told != now {
                        (self.told, self.digging) = (now, true);
                        act!(Action::PlayerAction { action: PlayerAct::MoveDestroyBlock, pos: h.pos, direction: h.normal });
                    }
                }
                None => {
                    abort!();
                }
            }
        }
        if self.miss_time > 0 {
            self.miss_time -= 1;
        }
    }

    /// 玩家动不了手（死了、睡着）的那一刻：只把按住的键和准星告诉权威一侧，别的照上次说的。
    pub fn keys_only(&mut self) -> Option<Action> {
        let (_, _, shift, carry, look) = self.input.unwrap_or_default();
        let input = (self.keys, self.tick_hit.map(|h| h.pos), shift, carry, look);
        (self.input != Some(input)).then(|| {
            self.input = Some(input);
            Action::PlayerInput { keys: input.0, aim: input.1, shift, carry, look }
        })
    }

    /// 准星指着的、不是方块的东西，和指在哪一点。
    fn entity(&self) -> Option<(Pointed, DVec3)> {
        self.tick_mob.map(|id| (Pointed::Mob(id), DVec3::ZERO)).or(self.tick_thing)
    }

    /// 这次右键是对什么用的。
    fn use_action(&self, w: &impl EditWorld) -> Action {
        match (self.entity(), self.hit_block(w)) {
            (Some((entity, location)), _) => Action::Interact { entity, location },
            (None, Some(hit)) => Action::UseItemOn { hit },
            (None, None) => Action::UseItem,
        }
    }

    fn used(&mut self, out: ::game::Outcome) {
        self.using = true;
        if let Some(n) = out.delay {
            self.right_click_delay = n;
        }
        if out.taken {
            self.tick_mob = None;
        }
    }

    fn hit_block(&self, w: &impl EditWorld) -> Option<BlockHit> {
        self.tick_hit.filter(|h| w.block(h.pos.x, h.pos.y, h.pos.z) != world::AIR)
    }

    /// 准星指着的是动物还是方块：动物更近就不算指着方块（entity_interaction_range：生存 3、创造 5）。
    fn aim(&mut self, p: &Player, lv: &Level, b: &Beasts) {
        (self.tick_mob, self.tick_thing, self.aimed, self.aimed_mob) = (None, None, None, 0);
        if p.mode == GameMode::Spectator {
            return;
        }
        let (eye, dir, range) = ray(p, 1.0, p.entity_range(), self.look);
        let mut near = self.tick_hit.map_or(f64::MAX, |h| h.point.distance(eye));
        if let Some((i, d)) = b.mobs.pick(eye, dir, range, b.ride)
            && d < near
        {
            (self.tick_mob, self.tick_hit, near) = (Some(b.mobs.list[i].id), None, d);
        }
        let things = lv.pick_thing(eye, dir, range).map(|(t, d)| match t {
            Target::Frame(i) => (Pointed::Frame(i), d),
            Target::Stand(i) => (Pointed::Stand(i), d),
        });
        let knots = b.mobs.pick_knot(eye, dir, range).map(|(k, d)| (Pointed::Knot(k), d));
        let pails = b.mobs.pick_pail(eye, dir, range).map(|(k, d)| (Pointed::Pail(k), d));
        let people = self.people.iter().filter_map(|(id, b)| Some((Pointed::Player(*id), b.ray(eye, eye + dir * range)? * range))).min_by(|a, b| a.1.total_cmp(&b.1));
        for (t, d) in things.into_iter().chain(knots).chain(pails).chain(people) {
            if d < near {
                (self.tick_thing, self.tick_mob, self.tick_hit, near) = (Some((t, eye + dir * d)), None, None, d);
            }
        }
        self.aimed = self.off_block().then_some(near);
        self.aimed_mob = self.tick_mob.unwrap_or(0);
    }

    /// 准星指着哪只动物、哪个方块。
    pub fn mob(&self) -> u32 {
        self.aimed_mob
    }
    pub fn hit(&self) -> Option<&BlockHit> {
        self.tick_hit.as_ref()
    }

    /// 玩家自己的视线落在哪（动态准星用）。
    pub fn look_at(&self, w: &impl Blocks, p: &Player, pt: f64) -> DVec3 {
        let (eye, dir, range) = ray(p, pt, reach(p), None);
        match self.aimed {
            Some(d) => eye + dir * d,
            None => pick_block(w, eye, dir, range).map_or(eye + dir * range, |h| h.point),
        }
    }

    /// 准星没指着方块，指着动物、展示框这些（不画方块的选中框）。
    pub fn off_block(&self) -> bool {
        self.tick_mob.is_some() || self.tick_thing.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{Inventory, Stack};
    use crate::testkit::{Flat, Interact, nobody};
    use glam::{DVec3, IVec3};
    use sim::Blocks;
    use sim::haul::Load;
    use sim::level::{Kind, Level};
    use sim::player::{GameMode, Player};
    use world::AIR;
    use world::blocks::reg;

    #[test]
    fn carry_on() {
        let r = reg();
        let mut w = Flat::default();
        let mut inv = Inventory::default();
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 48.0, true);
        let mut it = Interact::default();
        let mut lv = Level::new(1);
        // 模组列表里有 carryon 才能搬（mod-client-render D7）
        let carryon = modlist::ALL.iter().copied().filter(|m| m.id == "carryon").collect::<Vec<_>>();
        lv.set_hooks(std::sync::Arc::new(sim::hooks::build(&carryon, &sim::hooks::Env::default()).expect("Carry On 应通过启动检查")));
        let mut mobs = sim::mob::Mobs::new(1);
        let mut click = |it: &mut Interact, p: &mut Player, inv: &mut Inventory, w: &mut Flat, lv: &mut Level, shift: bool| {
            it.press_use();
            it.tick(p, shift, inv, w, lv, &mut nobody(&mut mobs));
            it.ready_use();
        };
        let chest = r.default_of("chest").unwrap();
        w.apply(&[([0, 64, 1], chest)]);
        let full = sim::level::BlockEntity { items: vec![Stack::named("stone", 64); 27], ..Default::default() };
        lv.restore(IVec3::new(0, 64, 1), Kind::Chest, full);
        // 没潜行：打开箱子，不抱
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv, false);
        assert!(inv.carry.is_none());
        it.hands.events.clear();
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv, true);
        assert!(matches!(inv.carry.as_deref(), Some(Load::Block { id, inside: Some(_), .. }) if *id == chest));
        assert!(w.block(0, 64, 1) == AIR && !lv.entities.contains_key(&IVec3::new(0, 64, 1)));
        assert!(lv.events.iter().all(|e| !matches!(e, sim::level::Event::Pop { .. })));
        assert!((inv.carry.as_ref().unwrap().burden() - 0.55).abs() < 1e-5);
        // 抱着时选中格不进东西
        inv.items[0] = None;
        assert_ne!(inv.free_slot(), Some(0));
        // 对着地面放下：东西都还在
        p.x_rot = 60.0;
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv, false);
        assert!(inv.carry.is_none());
        assert_eq!(r.block(w.block(0, 64, 1)).name, "chest");
        assert_eq!(lv.entities[&IVec3::new(0, 64, 1)].items.iter().flatten().count(), 27);
        // 石头抱不动
        p.x_rot = 48.0;
        w.apply(&[([0, 64, 1], world::STONE)]);
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv, true);
        assert!(inv.carry.is_none());
    }

    /// 潜行按住左键对着方块：先把饭袋里的东西倒出来，这一格照样接着挖。
    #[test]
    fn lunch_bag_then_dig() {
        let mut w = Flat::default();
        let mut inv = Inventory::default();
        let mut lv = Level::new(1);
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.x_rot, p.on_ground) = (90.0, true);
        w.apply(&[([0, 63, 0], reg().default_of("dirt").unwrap())]);
        let mut items = vec![None; sim::food::kc::lunch_items(&lv.packs, 0).len().max(1)];
        items[0] = Stack::named("bread", 2);
        let tag = lv.pack(items);
        inv.items = [None; 36];
        inv.items[0] = Stack::named("transmutation_lunch_bag", 1).map(|s| Stack { tag, ..s });
        let mut it = Interact::default();
        it.press_attack();
        it.attack_down = true;
        for _ in 0..40 {
            it.tick(&mut p, true, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        }
        assert_eq!(inv.items[0].unwrap().tag, 0, "袋子倒空了");
        assert!(inv.items.iter().flatten().any(|s| s.name() == "bread" && s.count == 2));
        assert_eq!(w.block(0, 63, 0), AIR, "按着没松，方块应挖掉");
    }

    #[test]
    fn right_click_flow() {
        let r = reg();
        let mut w = Flat::default();
        let mut inv = Inventory::default();
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 40.0, true); // 看向 +Z 的地面
        let mut it = Interact::default();
        let mut lv = Level::new(1);
        let click = |it: &mut Interact, p: &mut Player, inv: &mut Inventory, w: &mut Flat, lv: &mut Level| {
            it.press_use();
            it.tick(p, false, inv, w, lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
            std::mem::take(&mut it.hands.events)
        };
        inv.items[0] = Some(Stack::new(r.default_of("oak_door").unwrap(), 2));
        assert!(click(&mut it, &mut p, &mut inv, &mut w, &mut lv).iter().any(|e| matches!(e, Event::Placed { .. })));
        let door = *w.0.keys().min_by_key(|k| k[1]).unwrap();
        let [x, y, z] = door;
        assert_eq!((y, w.0.len(), inv.items[0].unwrap().count), (64, 2, 1));
        assert!(r.is(w.block(x, y + 1, z), "half", "upper"));
        // 手里拿着门点门：开门，不放
        lv.events.clear();
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv);
        assert!(lv.events.iter().any(|e| matches!(e, sim::level::Event::Sound { name, .. } if name == "block.wooden_door.open")));
        assert!(r.is(w.block(x, y, z), "open", "true") && r.is(w.block(x, y + 1, z), "open", "true"));
        // 先关上（开着时准星会穿过去打到地板）
        w.apply(&[([x, y, z], r.with(w.block(x, y, z), "open", "false")), ([x, y + 1, z], r.with(w.block(x, y + 1, z), "open", "false"))]);
        // 创造模式拆掉：两半都没了，不掉东西
        p.set_mode(GameMode::Creative);
        it.press_attack();
        lv.events.clear();
        it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        assert_eq!((w.block(x, y, z), w.block(x, y + 1, z)), (AIR, AIR));
        assert!(lv.events.iter().all(|e| !matches!(e, sim::level::Event::Pop { .. })));
        // 按钮：放在地上、按下、20 刻后弹回来
        it.attack_down = false;
        inv.items[0] = Some(Stack::new(r.default_of("stone_button").unwrap(), 1));
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv);
        let b = *w.0.iter().find(|(_, id)| r.block(**id).name == "stone_button").unwrap().0;
        p.x_rot = {
            let d = DVec3::new(b[0] as f64 + 0.5, 64.06, b[2] as f64 + 0.5) - DVec3::new(0.5, 64.0 + p.eye_height_target() as f64, 0.5);
            (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32
        };
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv);
        let on = |w: &Flat| r.is(w.block(b[0], b[1], b[2]), "powered", "true");
        assert!(on(&w));
        for k in 1..=20 {
            assert!(on(&w), "第 {k} 刻就弹了");
            let l = {
                let v = Sight(&w);
                lv.tick(&v, IVec3::new(0, 64, 0), 1)
            };
            w.apply(&l);
        }
        assert!(!on(&w));
        // 镐子挖石头：比手快，掉圆石，掉耐久
        (p.x_rot, p.y_rot) = (90.0, 0.0);
        p.set_mode(GameMode::Survival);
        inv.items[0] = Stack::named("iron_pickaxe", 1);
        inv.items[1] = None;
        lv.events.clear();
        it.press_attack();
        it.attack_down = true;
        // 上次在创造模式挖过，要先等 5 刻；铁镐挖石头 8 刻（徒手 150 刻）
        let mut n = 0;
        while w.block(0, 63, 0) != AIR && n < 100 {
            it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
            n += 1;
        }
        assert!((8..=14).contains(&n), "挖了 {n} 刻");
        it.attack_down = false;
        assert_eq!(w.block(0, 63, 0), AIR);
        assert!(lv.events.iter().any(|e| matches!(e, sim::level::Event::Pop { stack, .. } if stack.name() == "cobblestone")));
        assert_eq!(inv.items[0].unwrap().damage, 1);
        // 水桶倒进坑里，空桶舀回来
        inv.items[0] = Stack::named("water_bucket", 1);
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv);
        assert_eq!(inv.items[0].unwrap().name(), "bucket");
        assert!(sim::fluid::fluid_of(w.block(0, 63, 0)).is_some_and(|f| f.source));
        click(&mut it, &mut p, &mut inv, &mut w, &mut lv);
        assert_eq!((inv.items[0].unwrap().name(), w.block(0, 63, 0)), ("water_bucket", AIR));
        // 吃：不饿吃不下；饿了按住 32 刻吃掉一个，手松开就停；汤喝完留下碗
        w.apply(&[([0, 63, 0], world::STONE)]);
        p.x_rot = -90.0;
        inv.items[0] = Stack::named("bread", 3);
        it.use_down = true;
        it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        assert!(it.hands.eating.is_none());
        p.vitals.food = 10;
        for _ in 0..10 {
            it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        }
        assert!(p.vitals.using);
        it.use_down = false;
        it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        assert_eq!((p.vitals.using, p.vitals.food, inv.items[0].unwrap().count), (false, 10, 3));
        it.use_down = true;
        for _ in 0..40 {
            it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
            if p.vitals.food == 15 {
                it.use_down = false;
            }
        }
        assert_eq!((p.vitals.food, inv.items[0].unwrap().count), (15, 2));
        inv.items[0] = Stack::named("mushroom_stew", 1);
        it.use_down = true;
        for _ in 0..40 {
            it.tick(&mut p, false, &mut inv, &mut w, &mut lv, &mut nobody(&mut sim::mob::Mobs::new(1)));
        }
        assert_eq!((p.vitals.food, inv.items[0].unwrap().name()), (20, "bowl"));
    }
}
