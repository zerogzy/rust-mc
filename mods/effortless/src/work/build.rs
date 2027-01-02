//! 一批格子真做 / 预演（BlockStateUpdateOperation、BlockInteractOperation、BlockStateCopyOperation）。
//! 预演和真做走同一条路：预演用物品栏的一份拷贝、不写回世界；真做在一个 Edits 里做完再一次写回。

use super::{Done, Res, Strategy};
use glam::{DVec3, IVec3};
use modapi::PlayerItems;
use modapi::building::{sim, world};
use sim::Aabb;
use sim::item::{Slot, Stack};
use sim::place::{Edits, Use, dir_of};
use sim::player::{GameMode, Player};
use sim::rules::{can_harvest, mine_speed};
use sim::uses::{Did, Hand};
use world::blocks::{flag, reg};
use world::{AIR, BlockId};

use super::pattern::{Op, What};

/// 做事的玩家。
pub struct Who {
    pub creative: bool,
    pub spectator: bool,
    /// 工具留几点耐久不用。
    pub reserved: u16,
    pub strategy: Strategy,
    pub yaw: f32,
    pub pitch: f32,
    pub shift: bool,
    pub bbox: Aabb,
    pub eye: DVec3,
    pub hungry: bool,
}

impl Who {
    pub fn of(p: &Player, strategy: Strategy, reserved: u16, shift: bool) -> Self {
        Self {
            creative: p.mode == GameMode::Creative,
            spectator: p.mode == GameMode::Spectator,
            reserved,
            strategy,
            yaw: p.y_rot,
            pitch: p.x_rot,
            shift,
            bbox: p.bbox(),
            eye: p.pos + DVec3::Y * p.eye_height_target() as f64,
            hungry: p.can_eat(false),
        }
    }

    pub fn use_at(&self, op: &Op) -> Use {
        Use { pos: op.pos, face: dir_of(op.face), point: op.at, inside: op.inside, yaw: self.yaw, pitch: self.pitch, shift: self.shift }
    }
}

/// 物品从哪拿（Storage）：0..36 背包，36 副手。创造模式无限。
struct Storage {
    slots: [Slot; 37],
    infinite: bool,
}

impl Storage {
    fn count(&self, item: BlockId) -> u32 {
        self.slots.iter().flatten().filter(|s| s.id == item && s.no_content()).map(|s| s.count as u32).sum()
    }

    fn consume(&mut self, item: BlockId, mut n: u32) {
        if self.infinite {
            return;
        }
        for s in self.slots.iter_mut() {
            if n == 0 {
                break;
            }
            if let Some(st) = s.clone()
                && st.id == item
                && st.no_content()
            {
                let k = n.min(st.count as u32);
                *s = st.with(st.count - k as u8);
                n -= k;
            }
        }
    }

    /// 挖这格用哪把工具（findItemStack(isCorrectToolForDrops) 否则任意挖掘工具；都要剩的耐久比保留的多）。
    fn tool(&self, id: BlockId, reserved: u16) -> Option<usize> {
        let left = |s: &Stack|s.durability() > 0 && s.durability() - s.damage > reserved;
        let digger = |n: &str| ["_pickaxe", "_axe", "_shovel", "_hoe"].iter().any(|t| n.ends_with(t));
        let correct = |i: usize| self.slots[i].clone().filter(|s| left(s) && digger(s.name()) && can_harvest(Some(s.clone()), id) && mine_speed(Some(s.clone()), id) > 1.0);
        (0..37).find(|&i| correct(i).is_some()).or_else(|| (0..37).find(|&i| self.slots[i].clone().is_some_and(|s| left(&s) && digger(s.name()))))
    }
}

/// 放这个状态要几个物品（双层台阶两个）。
fn need(state: BlockId) -> u32 {
    let r = reg();
    if r.block(state).is("SlabBlock") && r.is(state, "type", "double") { 2 } else { 1 }
}

/// 这一批在世界里做（real）或者只是看看。返回每格结果；real 时顺带挖坏的工具名单（放声音用）。
pub fn run(ops: &[Op], who: &Who, inv: &mut PlayerItems, e: &mut Edits, real: bool) -> (Vec<Done>, bool) {
    let mut store = Storage { slots: inv.slots.clone(), infinite: who.creative };
    let hand_item = inv.selected_stack().map_or(AIR, |s| s.id);
    let mut out = Vec::with_capacity(ops.len());
    let mut broke_tool = false;
    for op in ops {
        let before = e.get(op.pos);
        let res = match op.what {
            What::Update(state) => update(op, state, before, who, hand_item, inv.selected, &mut store, e, real, &mut broke_tool),
            What::Interact => interact(op, before, who, &mut store, inv.selected, e, real),
            What::Copy => {
                if before == AIR {
                    Res::FailAir
                } else {
                    Res::Success
                }
            }
        };
        out.push(Done { op: *op, res, before });
    }
    if real {
        inv.slots = store.slots;
    }
    (out, broke_tool)
}

#[allow(clippy::too_many_arguments)]
fn update(op: &Op, state: Option<BlockId>, world: BlockId, who: &Who, hand_item: BlockId, selected: usize, store: &mut Storage, e: &mut Edits, real: bool, broke_tool: &mut bool) -> Res {
    if who.spectator {
        return Res::FailGameMode;
    }
    let Some(state) = state else { return Res::FailNull };
    if world == AIR && state == AIR {
        return Res::FailAir;
    }
    if !e.world.height().contains(op.pos.y) {
        return Res::FailHeight;
    }
    let r = reg();
    let placing = state != AIR;
    if placing {
        let ok = match who.strategy {
            Strategy::Disabled => e.can_replace(hand_item, who.use_at(op)),
            Strategy::BlocksAndAir => true,
            Strategy::BlocksOnly => world != AIR,
            Strategy::OffhandOnly => match store.slots[36].clone() {
                None => world != AIR,
                Some(off) => world != AIR && r.item_id(world) == Some(off.id),
            },
        };
        if !ok {
            return Res::FailReplaceRule;
        }
    }
    // 先拆掉原来的
    if world != AIR {
        if !who.creative && r.block(world).hardness < 0.0 {
            return Res::FailReplaceFlags;
        }
        let proper = !who.creative && !r.state(world).flag(flag::REPLACEABLE);
        let tool = if proper {
            match store.tool(world, who.reserved) {
                Some(i) => Some(i),
                None => return Res::FailTool,
            }
        } else {
            None
        };
        // 放的东西不够就别拆了
        if placing && !who.creative && r.item_id(state).is_none_or(|it| store.count(it) < need(state)) {
            return Res::FailItems;
        }
        // 能直接盖掉的不挑工具，真做时用手上拿着的（`destroyBlockInternal` 的 `itemInHand`）
        let tool = tool.or((real && !who.creative).then_some(selected));
        let t = tool.and_then(|i| store.slots[i].clone());
        if real {
            e.dig_quiet(op.pos, t, who.creative);
            if e.get(op.pos) != AIR && !r.state(e.get(op.pos)).flag(flag::REPLACEABLE) {
                return Res::FailUnknown;
            }
        }
        // 真做时照这把工具自己的（`ItemStack.mineBlock`），预演一律算 1（`miningTool.damage(1)`）
        if let Some(i) = tool
            && let Some(s) = store.slots[i].clone().filter(|s| s.durability() > 0)
            && let n @ 1.. = if real { sim::item::damage_per_block(&s, world) } else { 1 }
        {
            store.slots[i] = e.lv.wear(s, n);
            *broke_tool |= store.slots[i].is_none();
        }
    }
    if !placing {
        return Res::Success;
    }
    let Some(item) = r.item_id(state) else { return Res::FailItems };
    if !who.creative && store.count(item) < need(state) {
        return Res::FailItems;
    }
    store.consume(item, need(state));
    if !real {
        return Res::Consume;
    }
    e.put_placed(op.pos, state);
    Res::Success
}

fn interact(op: &Op, world: BlockId, who: &Who, store: &mut Storage, selected: usize, e: &mut Edits, real: bool) -> Res {
    if who.spectator {
        return Res::FailGameMode;
    }
    if world == AIR {
        return Res::FailAir;
    }
    let held = store.slots[selected].clone();
    if let Some(s) = &held
        && s.durability() > 0
        && s.durability() - s.damage <= who.reserved
    {
        return Res::FailInteractTool;
    }
    if !real {
        return Res::Consume;
    }
    let mut slot = held.clone();
    let mut hand = Hand { held: &mut slot, creative: who.creative, hungry: who.hungry, ate: None, eye: who.eye, give: Vec::new(), hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (sim::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
    let u = who.use_at(&Op { pos: op.pos, ..*op });
    let mut d = if who.shift && held.is_some() { Did::Pass } else { e.use_block(&u, &mut hand) };
    if d == Did::Pass && hand.held.is_some() {
        d = e.use_item_on(&u, &mut hand);
    }
    let give = std::mem::take(&mut hand.give);
    store.slots[selected] = slot;
    for s in give {
        // 换出来的东西放进空格；放不下就掉在脚边
        let mut left = Some(s);
        for t in store.slots[..36].iter_mut() {
            if let Some(g) = left {
                let n = sim::item::put(t, g.clone());
                left = g.with(n);
            }
        }
        if let Some(g) = left {
            e.lv.events.push(sim::level::Event::Pop { pos: op.pos, stack: g });
        }
    }
    if d == Did::Pass { Res::FailUnknown } else { Res::Success }
}

/// playSoundInBatch：一批里会出声的格子 (种类, 方块状态, 响几下)。种类 0 拆 / 2 放 / 3 敲 / 4 失败。
/// 照原版：按顺序收，凑满 4 种就停；“拆掉”的格子画的是原来的方块，所以原版走的是放置声那一支。
pub fn sounds(done: &[Done]) -> Vec<(usize, BlockId, u32)> {
    let mut list: Vec<(usize, BlockId, u32)> = Vec::new();
    for d in done {
        if list.len() >= 4 {
            break;
        }
        let Some(shown) = d.shown() else { continue };
        let ok = d.res.ok();
        let k = match d.op.what {
            What::Update(_) if shown != AIR => if ok { 2 } else { 4 },
            What::Update(_) => if ok { 0 } else { 4 },
            What::Interact => if ok { 3 } else { 4 },
            What::Copy => 3,
        };
        match list.iter_mut().find(|e| e.0 == k && e.1 == shown) {
            Some(e) => e.2 += 1,
            None => list.push((k, shown, 1)),
        }
    }
    for e in &mut list {
        e.2 = (e.2 / 2).min(4) + 1;
    }
    list
}

/// 外框。
pub fn span(list: impl Iterator<Item = IVec3>) -> Option<(IVec3, IVec3)> {
    list.fold(None, |acc, p| Some(acc.map_or((p, p), |(a, b): (IVec3, IVec3)| (a.min(p), b.max(p)))))
}
