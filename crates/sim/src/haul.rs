//! 空手搬东西（Carry On）：潜行右键把箱子、熔炉这类存着东西的方块连里面的一起抱起来，或者抱起一只动物；再右键放下、摞到别的动物头上。
//! 规矩照 PickupHandler / PlacementHandler。

use crate::collide::Aabb;
use crate::hooks::{Hooks, Registrar};
use crate::level::{BlockEntity, Kind, kind};
use crate::place::Edits;
use crate::mob::{Mob, Mobs, Tie, bee::Hive, flag};
use crate::place::Use;
use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::reg;

/// 搬运的数值，默认值照 Carry On 2.12.4 的 `CarryConfig$Common$Settings`。遗留衔接（mod-config-commands design.md D5）：
/// 模组从配置文件读出来，经 [`Registrar::legacy_haul_rules`] 交给这里；Carry On 的逻辑迁成模组以后删。
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// 离多近才抱得动（格，量到脚底）。
    pub max_distance: f64,
    /// 生存模式抱得动的动物最宽、最高多少。
    pub max_entity_width: f64,
    pub max_entity_height: f64,
    pub block_slowness_multiplier: f64,
    pub entity_slowness_multiplier: f64,
    /// 最多摞几只。
    pub max_entity_stack_limit: usize,
    /// 里面的东西越多越慢；关掉时固定 1 级。
    pub heavy_tiles: bool,
    /// 没有方块实体的也能搬。
    pub pickup_all_blocks: bool,
    pub slowness_in_creative: bool,
    /// 越大越慢；关掉时固定 1 级。
    pub heavy_entities: bool,
    /// 搬着东西能不能挖、打。
    pub hit_while_carrying: bool,
    pub stackable_entities: bool,
    /// 大的不能摞在小的上面。
    pub entity_size_matters_stacking: bool,
    pub pickup_unbreakable_blocks: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            max_distance: 2.5,
            max_entity_width: 1.5,
            max_entity_height: 2.5,
            block_slowness_multiplier: 1.0,
            entity_slowness_multiplier: 1.0,
            max_entity_stack_limit: 10,
            heavy_tiles: true,
            pickup_all_blocks: false,
            slowness_in_creative: true,
            heavy_entities: true,
            hit_while_carrying: false,
            stackable_entities: true,
            entity_size_matters_stacking: true,
            pickup_unbreakable_blocks: false,
        }
    }
}

/// 扩展槽里的：从哪里读数值。
#[derive(Default)]
struct RulesFrom(Option<Box<dyn Fn() -> Rules + Send + Sync>>);

impl Registrar<'_> {
    /// 登记搬运的数值从哪里读（每次用时现读）。
    pub fn legacy_haul_rules(&mut self, f: impl Fn() -> Rules + Send + Sync + 'static) {
        self.ext::<RulesFrom>().0 = Some(Box::new(f));
    }
}

/// 现在的搬运数值；没有模组登记时是默认值。
pub fn rules(hooks: &Hooks) -> Rules {
    hooks.ext::<RulesFrom>().and_then(|r| r.0.as_ref()).map_or_else(Rules::default, |f| f())
}

/// 手上抱着的。
#[derive(Clone, Debug)]
pub enum Load {
    Block { id: BlockId, inside: Option<BlockEntity>, hive: Option<Hive> },
    Beast(Box<Mob>),
}

impl Load {
    /// 抱着走得多慢（CarryOnCommon.potionLevel → 缓慢效果，每级 15%），按默认数值。
    pub fn burden(&self) -> f32 {
        self.burden_by(&Rules::default(), false)
    }

    /// 同上，按 `r` 的数值；创造模式可以关掉。
    pub fn burden_by(&self, r: &Rules, creative: bool) -> f32 {
        if creative && !r.slowness_in_creative {
            return 1.0;
        }
        let (level, times) = match self {
            // 原版看 NBT 有多长，差不多十一格东西一级
            Load::Block { inside, .. } if r.heavy_tiles => (inside.as_ref().map_or(0, |b| b.items.iter().flatten().count() * 45 / 500), r.block_slowness_multiplier),
            Load::Block { .. } => (1, r.block_slowness_multiplier),
            Load::Beast(m) if r.heavy_entities => ((m.width() * m.height()) as usize, r.entity_slowness_multiplier),
            Load::Beast(_) => (1, r.entity_slowness_multiplier),
        };
        let level = ((level as f64 * times) as usize).min(4);
        1.0 - 0.15 * (level + 1) as f32
    }

    /// 画出来有多宽（胳膊张多开）。
    pub fn width(&self) -> f32 {
        match self {
            Load::Block { id, .. } => span(*id, 0),
            Load::Beast(m) => m.width() as f32 * 0.9,
        }
    }

    pub fn height(&self) -> f32 {
        match self {
            Load::Block { id, .. } => span(*id, 1),
            Load::Beast(m) => m.height() as f32,
        }
    }
}

/// 选中框沿一个轴有多长（没有就算一格）。
fn span(id: BlockId, axis: usize) -> f32 {
    let b = reg().outline(reg().default_of(reg().block(id).name).unwrap_or(id));
    let (lo, hi) = b.iter().fold((1.0f32, 0.0f32), |a, b| (a.0.min(b[axis]), a.1.max(b[axis + 3])));
    if hi > lo { hi - lo } else { 1.0 }
}

/// 这种方块抱不抱得动：存着东西的才行；门、床、浴缸这种一件占几格的不行。
pub fn movable(id: BlockId, creative: bool, r: &Rules) -> bool {
    let b = reg().block(id);
    let many = b.is("AbstractBedBlock") || b.is("DoorBlock") || b.is("DoublePlantBlock") || b.is("MovingPistonBlock") || b.has("half") && !b.is("TrapDoorBlock") || crate::furniture::shape::many(id);
    (r.pickup_all_blocks || b.is("BaseEntityBlock") || crate::level::has_entity(kind(id))) && !many && (creative || b.hardness >= 0.0 || r.pickup_unbreakable_blocks)
}

/// 放下时照新位置来的属性，别的（亮着没、蜜有多满、塞了几本书）照旧。
const FRESH: [&str; 21] = [
    "facing", "axis", "type", "face", "rotation", "waterlogged", "north", "east", "south", "west", "up", "down", "attachment", "attached", "hanging", "half", "shape", "bottom", "distance", "enabled", "orientation",
];

impl Edits<'_> {
    /// 抱起这一格，什么都不掉。
    pub fn lift(&mut self, p: IVec3, creative: bool) -> Option<(BlockId, Option<BlockEntity>)> {
        let id = self.get(p);
        if !movable(id, creative, &rules(&self.lv.hooks)) {
            return None;
        }
        Some((id, self.take_block(p, id)))
    }

    /// 整格拿走（`lift` 和 `Cmd::RemoveBlock` 共用，不看能不能搬）：照 `removeBlockEntity` 加 `removeBlock(pos, false)`，
    /// 先拿掉方块实体（开着的人数归零、解开连线、通知比较器），再换成流体留下的方块。什么都不掉。
    fn take_block(&mut self, p: IVec3, id: BlockId) -> Option<BlockEntity> {
        let mut inside = self.lv.entities.remove(&p);
        if let Some(b) = &mut inside {
            b.viewers = 0;
            if let Some(h) = &mut b.home {
                for l in std::mem::take(&mut h.links) {
                    self.lv.unlink(p, IVec3::from(l));
                }
            }
        }
        self.analog_changed(p);
        let left = self.leftover(id);
        self.set(p, left);
        inside
    }

    /// `Cmd::RemoveBlock`（mod-interaction-events D9）：整格拿走，不看能不能搬，不掉东西、不触发破坏和掉落事件。
    pub(crate) fn remove_block(&mut self, p: IVec3) {
        let id = self.get(p);
        self.take_block(p, id);
    }

    /// `Cmd::SetBlockEntity`（D9）：照 `setBlockAndUpdate` 加 `BlockEntity.loadStatic` 摆一格。给了内容就装回（开着的人数
    /// 归零）；没给内容而这个状态带方块实体，建一个新的空的（照 setBlock 时 `newBlockEntity`）；状态不带方块实体而给了内容，
    /// 方块照摆、内容丢掉、写一条含位置的警告。
    pub(crate) fn set_block_entity(&mut self, p: IVec3, state: BlockId, inside: Option<&BlockEntity>) {
        let has = crate::level::has_entity_at(state);
        let inside = match inside {
            Some(_) if !has => {
                world::log::warn(format!("SetBlockEntity：({},{},{}) 的方块 {} 不带方块实体，给的内容丢掉", p.x, p.y, p.z, reg().block(state).name));
                None
            }
            Some(b) => Some(BlockEntity { viewers: 0, ..b.clone() }),
            None => None,
        };
        self.set_load(p, state, &inside);
        if has && inside.is_none() {
            self.entity(p);
        }
    }

    /// 把抱着的方块放下。
    pub fn put_down(&mut self, id: BlockId, inside: &Option<BlockEntity>, u: Use, player: &Aabb) -> Option<(IVec3, BlockId)> {
        let r = reg();
        let item = r.item_id(id)?;
        let (p, new) = self.place(item, u, player)?;
        let mut to = new;
        if r.block(new).name == r.block(id).name {
            for q in &r.block(id).props {
                if !FRESH.contains(&q.name)
                    && let Some(v) = r.get(id, q.name)
                {
                    to = r.with(to, q.name, v);
                }
            }
        }
        self.set_load(p, to, inside);
        Some((p, to))
    }

    /// 直接摆到 p（死的时候就近放）。
    pub fn set_load(&mut self, p: IVec3, id: BlockId, inside: &Option<BlockEntity>) {
        if self.get(p) != id {
            self.set(p, id);
        }
        if let Some(b) = inside {
            let mut b = b.clone();
            crate::block_entity::fit(id, &mut b);
            self.lv.restore(p, kind(id), b);
            self.analog_changed(p);
        }
        if crate::furniture::ticks(kind(id)) || matches!(kind(id), Kind::Cage) {
            self.lv.schedule(p, 100, 0, false);
        }
    }
}

impl Mobs {
    /// 这只抱不抱得动。
    pub fn liftable(&self, i: usize, from: DVec3, creative: bool) -> bool {
        let (m, r) = (&self.list[i], rules(self.hooks()));
        m.alive()
            && m.invul == 0
            && m.kind != crate::mob::Kind::Scarecrow
            && m.pos.distance_squared(from) < r.max_distance * r.max_distance
            && (creative || m.width() <= r.max_entity_width && m.height() <= r.max_entity_height)
    }

    /// 抱起来：绳子掉地上，头上摞着的下来。
    pub fn lift(&mut self, i: usize) -> Mob {
        let mut m = self.take_out(i);
        if m.leash.take().is_some() {
            self.out.drop(m.pos, "lead", 1);
        }
        m.set_down();
        m
    }

    /// 从世界里拿走第 i 只（`lift` 和 `Cmd::RemoveMob` 共用）：头上摞着的下来，拴在它身上的绳子掉地上。
    /// 它自己身上的绳子留给调用方掉。
    fn take_out(&mut self, i: usize) -> Mob {
        let m = self.list.remove(i);
        for o in self.list.iter_mut() {
            if o.on == m.id {
                o.on = 0;
            }
            if o.leash == Some(Tie::Mob(m.id)) {
                o.leash = None;
                self.out.drop(m.pos, "lead", 1);
            }
        }
        m
    }

    /// 编号是 `id` 的跟着骑手离开世界（`Entity.RemovalReason.UNLOADED_WITH_PLAYER`）。
    pub fn depart(&mut self, id: u32) {
        if let Some(i) = self.find(id) {
            self.take_out(i);
        }
    }

    /// 放到 at。
    pub fn set_beast(&mut self, mut m: Mob, at: DVec3) -> u32 {
        (m.pos, m.old) = (at, at);
        let (say, volume) = (m.kind.spec().voice.idle, m.kind.spec().voice.volume);
        let pitch = self.pitch(m.baby());
        self.out.cry(at, say, volume, pitch);
        let (peck, head) = (m.peck, m.yaw);
        let id = self.add(m);
        if let Some(k) = self.find(id) {
            let m = &mut self.list[k];
            (m.peck, m.head) = (peck.max(1), head);
            m.set(flag::KEEP, true);
        }
        id
    }

    /// 执行处理器交出的生物命令（`lv.mob_cmds` 里的 `Cmd::RemoveMob`、`Cmd::AddMob`，mod-interaction-events design.md D11）：
    /// 持有 `Mobs` 的一方每刻在生物更新之前调（client 在 `take_census` 旁边，`modtest::Game::tick` 里）。没有命令时什么也不做。
    pub fn run_level_cmds(&mut self, lv: &mut crate::level::Level) {
        if lv.mob_cmds.is_empty() {
            return;
        }
        for c in std::mem::take(&mut lv.mob_cmds) {
            match c {
                // Entity.remove（不是死亡）：不掉战利品、不触发死亡和掉落事件；绳子照 lift 的做法掉出来（design.md D11）
                crate::hooks::Cmd::RemoveMob(id) => {
                    if let Some(i) = self.find(id) {
                        let m = self.take_out(i);
                        if m.leash.is_some() {
                            self.out.drop(m.pos, "lead", 1);
                        }
                    }
                }
                // ServerLevel.addFreshEntity：数据照给的，编号是新的，不触发生物生成事件
                crate::hooks::Cmd::AddMob { mob, pos } => {
                    let mut m = (*mob.0).clone();
                    (m.pos, m.old) = (pos, pos);
                    self.add_fresh(m);
                }
                // 要用到世界的留给 Mobs::run_effect_cmds（mod-effects-particles design.md D5）
                c => lv.mob_cmds.push(c),
            }
        }
    }

    /// 摞到第 i 只上面。放不上去原样还回来。
    pub fn heap(&mut self, m: Mob, i: usize) -> Result<(), Mob> {
        let r = rules(self.hooks());
        if !r.stackable_entities {
            return Err(m);
        }
        // 先爬到最上面那只
        let mut top = i;
        let mut below = self.list[i].on;
        let mut n = 1;
        while let Some(k) = (below != 0).then(|| self.find(below)).flatten() {
            (below, n) = (self.list[k].on, n + 1);
        }
        while let Some(k) = self.list.iter().position(|o| o.on == self.list[top].id) {
            (top, n) = (k, n + 1);
        }
        let t = &self.list[top];
        let bigger = m.width() * m.height() > t.width() * t.height();
        if n >= r.max_entity_stack_limit || r.entity_size_matters_stacking && bigger || !t.alive() {
            return Err(m);
        }
        let (on, at) = (t.id, t.pos + DVec3::Y * t.height());
        let id = self.set_beast(m, at);
        if let Some(k) = self.find(id) {
            self.list[k].on = on;
        }
        Ok(())
    }

    /// 摞着的跟着最底下那只走。没有摞着的时候什么也不做。
    pub(crate) fn follow(&mut self) {
        for i in 0..self.list.len() {
            let mut at = self.list[i].on;
            if at == 0 {
                continue;
            }
            let (mut high, mut base) = (0.0, None);
            // 摞几只由配置定，最多爬遍全部生物（防着存档里互相摞成一圈）
            for _ in 0..self.list.len() {
                let Some(k) = self.find(at).filter(|&k| self.list[k].alive()) else { break };
                high += self.list[k].height();
                (base, at) = (Some((self.list[k].pos, self.list[k].yaw)), self.list[k].on);
                if at == 0 {
                    break;
                }
            }
            let m = &mut self.list[i];
            match base {
                Some((p, yaw)) => {
                    (m.pos, m.vel, m.fall, m.on_ground) = (p + DVec3::Y * high, DVec3::ZERO, 0.0, true);
                    let turn = (yaw - m.yaw + 180.0).rem_euclid(360.0) - 180.0;
                    m.yaw += turn * 0.3;
                    m.head = m.yaw;
                    (m.stride, m.stride_o) = (0.0, 0.0);
                }
                None => m.on = 0,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Stack;
    use crate::mob::Kind as Beast;

    #[test]
    fn what_can_be_carried() {
        let d = |n: &str| reg().default_of(n).expect(n);
        for n in ["chest", "furnace", "barrel", "hopper", "beehive", "oak_sign", "shulker_box", "dispenser", "campfire"] {
            assert!(movable(d(n), false, &Rules::default()), "{n}");
        }
        for n in ["stone", "red_bed", "oak_door", "oak_log", "grass_block", "moving_piston"] {
            assert!(!movable(d(n), false, &Rules::default()), "{n}");
        }
        // pickupAllBlocks、pickupUnbreakableBlocks；占几格的照旧不行
        let all = Rules { pickup_all_blocks: true, ..Default::default() };
        assert!(movable(d("stone"), false, &all) && !movable(d("oak_door"), false, &all) && !movable(d("bedrock"), false, &all));
        assert!(movable(d("bedrock"), true, &all) && movable(d("bedrock"), false, &Rules { pickup_unbreakable_blocks: true, ..all }));
        let full = BlockEntity { items: vec![Stack::named("stone", 64); 27], ..Default::default() };
        let light = Load::Block { id: d("chest"), inside: None, hive: None }.burden();
        let full = Load::Block { id: d("chest"), inside: Some(full), hive: None };
        let heavy = full.burden();
        assert!((light - 0.85).abs() < 1e-5 && (heavy - 0.55).abs() < 1e-5);
        // heavyTiles 关了固定 1 级（0.70），倍数照样乘，最多 4 级（0.25）
        let flat = Rules { heavy_tiles: false, ..Default::default() };
        assert!((full.burden_by(&flat, false) - 0.70).abs() < 1e-5);
        assert!((full.burden_by(&Rules { block_slowness_multiplier: 100.0, ..flat }, false) - 0.25).abs() < 1e-5);
    }

    #[test]
    fn piles_of_animals() {
        let mut m = Mobs::new(3);
        let p = DVec3::new(0.5, 64.0, 0.5);
        let cow = m.spawn(Beast::Cow, p, false, false);
        m.spawn(Beast::Chicken, p + DVec3::X, false, false);
        let hen = m.lift(1);
        assert_eq!(m.count(), 1);
        m.heap(hen, 0).unwrap();
        m.follow();
        assert!(m.list[1].on == cow && m.list[1].pos.y > 65.0);
        // 大的摞不到小的上面
        let big = m.lift(0);
        assert_eq!(m.list[0].on, 0);
        assert!(m.heap(big, 0).is_err());
    }
}
