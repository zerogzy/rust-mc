//! 掉落物（ItemEntity，照原版 26.3）。画法和方块粒子在 `entities.rs`。
//!
//! - Block.popResource：方块中心 ±0.25 随机，往下挪半个实体高（0.125）；初速 (±0.1, 0.2, ±0.1)；拾取冷却 10 刻；
//! - tick：重力 0.04；在地上且水平几乎不动时每 4 刻才动一次；摩擦 水平 0.98（着地 × 方块滑度 0.6）、竖直 0.98；
//!   着地往下的速度反弹 × −0.5；每 2 / 40 刻和附近同种掉落物合并；6000 刻消失；
//! - 玩家碰撞箱外扩 (1, 0.5, 1) 碰到、冷却结束、物品栏放得下 → 捡起（声音由本地一侧放）。

use glam::{DVec3, IVec3};
use sim::collide::{Aabb, Blocks, Ctx, collect, collide_with_shapes};
use world::blocks::reg;

use crate::inventory::{Inventory, Stack};

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    pub fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn d(&mut self) -> f64 {
        self.f() as f64
    }
    /// 正态分布。
    pub fn normal(&mut self) -> f64 {
        (-2.0 * self.d().max(1e-6).ln()).sqrt() * (std::f64::consts::TAU * self.d()).cos()
    }
}

/// Entity.move 的简化版（只和方块碰撞）：返回 (实际位移, 着地, 水平 x 撞了, 水平 z 撞了)。
pub fn move_box(w: &impl Blocks, bb: &Aabb, m: DVec3) -> (DVec3, bool, bool, bool) {
    move_with(w, bb, m, |_, _| {})
}

/// 同 [`move_box`]，`more` 再放进去几面墙（世界边界；粒子不看它）。
fn move_with(w: &impl Blocks, bb: &Aabb, m: DVec3, more: impl FnOnce(&Aabb, &mut Vec<Aabb>)) -> (DVec3, bool, bool, bool) {
    let mut boxes = Vec::new();
    let reach = bb.expand_towards(m);
    collect(w, &reach, Ctx::default(), &mut boxes);
    more(&reach, &mut boxes);
    let r = collide_with_shapes(m, bb, &boxes);
    let on_ground = m.y != r.y && m.y < 0.0;
    (r, on_ground, m.x != r.x, m.z != r.z)
}

/// 碰箱压着传送带没有（Entity.checkInsideBlocks 的范围）。
pub fn on_belt(w: &impl Blocks, bb: &Aabb) -> bool {
    let b = bb.deflate(1.0e-5);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
    (lo.x..=hi.x).any(|x| (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| sim::tech::conveyor::touches(w.block(x, y, z)))))
}

pub struct ItemEntity {
    pub pos: DVec3,
    pub old: DVec3,
    pub delta: DVec3,
    pub stack: Stack,
    pub age: u32,
    pub pickup_delay: u32,
    pub bob_offs: f32,
    pub on_ground: bool,
    pub id: u32,
    pub tick_count: u32,
    /// 正被捡起：飞向玩家的动画（ItemPickupParticle，3 刻）。
    pub picked: Option<u32>,
    crossed: bool,
    /// 这一刻挪完碰到了传送带：还没乘的摩擦（地面摩擦系数），等传送带改完速度再乘（Entity.move 里 checkInsideBlocks 在摩擦前）。
    pub on_belt: Option<f64>,
    /// 上一刻的 y。
    pub old_y: f64,
    pub fall: f32,
    /// PreventRemoteMovement：传送带上别被磁铁吸。
    pub no_magnet: bool,
    /// 分流带给它定的方向（persistentData conveyorDir）。
    pub split: Vec<(glam::IVec3, u8)>,
    /// 溜槽（chutePos / chuteTime / chuteGlitched）。
    pub chute: (Option<glam::IVec3>, u64, u64),
    /// 电磁铁（magnet_source = 哪个磁铁在吸、magnet_last_pulled = 吸到跟前那刻的 tickCount）。
    pub magnet: (Option<glam::IVec3>, u32),
}

const ITEM_W: f64 = 0.25;
const ITEM_H: f64 = 0.25;

impl ItemEntity {
    pub fn bbox(&self) -> Aabb {
        Aabb::at_feet(self.pos, ITEM_W, ITEM_H)
    }

    pub fn pos_at(&self, pt: f64) -> DVec3 {
        self.old.lerp(self.pos, pt)
    }

    fn new(id: u32, pos: DVec3, delta: DVec3, stack: Stack, pickup_delay: u32, bob_offs: f32) -> Self {
        ItemEntity { pos, old: pos, delta, stack, age: 0, pickup_delay, bob_offs, on_ground: false, id, tick_count: 0, picked: None, crossed: false, on_belt: None, old_y: pos.y, fall: 0.0, no_magnet: false, split: Vec::new(), chute: (None, 0, 0), magnet: (None, 0) }
    }

    /// 客户端的副本：上下浮动的相位由编号算，不发（openspec 变更 entity-sync D5）。
    pub fn replica(id: u32, pos: DVec3, stack: Stack, age: u32) -> Self {
        let phase = id.wrapping_mul(0x9E37_79B9) as f32 / u32::MAX as f32 * std::f32::consts::TAU;
        Self { age, ..Self::new(id, pos, DVec3::ZERO, stack, 0, phase) }
    }

    /// 副本自己走一刻，和 [`Drops::drift`] 里那一只一样，除了寿命；传送带、磁铁这些推它的不算
    /// （openspec 变更 net-entity-pace）。
    pub fn replay(&mut self, w: &impl Blocks, border: &sim::border::Bounds) {
        self.old = self.pos;
        if !w.column_loaded(self.pos.x.floor() as i32, self.pos.z.floor() as i32) {
            return;
        }
        self.tick_count += 1;
        self.on_belt = None;
        self.fly(w, border);
        if let Some(f) = self.on_belt.take() {
            self.rub(f);
        }
    }

    /// 按速度走一步、改速度。压着传送带的摩擦还没乘，记在 `on_belt` 里。
    fn fly(&mut self, w: &impl Blocks, border: &sim::border::Bounds) {
        // 水、岩浆里漂着（ItemEntity.setUnderwaterMovement / setUnderLavaMovement），顺着水流走
        let cell = self.pos.floor().as_ivec3();
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        let wet = sim::fluid::fluid_of(get(cell)).filter(|_| cell.y as f64 + sim::fluid::height(&get, cell) as f64 - self.pos.y > 0.1);
        if let Some(f) = wet {
            let k = if f.lava() { 0.95 } else { 0.99 };
            self.delta.x *= k;
            self.delta.z *= k;
            if self.delta.y < 0.06 {
                self.delta.y += 5.0e-4;
            }
            self.delta += sim::fluid::flow(&get, cell) * if f.lava() { 0.007 / 3.0 } else { 0.014 };
        } else {
            self.delta.y -= 0.04;
        }
        let hd = self.delta.x * self.delta.x + self.delta.z * self.delta.z;
        if self.on_ground && hd <= 1e-5 && (self.tick_count + self.id) % 4 != 0 {
            return;
        }
        let (m, ground, hx, hz) = move_with(w, &self.bbox(), self.delta, |reach, out| border.walls(self.pos, reach, out));
        let before = self.pos.floor();
        self.pos += m;
        self.crossed = self.pos.floor() != before;
        if hx {
            self.delta.x = 0.0;
        }
        if hz {
            self.delta.z = 0.0;
        }
        if m.y != self.delta.y {
            // Block.updateEntityMovementAfterFallOn：竖直速度清零
            self.delta.y = 0.0;
        }
        self.on_ground = ground;
        if self.on_ground {
            self.fall = 0.0;
        } else if m.y < 0.0 {
            self.fall -= m.y as f32;
        }
        let below = (self.pos - DVec3::new(0.0, 0.999_999, 0.0)).floor().as_ivec3();
        let f = if self.on_ground { reg().block(w.block(below.x, below.y, below.z)).friction as f64 * 0.98 } else { 0.98 };
        // 压着传送带：先让传送带改速度（camera 的 belt_items），摩擦那时候再乘
        if on_belt(w, &self.bbox()) {
            self.on_belt = Some(f);
        } else {
            self.rub(f);
        }
    }

    /// 摩擦和着地反弹。
    fn rub(&mut self, f: f64) {
        self.delta.x *= f;
        self.delta.y *= 0.98;
        self.delta.z *= f;
        if self.on_ground && self.delta.y < 0.0 {
            self.delta.y *= -0.5;
        }
    }
}

pub struct Drops {
    pub list: Vec<ItemEntity>,
    pub rng: Rng,
    ids: sim::ids::Ids,
}

impl Drops {
    pub fn new() -> Self {
        Self { list: Vec::new(), rng: Rng::new(0x9E37_79B9_7F4A_7C15), ids: Default::default() }
    }

    /// 和 `other` 里的不重号。放东西进来之前调。
    pub fn share_ids(&mut self, other: &Drops) {
        self.ids = other.ids.share();
    }

    /// Block.popResource（生存破坏方块掉落）。
    pub fn pop_resource(&mut self, pos: IVec3, stack: Stack) {
        let r = &mut self.rng;
        let mut nd = |a: f64, b: f64| a + r.d() * (b - a);
        let p = DVec3::new(pos.x as f64 + 0.5 + nd(-0.25, 0.25), pos.y as f64 + 0.5 + nd(-0.25, 0.25) - ITEM_H / 2.0, pos.z as f64 + 0.5 + nd(-0.25, 0.25));
        let delta = DVec3::new(self.rng.d() * 0.2 - 0.1, 0.2, self.rng.d() * 0.2 - 0.1);
        self.spawn_item(p, delta, stack, 10);
    }

    pub fn spawn_item(&mut self, pos: DVec3, delta: DVec3, stack: Stack, pickup_delay: u32) {
        let bob_offs = self.rng.f() * std::f32::consts::PI * 2.0;
        self.list.push(ItemEntity::new(self.ids.next(), pos, delta, stack, pickup_delay, bob_offs));
    }

    /// Player.die → Inventory.dropAll：往四周随便撒。
    /// 起点 `pos` 是死的那一刻玩家眼睛下 0.3 处（`sim::level::Event::Scatter` 带着，处理时玩家可能已经重生了）。
    pub fn scatter_from(&mut self, pos: DVec3, stack: Stack) {
        let (k, a) = (self.rng.d() * 0.5, self.rng.d() * std::f64::consts::TAU);
        self.spawn_item(pos, DVec3::new(-a.sin() * k, 0.2, a.cos() * k), stack, 40);
    }

    /// Player.drop（Q / Ctrl+Q / 界面里丢出）：从眼睛下 0.3 处朝视线扔出，拾取冷却 40。
    pub fn throw(&mut self, p: &sim::player::Player, stack: Stack) {
        let eye_y = p.pos.y + p.eye_height_target() as f64;
        let pos = DVec3::new(p.pos.x, eye_y - 0.3, p.pos.z);
        let (yaw, pitch) = ((p.y_rot as f64).to_radians(), (p.x_rot as f64).to_radians());
        let dir = self.rng.d() * std::f64::consts::PI * 2.0;
        let p2 = 0.02 * self.rng.d();
        let (r1, r2) = (self.rng.d(), self.rng.d());
        let delta = DVec3::new(
            -yaw.sin() * pitch.cos() * 0.3 + dir.cos() * p2,
            -pitch.sin() * 0.3 + 0.1 + (r1 - r2) * 0.1,
            yaw.cos() * pitch.cos() * 0.3 + dir.sin() * p2,
        );
        self.spawn_item(pos, delta, stack, 40);
    }

    /// 每游戏刻：移动、合并、拾取。返回这一刻捡起来的东西在哪（播声音用）。
    /// `p` 是玩家（碰撞箱、捡起事件里的玩家，mod-interaction-events design.md D7）。
    pub fn tick(&mut self, w: &impl crate::access::EditWorld, p: &sim::player::Player, player_alive: bool, inv: &mut Inventory, lv: &mut sim::level::Level, infinite: bool) -> Vec<DVec3> {
        self.drift(w, &lv.border.bounds());
        let picked = if player_alive { self.pick_up(w, p, inv, lv, infinite) } else { Vec::new() };
        self.sweep(lv);
        picked
    }

    /// 一刻的前一半：移动、合并。有几个玩家时也只走一遍。
    pub(crate) fn drift(&mut self, w: &impl crate::access::EditWorld, border: &sim::border::Bounds) {
        let void = w.height().void();
        for it in &mut self.list {
            // 所在的列还没加载：原地等着（不然读档时会掉进虚空）
            if !w.column_loaded(it.pos.x.floor() as i32, it.pos.z.floor() as i32) {
                it.old = it.pos;
                continue;
            }
            // 掉出世界的不留（Entity.checkBelowWorld）
            if it.pos.y < void {
                it.stack.count = 0;
                continue;
            }
            it.old = it.pos;
            it.old_y = it.pos.y;
            it.tick_count += 1;
            it.crossed = false;
            it.on_belt = None;
            if let Some(t) = &mut it.picked {
                *t += 1;
                continue;
            }
            if it.pickup_delay > 0 && it.pickup_delay != 32767 {
                it.pickup_delay -= 1;
            }
            it.fly(w, border);
            it.age += 1;
        }
        // 合并（ItemEntity.mergeWithNeighbours：周围 0.5 格，同种、合起来不超过 64）
        let n = self.list.len();
        let loaded = |it: &ItemEntity| w.column_loaded(it.pos.x.floor() as i32, it.pos.z.floor() as i32);
        for i in 0..n {
            let period = if self.list[i].crossed { 2 } else { 40 };
            if self.list[i].picked.is_some() || self.list[i].stack.count >= self.list[i].stack.max() || (self.list[i].tick_count % period) != 0 || !loaded(&self.list[i]) {
                continue;
            }
            for j in 0..n {
                if i == j || self.list[j].picked.is_some() || self.list[j].stack.count == 0 || self.list[i].stack.count == 0 {
                    continue;
                }
                let (a, b) = (self.list[i].bbox().inflate(DVec3::new(0.5, 0.0, 0.5)), self.list[j].bbox());
                if !a.intersects(&b) || !self.list[i].stack.same(&self.list[j].stack) || !loaded(&self.list[j]) {
                    continue;
                }
                let total = self.list[i].stack.count as u32 + self.list[j].stack.count as u32;
                if total > self.list[i].stack.max() as u32 {
                    continue;
                }
                // 少的并进多的里。
                let (keep, gone) = if self.list[i].stack.count >= self.list[j].stack.count { (i, j) } else { (j, i) };
                self.list[keep].stack.count = total as u8;
                self.list[keep].pickup_delay = self.list[keep].pickup_delay.max(self.list[gone].pickup_delay);
                self.list[keep].age = self.list[keep].age.min(self.list[gone].age);
                self.list[gone].stack.count = 0;
            }
        }
    }

    /// 一个玩家拾取（Player.aiStep → touch → ItemEntity.playerTouch）。
    pub(crate) fn pick_up(&mut self, w: &impl crate::access::EditWorld, p: &sim::player::Player, inv: &mut Inventory, lv: &mut sim::level::Level, infinite: bool) -> Vec<DVec3> {
        crate::bus::nearby_items(self, lv, w, p, inv);
        let mut picked = Vec::new();
        let reach = p.bbox().inflate(DVec3::new(1.0, 0.5, 1.0));
        // 捡起事件（mod-interaction-events D7，照 NeoForge ItemEntity.playerTouch）：碰到了就先问 Pre，延迟没到也问
        let ask = lv.hooks.has::<sim::hooks::ItemEntityPickupPre>();
        for it in &mut self.list {
            if it.picked.is_some() || it.stack.count == 0 || !ask && it.pickup_delay > 0 || !reach.intersects(&it.bbox()) {
                continue;
            }
            let (before, original) = (it.stack.count, it.stack.clone());
            let mut kept = before;
            if ask {
                let (can, rest) = crate::bus::pickup_pre(lv, w, p, inv, it.stack.clone(), it.pickup_delay);
                // 处理器拿走了一部分
                kept = rest;
                let stays = match can {
                    sim::hooks::TriState::False => true,
                    sim::hooks::TriState::Default => it.pickup_delay > 0,
                    _ => false,
                };
                if stays {
                    it.stack.count = kept;
                    continue;
                }
            }
            let left = match it.stack.with(kept) {
                Some(rest) => inv.add(rest, infinite),
                None => 0,
            };
            if left < before {
                picked.push(it.pos);
                if left == 0 {
                    it.picked = Some(0);
                } else {
                    it.stack.count = left;
                }
                crate::bus::pickup_post(lv, w, p, inv, original.clone(), crate::inventory::Stack { count: left, ..original });
            }
        }
        picked
    }

    /// 一刻的末尾：没了的、放太久的收走。
    pub(crate) fn sweep(&mut self, lv: &sim::level::Level) {
        // 模组能让自己的东西多待一会儿（`getEntityLifespan`）
        let span = |s: &crate::inventory::Stack| sim::item_behavior::of(s.id).map_or(6000, |b| b.entity_lifespan(s, lv));
        self.list.retain(|it| it.stack.count > 0 && (it.age < 6000 || it.age < span(&it.stack).max(0) as u32) && it.picked.is_none_or(|t| t < 3));
    }
}
