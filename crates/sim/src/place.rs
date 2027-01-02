// 移植 Horizon 833aa39ae crates/horizon-world/src/level/{update,hooks,redstone}.rs。
// 改动：三阶段更新和阶梯线复用 Edits 的写回与预算，按 26.3 传递标志、深度和本地行为回调。
//! 方块怎么放、邻居变了怎么跟着变、什么情况下站不住，以及空手右键（开门、拉杆……）。
//!
//! 全部照原版 26.3：BlockItem.place / BlockPlaceContext、各方块类的 getStateForPlacement、canBeReplaced、
//! canSurvive、updateShape、setPlacedBy、useWithoutItem。按原版类名分派（world::blocks 里存了类名链）。
//! 站不住要晚一两刻才掉的（甘蔗、仙人掌、脚手架……）在 crumble.rs。

use crate::collide::Aabb;
use crate::level::{Level, View};
use glam::{DVec3, IVec3};
use world::blocks::{Block, DIR_NAMES, DIR_VEC, Support, flag, opposite, reg};
use world::{AIR, BlockId, LevelHeight};

pub const E: usize = 0;
pub const W: usize = 1;
pub const UP: usize = 2;
pub const DOWN: usize = 3;
pub const S: usize = 4;
pub const N: usize = 5;
/// 一个 `Edits` 里最多执行几条事件交出的命令（design.md D6）。
pub const MAX_CMDS: u32 = 100_000;
pub(crate) const HORIZONTAL: [usize; 4] = [N, E, S, W];
/// 邻居更新的顺序（BlockBehaviour.UPDATE_SHAPE_ORDER）。
pub(crate) const UPDATE_ORDER: [usize; 6] = [W, E, N, S, DOWN, UP];

pub fn vec(d: usize) -> IVec3 {
    IVec3::from(DIR_VEC[d])
}

/// 放下 `state` 时另一半的位置和状态：床的床头（`BedBlock.setPlacedBy`）、门和双格植物的上半（`DoorBlock`、
/// `DoublePlantBlock.setPlacedBy`）；别的方块是 None。`put_placed` 和放置事件的快照（vanilla-parity design.md D8）共用。
pub fn other_half(p: IVec3, state: BlockId) -> Option<(IVec3, BlockId)> {
    let b = reg().block(state);
    if b.is("AbstractBedBlock") {
        Some((p + vec(facing_of(state)), with(state, "part", "head")))
    } else if b.is("DoorBlock") || b.is("DoublePlantBlock") {
        Some((p + vec(UP), with(state, "half", "upper")))
    } else {
        None
    }
}

pub fn dir_of(n: IVec3) -> usize {
    (0..6).find(|&d| vec(d) == n).unwrap_or(UP)
}

pub fn cw(d: usize) -> usize {
    match d {
        N => E,
        E => S,
        S => W,
        W => N,
        _ => d,
    }
}

pub fn ccw(d: usize) -> usize {
    opposite(cw(d))
}

pub(crate) fn axis(d: usize) -> usize {
    d / 2
}

pub(crate) fn horizontal(d: usize) -> bool {
    axis(d) != 1
}

pub fn dir_named(s: &str) -> usize {
    DIR_NAMES.iter().position(|n| *n == s).unwrap_or(N)
}

/// Direction.fromYRot。
pub fn from_yaw(yaw: f32) -> usize {
    [S, W, N, E][((yaw as f64 / 90.0 + 0.5).floor() as i64 & 3) as usize]
}

fn yaw_of(d: usize) -> f32 {
    match d {
        S => 0.0,
        W => 90.0,
        N => 180.0,
        _ => 270.0,
    }
}

/// RotationSegment.convertToSegment：16 个方向。
pub(crate) fn segment(deg: f32) -> &'static str {
    const NAMES: [&str; 16] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"];
    NAMES[((deg * 16.0 / 360.0 + 0.5).floor() as i64 & 15) as usize]
}

/// Direction.orderedByNearest。
pub(crate) fn nearest(yaw: f32, pitch: f32) -> [usize; 6] {
    let (p, y) = (pitch.to_radians(), -yaw.to_radians());
    let (ps, pc, ys, yc) = (p.sin(), p.cos(), y.sin(), y.cos());
    let (xy, ym, zy) = (ys.abs(), ps.abs(), yc.abs());
    let (xm, zm) = (xy * pc, zy * pc);
    let ax = if ys > 0.0 { E } else { W };
    let ay = if ps < 0.0 { UP } else { DOWN };
    let az = if yc > 0.0 { S } else { N };
    let mk = |a: usize, b: usize, c: usize| [a, b, c, opposite(c), opposite(b), opposite(a)];
    if xy > zy {
        if ym > xm {
            mk(ay, ax, az)
        } else if zm > ym {
            mk(ax, az, ay)
        } else {
            mk(ax, ay, az)
        }
    } else if ym > zm {
        mk(ay, az, ax)
    } else if xm > ym {
        mk(az, ax, ay)
    } else {
        mk(az, ay, ax)
    }
}

/// 右键那一下的全部信息（UseOnContext）。
#[derive(Clone, Copy, Debug)]
pub struct Use {
    pub pos: IVec3,
    /// 点中的面。
    pub face: usize,
    pub point: DVec3,
    pub inside: bool,
    pub yaw: f32,
    pub pitch: f32,
    pub shift: bool,
}

/// BlockPlaceContext。
#[derive(Clone, Copy)]
pub(crate) struct Ctx {
    pub(crate) u: Use,
    /// 真正要放的位置。
    pub(crate) pos: IVec3,
    replace_clicked: bool,
    /// 手里的物品（方块默认状态）。
    item: BlockId,
}

impl Ctx {
    pub(crate) fn facing(&self) -> usize {
        from_yaw(self.u.yaw)
    }

    /// 只看视线、不管点的是哪一面（`getNearestLookingDirection`，单数的那个）。
    fn nearest_look(&self) -> usize {
        nearest(self.u.yaw, self.u.pitch)[0]
    }

    /// 点的不是能替换的方块时，点到的那一面排最前（`getNearestLookingDirections`）。
    pub(crate) fn looking(&self) -> [usize; 6] {
        let mut d = nearest(self.u.yaw, self.u.pitch);
        if !self.replace_clicked {
            let first = opposite(self.u.face);
            let i = d.iter().position(|&x| x == first).unwrap_or(0);
            d[..=i].rotate_right(1);
        }
        d
    }

    /// replacingClickedOnBlock。
    pub(crate) fn replaces_clicked(&self) -> bool {
        self.replace_clicked
    }

    /// 点在格子上半截。
    fn upper(&self) -> bool {
        self.u.point.y - self.pos.y as f64 > 0.5
    }
}

/// 一批还没写回世界的改动。读的时候先看自己改过的。
pub struct Edits<'a> {
    pub world: &'a dyn View,
    pub lv: &'a mut Level,
    /// `world.height()`，每次读方块都要看，存一份。
    pub(crate) height: LevelHeight,
    map: world::fast::Map<IVec3, BlockId>,
    order: Vec<IVec3>,
    pub(crate) budget: u32,
    /// 显式写入会重置剩余深度，另计整条调用链上尚未结束的三阶段。
    shape_depth: u32,
    in_indirect: bool,
    /// 正在被带衰减的爆炸炸：爆炸的威力（mod-recipes-loot design.md D5）。
    pub(crate) blast: Option<f32>,
    /// 创造模式拆两格的方块：另一半不掉东西。
    pub quiet: Option<u16>,
    /// 放方块时那一下（探照灯放下时看朝向）。
    pub placer_use: Option<Use>,
    /// 正在拆多方块（拆的时候换掉别的格子不再连锁）。
    pub(crate) ie_undo: bool,
    /// 正在问这些接线器网里要多少电（getVisibleNetworkDemand 防绕圈）。
    pub(crate) querying: Vec<IVec3>,
    /// 正在执行第几层事件交出的命令（0 = 不在执行命令；玩家的一次操作直接引起的事件是第 1 层）。
    pub(crate) depth: u8,
    /// 这次操作已经警告过命令嵌套太深了。
    pub(crate) warned: bool,
    /// 这批改动里已经执行了几条事件命令（总数上限 `MAX_CMDS`）。
    pub(crate) spent: u32,
    /// 模组方块 `set_block` 的标志位（`crate::behavior::UPDATE_*`），`changed` 里看；平常是 `UPDATE_ALL`。
    pub(crate) set_flags: u32,
    /// 右键处理里模组方块行为要打开的界面（`BlockCtx::open_container`、`open_menu`），`mod_use` 取走。
    pub(crate) open_menu: Option<crate::uses::Menu>,
    /// 右键处理里要骑上的实体和它的位置（`BlockCtx::ride`），`mod_use` 取走。
    pub(crate) ride: Option<(i32, glam::DVec3)>,
    /// 有人摔在模组方块上：里层是方块让他坐哪（`fall_on` 里的 `BlockCtx::sit`），外层 None 是没在摔。
    pub(crate) fell: Option<Option<(glam::DVec3, Option<f32>)>>,
    /// 正在右键模组方块的那只手（compat-bridge）。
    pub(crate) using: Option<crate::behavior::Using>,
    /// 哪个玩家在动手（实体编号，0 = 不是玩家）：他点着的 TNT 记在他名下。
    pub by: u32,
}

/// 处理器看到的世界：先看这批改过的。
impl View for Edits<'_> {
    fn block(&self, p: IVec3) -> BlockId {
        self.get(p)
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        self.world.light(p)
    }
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        self.world.loaded(cx, cz)
    }
    fn height(&self) -> LevelHeight {
        self.height
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        self.world.roof(x, z)
    }
    fn climate(&self, x: i32, z: i32) -> world::climate::Climate {
        self.world.climate(x, z)
    }
    fn biome_at(&self, p: IVec3) -> Option<world::BiomeKey> {
        self.world.biome_at(p)
    }
    fn biome_data(&self) -> Option<&std::sync::Arc<world::biome::Biomes>> {
        self.world.biome_data()
    }
    fn spawn_boxes(&self, cx: i32, cz: i32) -> &[world::biome::SpawnBox] {
        self.world.spawn_boxes(cx, cz)
    }
    fn is_biome(&self, p: IVec3, name: &str) -> Option<bool> {
        self.world.is_biome(p, name)
    }
}

/// 从座位上下来站哪：前、右、左、后，哪边有地方站就去哪。
pub fn stand_up(get: &dyn Fn(IVec3) -> BlockId, seat: IVec3, f: usize, fits: &dyn Fn(DVec3) -> bool) -> Option<DVec3> {
    for d in [f, cw(f), ccw(f), opposite(f)] {
        let q = seat + vec(d);
        let floor = reg().collision(get(q)).iter().map(|b| b[4]).fold(0.0f32, f32::max) as f64;
        let v = q.as_dvec3() + DVec3::new(0.5, floor, 0.5);
        if floor < 1.0 && fits(v) {
            return Some(v + DVec3::Y * 0.01);
        }
    }
    None
}

pub(crate) fn is(id: BlockId, class: &str) -> bool {
    reg().block(id).is(class)
}

pub(crate) fn named(id: BlockId, name: &str) -> bool {
    reg().block(id).name == name
}

pub(crate) fn tag(id: BlockId, t: &str) -> bool {
    reg().tag(id, t)
}

pub fn facing_of(id: BlockId) -> usize {
    dir_named(reg().get(id, "facing").unwrap_or("north"))
}

pub(crate) fn with(id: BlockId, p: &str, v: &str) -> BlockId {
    reg().with(id, p, v)
}

pub(crate) fn withb(id: BlockId, p: &str, v: bool) -> BlockId {
    reg().with_bool(id, p, v)
}

pub(crate) fn face(id: BlockId, d: usize) -> BlockId {
    with(id, "facing", DIR_NAMES[d])
}

pub(crate) fn on(id: BlockId, p: &str) -> bool {
    reg().is(id, p, "true")
}

pub(crate) fn base(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or(AIR)
}

/// 属性的下一个值（BlockState.cycle；导出时默认值被挪到了第一位，所以按数字大小或布尔来转）。
pub(crate) fn cycle_num(id: BlockId, p: &str, max: u32, min: u32) -> BlockId {
    let v: u32 = reg().get(id, p).and_then(|v| v.parse().ok()).unwrap_or(min);
    with(id, p, &(if v >= max { min } else { v + 1 }).to_string())
}

pub fn num(id: BlockId, p: &str) -> u32 {
    reg().get(id, p).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// 某个面的形状有没有盖满 [a0,a1]×[b0,b1]（两个轴按 x<y<z 的顺序去掉朝向那个轴）。
pub(crate) fn face_covers(id: BlockId, d: usize, r: [f32; 4]) -> bool {
    let boxes = reg().collision(id);
    let ax = axis(d);
    let (u, v) = match ax {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let touch = |b: &[f32; 6]| if d % 2 == 0 { b[ax + 3] > 0.9999 } else { b[ax] < 0.0001 };
    for i in 0..16 {
        for j in 0..16 {
            let (a, b) = ((i as f32 + 0.5) / 16.0, (j as f32 + 0.5) / 16.0);
            if a < r[0] || a > r[1] || b < r[2] || b > r[3] {
                continue;
            }
            if !boxes.iter().any(|q| touch(q) && a > q[u] && a < q[u + 3] && b > q[v] && b < q[v + 3]) {
                return false;
            }
        }
    }
    true
}

pub(crate) fn face_full(id: BlockId, d: usize) -> bool {
    face_covers(id, d, [0.0, 1.0, 0.0, 1.0])
}

/// Block.isExceptionForConnection。
pub(crate) fn no_connect(id: BlockId) -> bool {
    is(id, "LeavesBlock") || ["barrier", "carved_pumpkin", "jack_o_lantern", "melon", "pumpkin"].contains(&reg().block(id).name) || tag(id, "shulker_boxes")
}

pub(crate) fn gate_connects(id: BlockId, d: usize) -> bool {
    is(id, "FenceGateBlock") && axis(facing_of(id)) == axis(cw(d))
}

pub(crate) fn is_rail(id: BlockId) -> bool {
    is(id, "BaseRailBlock")
}

pub(crate) fn conductor(id: BlockId) -> bool {
    reg().state(id).flag(flag::CONDUCTOR)
}

/// 红石线往 `d`（None = 上下）会不会连过去。
fn wire_connects(id: BlockId, d: Option<usize>) -> bool {
    let b = reg().block(id);
    if b.name == "redstone_wire" {
        return true;
    }
    if b.is("RepeaterBlock") {
        return d.is_some_and(|d| axis(facing_of(id)) == axis(d));
    }
    if b.is("ObserverBlock") {
        return d == Some(facing_of(id));
    }
    // IEEntityBlock.canConnectRedstone → IRedstoneOutput.canConnectRedstone(side)
    match crate::tech::tk(id) {
        crate::tech::Tk::Breaker { rs: false } => return true,
        crate::tech::Tk::Rs(crate::tech::Rs::Conn | crate::tech::Rs::Probe) => return d != Some(world::blocks::opposite(facing_of(id))),
        crate::tech::Tk::None => {}
        _ => return false,
    }
    const SOURCES: [&str; 13] = [
        "PoweredBlock",
        "RedstoneTorchBlock",
        "LeverBlock",
        "ButtonBlock",
        "BasePressurePlateBlock",
        "DiodeBlock",
        "DaylightDetectorBlock",
        "TargetBlock",
        "DetectorRailBlock",
        "TrappedChestBlock",
        "TripWireHookBlock",
        "SculkSensorBlock",
        "LightningRodBlock",
    ];
    // 模组方块照自己的 `isSignalSource`（`BlockBehaviour.shouldRedstoneWireConnectTo`）
    let modded = || crate::behavior::any() && crate::behavior::of_state(id).is_some() && reg().state(id).flag(flag::SIGNAL_SOURCE);
    d.is_some() && (SOURCES.iter().any(|c| b.is(c)) || modded())
}

/// 会长长的藤、海带：(头, 身子, 生长方向)。
pub(crate) fn growing(b: &Block) -> Option<(&'static str, &'static str, usize)> {
    if b.is("GrowingPlantBlock") {
        Some(if b.name.starts_with("kelp") {
            ("kelp", "kelp_plant", UP)
        } else {
            ("cave_vines", "cave_vines_plant", DOWN)
        })
    } else {
        None
    }
}

impl<'a> Edits<'a> {
    pub fn new(world: &'a dyn View, lv: &'a mut Level) -> Self {
        Self { world, lv, height: world.height(), map: Default::default(), order: Vec::new(), budget: 200_000, shape_depth: 0, in_indirect: false, blast: None, quiet: None, placer_use: None, ie_undo: false, querying: Vec::new(), depth: 0, warned: false, spent: 0, set_flags: crate::behavior::UPDATE_ALL, open_menu: None, ride: None, fell: None, using: None, by: 0 }
    }

    /// 取走模组要打开的界面（`BlockCtx::open_menu`、`open_container`）。
    pub fn take_open(&mut self) -> Option<crate::uses::Menu> {
        self.open_menu.take()
    }

    /// 执行事件处理器交出的命令（client 触发的事件用；那些事件在第 1 层）：方块命令当场做，玩家命令放进 `lv.events`。
    pub fn run(&mut self, cmds: Vec<crate::hooks::Cmd>) {
        self.exec(cmds, 1);
    }

    /// 在这批改动上触发事件 `E`（处理器看到的世界先看这批改过的），再执行交出的命令。没有处理器时只是一次判空。
    #[inline]
    pub(crate) fn fire<E: crate::hooks::Event>(&mut self, ev: &mut E::Of<'_>) {
        if !self.lv.hooks.has::<E>() {
            return;
        }
        let (cmds, layer) = self.fire_slow::<E>(ev);
        self.exec(cmds, layer);
    }

    /// 同 [`Self::fire`]，给 `game` 用：手里还没放回物品栏时触发（准星指着方块、方块没理会时的 `UseItem`）。
    /// 玩家命令放进 `lv.events`，等手放回去以后才做。返回事件是不是被取消了。
    pub fn post<E: crate::hooks::Event>(&mut self, ev: &mut E::Of<'_>) -> bool {
        self.fire::<E>(ev);
        crate::hooks::Cancel::cancelled(ev)
    }

    /// 同 `fire`，但交出的命令先不执行，返回（命令, 层数），由调用方在动作做完以后交给 `exec`（design.md D6 的执行时机）。
    #[inline]
    pub(crate) fn fire_later<E: crate::hooks::Event>(&mut self, ev: &mut E::Of<'_>) -> (Vec<crate::hooks::Cmd>, u8) {
        if !self.lv.hooks.has::<E>() {
            return (Vec::new(), 0);
        }
        self.fire_slow::<E>(ev)
    }

    #[inline(never)]
    fn fire_slow<E: crate::hooks::Event>(&mut self, ev: &mut E::Of<'_>) -> (Vec<crate::hooks::Cmd>, u8) {
        let layer = self.depth + 1;
        let (rng, cmds) = {
            let data = self.lv.sources(E::actor(ev));
            let mut ctx = crate::hooks::Ctx::new(&*self, self.lv.world_info(), &self.lv.census, self.lv.hook_rng, layer).with_data(data);
            self.lv.hooks.fire::<E>(ev, &mut ctx);
            ctx.finish()
        };
        self.lv.hook_rng = rng;
        (cmds, layer)
    }

    /// 执行第 `layer` 层事件交出的命令（design.md D6）：方块命令在这里做，玩家命令放进 `lv.events`。
    /// 命令引起的事件在 `layer + 1` 层；超过 `MAX_DEPTH` 层的命令丢掉，这次操作只警告一次。
    pub(crate) fn exec(&mut self, cmds: Vec<crate::hooks::Cmd>, layer: u8) {
        use crate::hooks::Cmd;
        if cmds.is_empty() {
            return;
        }
        if layer > crate::hooks::MAX_DEPTH {
            if !self.warned {
                self.warned = true;
                eprintln!("事件处理器交出的命令嵌套超过 {} 层，后面的丢掉了", crate::hooks::MAX_DEPTH);
            }
            return;
        }
        let keep = std::mem::replace(&mut self.depth, layer);
        for c in cmds {
            // 总数上限：每层交很多条时，层数上限挡不住总量
            if self.spent >= MAX_CMDS {
                if !self.warned {
                    self.warned = true;
                    eprintln!("事件处理器交出的命令超过 {MAX_CMDS} 条，后面的丢掉了");
                }
                break;
            }
            self.spent += 1;
            match c {
                Cmd::SetBlock(p, id) => self.set(p, id),
                Cmd::Break(p) => {
                    let id = self.get(p);
                    if id != AIR {
                        self.destroy(p, id, None, true);
                    }
                }
                Cmd::Drop(p, stack) => self.lv.events.push(crate::level::Event::Throw { pos: p.as_dvec3() + 0.5, vel: glam::DVec3::new(0.0, 0.2, 0.0), stack }),
                Cmd::SetData { holder: crate::hooks::Holder::Server, key, value } => {
                    self.lv.shared.attachments.set_any(key, &*value.0);
                }
                Cmd::SetData { holder: crate::hooks::Holder::Level, key, value } => {
                    self.lv.attachments.set_any(key, &*value.0);
                }
                Cmd::SetData { holder: crate::hooks::Holder::BlockEntity(p), key, value } => {
                    // getBlockEntity：会有方块实体的方块（箱子……）这一格还没建时建一个；别的方块丢掉这条命令
                    if self.lv.entities.contains_key(&p) || crate::level::has_entity_at(self.get(p)) {
                        self.entity(p).attachments.set_any(key, &*value.0);
                    } else {
                        world::log::warn(format!("SetData：({},{},{}) 没有方块实体，丢掉这条命令（附件类型 {}）", p.x, p.y, p.z, key.id()));
                    }
                }
                // 放声音（mod-interaction-events D10，照 Level.playSound）：名字带命名空间，声音系统认 minecraft: 前缀
                Cmd::PlaySound { name, pos, volume, pitch } => self.lv.sound_at(pos, name.as_str(), volume, pitch),
                // 生物的拿走、放回（D11）：这里手里没有 Mobs，进待办表，Mobs::run_level_cmds 在下一次生物更新之前做
                c @ (Cmd::Homes { .. } | Cmd::RemoveMob(_) | Cmd::AddMob { .. } | Cmd::SpawnMob { .. } | Cmd::AddMobEffect { .. } | Cmd::RemoveMobEffect { .. } | Cmd::AddAttributeModifier { .. } | Cmd::RemoveAttributeModifier { .. } | Cmd::SetData { holder: crate::hooks::Holder::Entity(_), .. }) => self.lv.mob_cmds.push(c),
                // mod-effects-particles D6、D8、D9
                Cmd::After { ticks, cmds } => self.lv.run_later(ticks, cmds),
                Cmd::Explode { pos, power, interaction } => self.explode_with(pos, power, 4.0, interaction, 0, false),
                Cmd::Particles(p) => self.lv.events.push(crate::level::Event::Particles(p)),
                // 整格拿走、摆放（D9）
                Cmd::RemoveBlock(p) => self.remove_block(p),
                Cmd::SetBlockEntity { pos, state, entity } => self.set_block_entity(pos, state, entity.as_deref()),
                c => self.lv.events.push(crate::level::Event::Cmd(c)),
            }
        }
        self.depth = keep;
    }

    pub fn get(&self, p: IVec3) -> BlockId {
        if !self.height.contains(p.y) {
            return AIR;
        }
        if self.map.is_empty() {
            return self.world.block(p);
        }
        self.map.get(&p).copied().unwrap_or_else(|| self.world.block(p))
    }

    /// 这批里改过的那一格现在是什么；没改过是 None。
    pub(crate) fn edited(&self, p: IVec3) -> Option<BlockId> {
        if self.map.is_empty() { None } else { self.map.get(&p).copied() }
    }

    /// 这批里改过哪些格子，照头一次改的先后，只往后加。
    pub(crate) fn touched(&self) -> &[IVec3] {
        &self.order
    }

    /// 要写回世界的全部改动。
    pub fn finish(&self) -> Vec<([i32; 3], BlockId)> {
        self.order.iter().map(|p| (p.to_array(), self.map[p])).collect()
    }

    fn random(&mut self) -> u32 {
        self.lv.random()
    }

    /// 只写进去，不通知任何人；兴趣点照样跟着变（`Level.setBlock` 不管标志位都调 `updatePOIOnBlockStateChange`）。
    pub fn put(&mut self, p: IVec3, id: BlockId) {
        // 客户端没有生物来取，不记
        if let Some(t) = self.lv.poi.as_ref().filter(|_| !self.lv.client_side) {
            let (old, new) = (t.of(self.get(p)), t.of(id));
            if old != new {
                self.lv.poi_changes.push((p, old, new));
            }
        }
        if self.lv.watch_shapes && reg().collision(self.get(p)) != reg().collision(id) {
            self.lv.shape_changes.push(p);
        }
        if self.map.insert(p, id).is_none() {
            self.order.push(p);
        }
    }

    /// 改一格，然后让六个邻居跟着变（Level.setBlock → updateNeighbourShapes）。
    pub fn set(&mut self, p: IVec3, id: BlockId) {
        self.set_with_limit(p, id, crate::behavior::UPDATE_LIMIT);
    }

    pub(crate) fn set_with_limit(&mut self, p: IVec3, id: BlockId, limit: u32) -> bool {
        use crate::behavior::{UPDATE_KNOWN_SHAPE, UPDATE_NEIGHBORS, UPDATE_SUPPRESS_DROPS};
        // 26.3 ChunkPyramid.MAX_CHUNK_COORDINATE_VALUE。FULL 累积依赖长度从
        // STRUCTURE_REFERENCES 的 9 经 TERRAIN、FEATURES、LIGHT 各加一到 12。
        const MAX_CHUNK: i32 = ((1 << 25) - 1) / 16 - (32 + 12 + 1) * 2;
        if !self.height.contains(p.y) || (p.x >> 4).abs() > MAX_CHUNK || (p.z >> 4).abs() > MAX_CHUNK {
            return false;
        }
        let was = self.get(p);
        if was == id {
            // 没加载的次维度把未知格子读成空气。显式清除也要留下覆盖，否则生成时又出现。
            if id == AIR && self.lv.dimension != world::dimension::overworld() && !self.loaded_at(p) {
                self.put(p, id);
            }
            return false;
        }
        // 已知形状只管这次写入，拆多方块时连带改的其他格子仍要更新形状。
        let outer = self.set_flags;
        self.set_flags &= !UPDATE_KNOWN_SHAPE;
        let stays = self.changed(p, was, id);
        self.set_flags = outer;
        let Some(stays) = stays else { return false };
        // 26.3 `Level.setBlock`：通知邻居之前这一格已经不是刚写进去的状态（被模组方块的 onPlace 等改掉）就不做形状更新；
        // 是的话照样做，邻居收到的是原来要写的状态，之后邻居在通知里改了这一格也一样（`updateNeighbourShapes(pos, newState)`）。
        if !stays || outer & UPDATE_KNOWN_SHAPE != 0 || limit == 0 {
            return true;
        }
        let flags = self.set_flags & !(UPDATE_NEIGHBORS | UPDATE_SUPPRESS_DROPS);
        self.shape_phases(p, was, id, flags, limit - 1);
        true
    }

    pub(crate) fn shape_phases(&mut self, p: IVec3, was: BlockId, id: BlockId, flags: u32, limit: u32) {
        let depth = self.shape_depth;
        if depth >= crate::behavior::UPDATE_LIMIT {
            return;
        }
        self.shape_depth = depth + 1;
        self.indirect_shapes(p, was, flags, limit);
        self.direct_shapes(p, Some(id), flags, limit);
        self.indirect_shapes(p, id, flags, limit);
        self.shape_depth = depth;
    }

    fn run_indirect(&mut self, callback: impl FnOnce(&mut Self)) {
        // 每层的旧态和新态都可能再写，只有嵌套的回调消耗预算。
        let nested = self.in_indirect;
        if nested {
            if self.budget == 0 {
                return;
            }
            self.budget -= 1;
        }
        self.in_indirect = true;
        callback(self);
        self.in_indirect = nested;
    }

    fn indirect_shapes(&mut self, p: IVec3, id: BlockId, flags: u32, limit: u32) {
        use crate::behavior::{self, BlockCtx};
        use crate::level::{Kind, kind};
        let k = kind(id);
        if behavior::any() && (k == Kind::Mod || behavior::overridden(id, behavior::over::INDIRECT_SHAPES)) {
            if let Some(b) = behavior::of_state(id) {
                self.run_indirect(|e| b.update_indirect_neighbor_shapes(&mut BlockCtx { e }, id, p, flags, limit));
            }
        } else if k == Kind::Wire {
            // RedStoneWireBlock.updateIndirectNeighbourShapes：同层没有线时才沿台阶找线。
            for d in HORIZONTAL {
                let side = p + vec(d);
                if reg().is(id, DIR_NAMES[d], "none") || kind(self.get(side)) == Kind::Wire {
                    continue;
                }
                for vertical in [DOWN, UP] {
                    let n = side + vec(vertical);
                    let old = self.get(n);
                    if kind(old) == Kind::Wire {
                        self.shape_at(n, old, opposite(d), self.get(p + vec(vertical)), flags, limit);
                    }
                }
            }
        }
    }

    /// 让六个邻居按 `p` 这一格重算形状（updateNeighbourShapes）。`id`：当成这个状态；None = 看这一格当时是什么。
    pub(crate) fn shapes(&mut self, p: IVec3, id: Option<BlockId>) {
        self.direct_shapes(p, id, crate::behavior::UPDATE_CLIENTS, crate::behavior::UPDATE_LIMIT);
    }

    fn direct_shapes(&mut self, p: IVec3, id: Option<BlockId>, flags: u32, limit: u32) {
        for d in UPDATE_ORDER {
            if self.budget == 0 {
                return;
            }
            let n = p + vec(d);
            let old = self.get(n);
            self.shape_at(n, old, opposite(d), id.unwrap_or_else(|| self.get(p)), flags, limit);
        }
    }

    /// NeighborUpdater.executeShapeUpdate 和 Block.updateOrDestroy。
    fn shape_at(&mut self, n: IVec3, old: BlockId, dir: usize, neighbor: BlockId, flags: u32, limit: u32) {
        if self.budget == 0 {
            return;
        }
        self.budget -= 1;
        if old == AIR || flags & crate::behavior::UPDATE_SKIP_SHAPE_UPDATE_ON_WIRE != 0 && crate::level::kind(old) == crate::level::Kind::Wire {
            return;
        }
        let new = self.update_shape(old, n, dir, neighbor);
        self.observe(n, old, dir);
        if new == old {
            return;
        }
        if new == AIR {
            if self.lv.client_side {
                return;
            }
            let quiet = self.quiet == Some(reg().state(old).block);
            self.destroy_with_limit(n, old, None, !quiet, None, limit);
        } else {
            let keep = std::mem::replace(&mut self.set_flags, flags);
            self.set_with_limit(n, new, limit);
            self.set_flags = keep;
        }
    }

    pub(crate) fn sturdy(&self, p: IVec3, d: usize, s: Support) -> bool {
        reg().state(self.get(p)).sturdy(d, s)
    }

    pub(crate) fn center(&self, p: IVec3, d: usize) -> bool {
        let id = self.get(p);
        reg().state(id).sturdy(d, Support::Center) && !(d == DOWN && tag(id, "unstable_bottom_center"))
    }

    /// MultifaceBlock.canAttachTo：`p` 的邻居（方向 d）能不能贴。
    pub(crate) fn attach(&self, p: IVec3, d: usize) -> bool {
        let id = self.get(p + vec(d));
        reg().state(id).sturdy(opposite(d), Support::Full) || face_full(id, opposite(d))
    }

    // ---------------- 连接规则 ----------------

    fn fence_connects(&self, me: BlockId, p: IVec3, d: usize) -> bool {
        let n = self.get(p + vec(d));
        let same = tag(n, "fences") && tag(n, "wooden_fences") == tag(me, "wooden_fences");
        !no_connect(n) && reg().state(n).sturdy(opposite(d), Support::Full) || same || gate_connects(n, opposite(d))
    }

    fn bars_connect(&self, p: IVec3, d: usize) -> bool {
        let n = self.get(p + vec(d));
        !no_connect(n) && reg().state(n).sturdy(opposite(d), Support::Full) || is(n, "IronBarsBlock") || tag(n, "walls")
    }

    fn wall_connects(&self, p: IVec3, d: usize) -> bool {
        let n = self.get(p + vec(d));
        tag(n, "walls") || !no_connect(n) && reg().state(n).sturdy(opposite(d), Support::Full) || is(n, "IronBarsBlock") || gate_connects(n, opposite(d))
    }

    /// WallBlock.updateShape(level, state, topPos, topNeighbour, n, e, s, w)。`sides` 按方向下标。
    fn wall_state(&self, mut id: BlockId, p: IVec3, sides: [bool; 6]) -> BlockId {
        let top = self.get(p + vec(UP));
        // 上面那格的底面有没有盖住墙这一侧（x 7..9、z 0..9 那一条）。
        let strip = |d: usize| match d {
            N => [7.0, 9.0, 0.0, 9.0],
            S => [7.0, 9.0, 7.0, 16.0],
            W => [0.0, 9.0, 7.0, 9.0],
            _ => [7.0, 16.0, 7.0, 9.0],
        };
        let mut h = [0u8; 6];
        for d in HORIZONTAL {
            h[d] = if !sides[d] {
                0
            } else if face_covers(top, DOWN, strip(d).map(|v: f32| v / 16.0)) {
                2
            } else {
                1
            };
            id = with(id, DIR_NAMES[d], ["none", "low", "tall"][h[d] as usize]);
        }
        let post = if is(top, "WallBlock") && on(top, "up") {
            true
        } else if HORIZONTAL.iter().all(|&d| h[d] == 0) || (h[N] == 0) != (h[S] == 0) || (h[W] == 0) != (h[E] == 0) {
            true
        } else if (h[N] == 2 && h[S] == 2) || (h[E] == 2 && h[W] == 2) {
            false
        } else {
            tag(top, "wall_post_override") || face_covers(top, DOWN, [7.0 / 16.0, 9.0 / 16.0, 7.0 / 16.0, 9.0 / 16.0])
        };
        withb(id, "up", post)
    }

    fn stairs_shape(&self, id: BlockId, p: IVec3) -> &'static str {
        let f = facing_of(id);
        let half = reg().get(id, "half");
        let stairs = |q: BlockId| is(q, "StairBlock") && reg().get(q, "half") == half;
        let can = |d: usize| {
            let n = self.get(p + vec(d));
            !stairs(n) || facing_of(n) != f
        };
        let behind = self.get(p + vec(f));
        if stairs(behind) {
            let b = facing_of(behind);
            if axis(b) != axis(f) && can(opposite(b)) {
                return if b == ccw(f) { "outer_left" } else { "outer_right" };
            }
        }
        let front = self.get(p + vec(opposite(f)));
        if stairs(front) {
            let b = facing_of(front);
            if axis(b) != axis(f) && can(b) {
                return if b == ccw(f) { "inner_left" } else { "inner_right" };
            }
        }
        "straight"
    }

    // ---------------- 箱子 ----------------

    fn chest_partner(&self, me: BlockId, p: IVec3, d: usize) -> Option<usize> {
        let n = self.get(p + vec(d));
        (reg().same_block(n, me) && reg().is(n, "type", "single")).then(|| facing_of(n))
    }

    /// 双箱子的另一半在哪边。
    pub(crate) fn chest_dir(id: BlockId) -> Option<usize> {
        match reg().get(id, "type") {
            Some("left") => Some(cw(facing_of(id))),
            Some("right") => Some(ccw(facing_of(id))),
            _ => None,
        }
    }

    // ---------------- 红石线 ----------------

    fn wire_side(&self, p: IVec3, d: usize, can_up: bool) -> &'static str {
        let q = p + vec(d);
        let n = self.get(q);
        if can_up && (is(n, "TrapDoorBlock") || self.wire_on(q)) && wire_connects(self.get(q + vec(UP)), None) {
            return if reg().state(n).sturdy(opposite(d), Support::Full) { "up" } else { "side" };
        }
        if !wire_connects(n, Some(d)) && (conductor(n) || !wire_connects(self.get(q + vec(DOWN)), None)) { "none" } else { "side" }
    }

    fn wire_on(&self, p: IVec3) -> bool {
        self.sturdy(p, UP, Support::Full) || named(self.get(p), "hopper")
    }

    pub(crate) fn wire_state(&self, id: BlockId, p: IVec3) -> BlockId {
        let sides = |id: BlockId| HORIZONTAL.map(|d| !reg().is(id, DIR_NAMES[d], "none"));
        let was_dot = sides(id) == [false; 4];
        let can_up = !conductor(self.get(p + vec(UP)));
        let mut out = with(base("redstone_wire"), "power", reg().get(id, "power").unwrap_or("0"));
        for d in HORIZONTAL {
            out = with(out, DIR_NAMES[d], self.wire_side(p, d, can_up));
        }
        let [n, e, s, w] = sides(out);
        if was_dot && !(n || e || s || w) {
            return out;
        }
        let (ns, ew) = (!n && !s, !e && !w);
        for (d, put) in [(W, !w && ns), (E, !e && ns), (N, !n && ew), (S, !s && ew)] {
            if put {
                out = with(out, DIR_NAMES[d], "side");
            }
        }
        out
    }

    pub(crate) fn wire_cross() -> BlockId {
        HORIZONTAL.iter().fold(base("redstone_wire"), |id, &d| with(id, DIR_NAMES[d], "side"))
    }

    // ---------------- 滴水石锥 ----------------

    pub(crate) fn spike_ok(&self, me: BlockId, p: IVec3, tip: usize) -> bool {
        let q = p + vec(opposite(tip));
        self.sturdy(q, tip, Support::Full) || self.spike_dir(q, tip) && reg().same_block(self.get(q), me)
    }

    fn spike_dir(&self, p: IVec3, tip: usize) -> bool {
        let id = self.get(p);
        is(id, "SpeleothemBlock") && reg().is(id, "vertical_direction", DIR_NAMES[tip])
    }

    fn spike_thickness(&self, me: BlockId, p: IVec3, tip: usize, merge: bool) -> &'static str {
        let q = p + vec(tip);
        let front = self.get(q);
        let t = reg().get(front, "thickness").unwrap_or("");
        if self.spike_dir(q, opposite(tip)) && reg().same_block(front, me) {
            if !merge && t != "tip_merge" { "tip" } else { "tip_merge" }
        } else if !self.spike_dir(q, tip) {
            "tip"
        } else if t != "tip" && t != "tip_merge" {
            if self.spike_dir(p + vec(opposite(tip)), tip) { "middle" } else { "base" }
        } else {
            "frustum"
        }
    }

    // ---------------- 脚手架、藤蔓、苔藓毯 ----------------

    fn scaffold_distance(&self, p: IVec3) -> u32 {
        let below = p + vec(DOWN);
        let b = self.get(below);
        let mut dist = 7;
        if named(b, "scaffolding") {
            dist = num(b, "distance");
        } else if self.sturdy(below, UP, Support::Full) {
            return 0;
        }
        for d in HORIZONTAL {
            let n = self.get(p + vec(d));
            if named(n, "scaffolding") {
                dist = dist.min(num(n, "distance") + 1);
            }
        }
        dist
    }

    pub(crate) fn scaffold_state(&self, id: BlockId, p: IVec3) -> BlockId {
        let d = self.scaffold_distance(p);
        withb(with(id, "distance", &d.to_string()), "bottom", d > 0 && !named(self.get(p + vec(DOWN)), "scaffolding"))
    }

    pub(crate) fn vine_support(&self, me: BlockId, p: IVec3, d: usize) -> bool {
        if d == DOWN {
            return false;
        }
        if self.attach(p, d) {
            return true;
        }
        let above = self.get(p + vec(UP));
        d != UP && reg().same_block(above, me) && on(above, DIR_NAMES[d])
    }

    pub(crate) fn vine_state(&self, mut id: BlockId, p: IVec3) -> BlockId {
        if on(id, "up") {
            id = withb(id, "up", self.attach(p, UP));
        }
        for d in HORIZONTAL {
            if on(id, DIR_NAMES[d]) {
                id = withb(id, DIR_NAMES[d], self.vine_support(id, p, d));
            }
        }
        id
    }

    pub(crate) fn moss_state(&self, mut id: BlockId, p: IVec3, mut create: bool) -> BlockId {
        let is_base = on(id, "bottom");
        create |= is_base;
        let (above, below) = (self.get(p + vec(UP)), self.get(p + vec(DOWN)));
        for d in HORIZONTAL {
            let k = DIR_NAMES[d];
            let mut side = if !self.attach(p, d) {
                "none"
            } else if create {
                "low"
            } else {
                reg().get(id, k).unwrap_or("none")
            };
            if side == "low" {
                if reg().same_block(above, id) && !reg().is(above, k, "none") && !on(above, "bottom") {
                    side = "tall";
                }
                if !is_base && reg().same_block(below, id) && reg().is(below, k, "none") {
                    side = "none";
                }
            }
            id = with(id, k, side);
        }
        id
    }

    fn moss_has_faces(id: BlockId) -> bool {
        on(id, "bottom") || HORIZONTAL.iter().any(|&d| !reg().is(id, DIR_NAMES[d], "none"))
    }

    // ---------------- 站不站得住（canSurvive） ----------------

    pub fn survives(&self, id: BlockId, p: IVec3) -> bool {
        let r = reg();
        let b = r.block(id);
        let below = p + vec(DOWN);
        let under = self.get(below);
        let back = |d: usize| p + vec(opposite(d));
        let solid = |q: BlockId| tag(q, "blocks_motion");
        if crate::behavior::any()
            && let Some(v) = self.mod_survives(id, p)
        {
            return v;
        }
        for c in b.class.split('>') {
            return match c {
                "AmethystClusterBlock" | "BaseCoralWallFanBlock" | "LadderBlock" | "ShelfMushroomBlock" | "WallTorchBlock" | "RedstoneWallTorchBlock" | "TripWireHookBlock" => {
                    let f = facing_of(id);
                    self.sturdy(back(f), f, Support::Full)
                }
                "BambooSaplingBlock" | "BambooStalkBlock" => tag(under, "supports_bamboo"),
                "BannerBlock" | "StandingSignBlock" | "CakeBlock" | "CandleCakeBlock" => solid(under),
                "WallBannerBlock" | "WallSignBlock" => solid(self.get(back(facing_of(id)))),
                "WallHangingSignBlock" => true,
                "CeilingHangingSignBlock" => self.sturdy(p + vec(UP), DOWN, Support::Center),
                "BaseCoralPlantTypeBlock" | "LeafLitterBlock" => self.sturdy(below, UP, Support::Full),
                "BaseRailBlock" => {
                    let shape = r.get(id, "shape").unwrap_or("");
                    let up = shape.strip_prefix("ascending_").map(dir_named);
                    self.sturdy(below, UP, Support::Rigid) && up.is_none_or(|d| self.sturdy(p + vec(d), UP, Support::Rigid))
                }
                "BaseTorchBlock" | "CandleBlock" => self.center(below, UP),
                "DungBlock" => self.sturdy(below, UP, Support::Full) || named(under, "farmland"),
                "BasePressurePlateBlock" => self.sturdy(below, UP, Support::Rigid) || self.center(below, UP),
                "BellBlock" => match r.get(id, "attachment") {
                    Some("ceiling") => self.center(p + vec(UP), DOWN),
                    Some("floor") => self.sturdy(below, UP, Support::Full),
                    _ => {
                        let f = facing_of(id);
                        self.sturdy(p + vec(f), opposite(f), Support::Full)
                    }
                },
                "BigDripleafBlock" => r.same_block(under, id) || named(under, "big_dripleaf_stem") || tag(under, "supports_big_dripleaf"),
                "BigDripleafStemBlock" => {
                    let up = self.get(p + vec(UP));
                    (r.same_block(under, id) || tag(under, "supports_big_dripleaf")) && (r.same_block(up, id) || named(up, "big_dripleaf"))
                }
                "CactusBlock" => !HORIZONTAL.iter().any(|&d| solid(self.get(p + vec(d)))) && (r.same_block(under, id) || tag(under, "supports_cactus")),
                "CactusFlowerBlock" => tag(under, "support_override_cactus_flower") || self.sturdy(below, UP, Support::Center),
                "CarpetBlock" => under != AIR,
                "ChorusFlowerBlock" => {
                    let plant = |q: BlockId| named(q, "chorus_plant");
                    let around: Vec<BlockId> = HORIZONTAL.iter().map(|&d| self.get(p + vec(d))).filter(|&q| q != AIR).collect();
                    plant(under) || tag(under, "supports_chorus_flower") || under == AIR && around.len() == 1 && plant(around[0])
                }
                "ChorusPlantBlock" => {
                    let both = self.get(p + vec(UP)) != AIR && under != AIR;
                    let hold = |q: BlockId| r.same_block(q, id) || tag(q, "supports_chorus_plant");
                    for d in HORIZONTAL {
                        let q = p + vec(d);
                        if r.same_block(self.get(q), id) {
                            if both {
                                return false;
                            }
                            if hold(self.get(q + vec(DOWN))) {
                                return true;
                            }
                        }
                    }
                    hold(under)
                }
                "CocoaBlock" => tag(self.get(p + vec(facing_of(id))), "supports_cocoa"),
                "DiodeBlock" => self.sturdy(below, UP, Support::Rigid),
                "DoorBlock" => {
                    if r.is(id, "half", "lower") {
                        self.sturdy(below, UP, Support::Full)
                    } else {
                        r.same_block(under, id)
                    }
                }
                "DoublePlantBlock" if r.is(id, "half", "upper") => r.same_block(under, id) && r.is(under, "half", "lower"),
                "SmallDripleafBlock" => tag(under, "supports_small_dripleaf") || tag(under, "supports_vegetation"),
                // HempBlock.canSurvive：上半截只认下面长满的下半截
                "IeHempBlock" if r.is(id, "half", "upper") => r.same_block(under, id) && num(under, "age") == 4 && r.is(under, "half", "lower"),
                "PitcherCropBlock" | "CropBlock" => tag(under, "supports_crops"),
                "TallSeagrassBlock" | "SeagrassBlock" => self.water_at(p) && self.sturdy(below, UP, Support::Full) && !tag(under, "cannot_support_seagrass"),
                "FaceAttachedHorizontalDirectionalBlock" => {
                    let d = match r.get(id, "face") {
                        Some("floor") => DOWN,
                        Some("ceiling") => UP,
                        _ => opposite(facing_of(id)),
                    };
                    self.sturdy(p + vec(d), opposite(d), Support::Full)
                }
                "FarmlandBlock" | "PathBlock" => {
                    let up = self.get(p + vec(UP));
                    !solid(up) || is(up, "FenceGateBlock")
                }
                "FrogspawnBlock" | "LilyPadBlock" => {
                    let t = if b.name == "lily_pad" { "supports_lily_pad" } else { "supports_frogspawn" };
                    (r.state(under).water() || tag(under, t)) && (self.fluid_at(p) == 0)
                }
                "BaseFireBlock" => self.fire_ok(p),
                "GrowingPlantBlock" => {
                    let (head, body, g) = growing(b).unwrap();
                    let q = p + vec(opposite(g));
                    let a = self.get(q);
                    if head == "kelp" && (tag(a, "cannot_support_kelp") || !self.water_at(p)) {
                        return false;
                    }
                    named(a, head) || named(a, body) || self.sturdy(q, g, Support::Full)
                }
                "HangingMossBlock" => self.attach(p, UP) || r.same_block(self.get(p + vec(UP)), id),
                "HangingRootsBlock" => self.sturdy(p + vec(UP), DOWN, Support::Full),
                "LanternBlock" => {
                    if on(id, "hanging") {
                        self.center(p + vec(UP), DOWN)
                    } else {
                        self.center(below, UP)
                    }
                }
                "MangrovePropaguleBlock" => {
                    if on(id, "hanging") {
                        tag(self.get(p + vec(UP)), "supports_hanging_mangrove_propagule")
                    } else {
                        tag(under, "supports_mangrove_propagule") || tag(under, "supports_vegetation")
                    }
                }
                "MossyCarpetBlock" => {
                    if on(id, "bottom") {
                        under != AIR
                    } else {
                        r.same_block(under, id) && on(under, "bottom")
                    }
                }
                "MultifaceBlock" => {
                    let faces: Vec<usize> = (0..6).filter(|&d| on(id, DIR_NAMES[d])).collect();
                    !faces.is_empty() && faces.iter().all(|&d| self.attach(p, d))
                }
                "MushroomBlock" => tag(under, "overrides_mushroom_light_requirement") || r.state(under).flag(flag::SOLID_RENDER),
                "PistonHeadBlock" => true,
                "RedstoneWireBlock" => self.wire_on(below),
                "ScaffoldingBlock" => self.scaffold_distance(p) < 7,
                "SeaPickleBlock" => self.sturdy(below, UP, Support::Full) || !r.collision(under).is_empty(),
                // SawdustBlock.canSurvive：下面碰撞箱顶面是满的，或者是满 9 层的锯末
                "IeSawdustBlock" => face_full(under, UP) || r.same_block(under, id) && num(under, "layers") == 9,
                "SnowLayerBlock" => {
                    !tag(under, "cannot_support_snow_layer")
                        && (tag(under, "support_override_snow_layer") || face_full(under, UP) || r.same_block(under, id) && num(under, "layers") == 8)
                }
                "SpeleothemBlock" => self.spike_ok(id, p, dir_named(r.get(id, "vertical_direction").unwrap_or("up"))),
                "SporeBlossomBlock" => self.center(p + vec(UP), DOWN),
                "StemBlock" | "AttachedStemBlock" => tag(under, "supports_stem_crops"),
                "SugarCaneBlock" => {
                    let wet = |q: IVec3| self.water_at(q) || tag(self.get(q), "supports_sugar_cane_adjacently");
                    r.same_block(under, id) || tag(under, "supports_sugar_cane") && HORIZONTAL.iter().any(|&d| wet(below + vec(d)))
                }
                "AzaleaBlock" => tag(under, "supports_azalea"),
                "DryVegetationBlock" => tag(under, "supports_dry_vegetation"),
                "VegetationBlock" => tag(under, "supports_vegetation"),
                "VineBlock" => (0..6).any(|d| on(self.vine_state(id, p), DIR_NAMES[d])),
                _ => continue,
            };
        }
        true
    }

    // ---------------- 邻居变了（updateShape） ----------------

    /// `d` = 变了的那个邻居在哪个方向，`n` = 它现在是什么。
    pub(crate) fn update_shape(&mut self, id: BlockId, p: IVec3, d: usize, n: BlockId) -> BlockId {
        if crate::behavior::any() && (crate::level::kind(id) == crate::level::Kind::Mod || crate::behavior::overridden(id, crate::behavior::over::UPDATE_SHAPE)) {
            return self.mod_update_shape(id, p, d, n);
        }
        if let Some(s) = self.crumble_shape(id, p, d) {
            return s;
        }
        self.vanilla_shape(id, p, d, n)
    }

    /// 原版和老模块的 [`Self::update_shape`]；模组子类的 `super.updateShape` 也走这里。
    pub(crate) fn vanilla_shape(&self, id: BlockId, p: IVec3, d: usize, n: BlockId) -> BlockId {
        // 杆子：连接属性按周围重算
        if crate::tech::posts::is_post(id) {
            let _ = n;
            return self.post_state(p, id);
        }
        let r = reg();
        let b = r.block(id);
        let h = horizontal(d);
        for c in b.class.split('>') {
            match c {
                "AbstractBedBlock" => {
                    let f = facing_of(id);
                    let other = if r.is(id, "part", "foot") { f } else { opposite(f) };
                    if d == other && !(r.same_block(n, id) && r.get(n, "part") != r.get(id, "part")) {
                        return AIR;
                    }
                    // 有没有人躺着，两半一样
                    return if d == other { withb(id, "occupied", on(n, "occupied")) } else { id };
                }
                // 照抄 26.3 BellBlock.updateShape
                "BellBlock" => {
                    let (f, attachment) = (facing_of(id), r.get(id, "attachment"));
                    let double = attachment == Some("double_wall");
                    let held_by = match attachment {
                        Some("floor") => DOWN,
                        Some("ceiling") => UP,
                        _ => f,
                    };
                    if d == held_by && !double && !self.survives(id, p) {
                        return AIR;
                    }
                    // 看的是邻居背对钟的那一面，原版就是这样
                    if double && axis(d) == axis(f) && !self.sturdy(p + vec(d), d, Support::Full) {
                        return face(with(id, "attachment", "single_wall"), opposite(d));
                    }
                    if attachment == Some("single_wall") && d == opposite(f) && self.sturdy(p + vec(d), f, Support::Full) {
                        return with(id, "attachment", "double_wall");
                    }
                    return id;
                }
                "DoorBlock" | "DoublePlantBlock" => {
                    let lower = r.is(id, "half", "lower");
                    if !h && lower == (d == UP) {
                        // 铜门生锈时两半先后变，所以门只看“是不是门”
                        let pair = (r.same_block(n, id) || c == "DoorBlock" && is(n, c)) && r.get(n, "half") != r.get(id, "half");
                        if !pair {
                            return AIR;
                        }
                        // 门的两半状态一起变。
                        return if c == "DoorBlock" { with(n, "half", if lower { "lower" } else { "upper" }) } else { id };
                    }
                    return if lower && d == DOWN && !self.survives(id, p) { AIR } else { id };
                }
                "ChestBlock" => {
                    if h && r.same_block(n, id) {
                        let t = r.get(n, "type").unwrap_or("single");
                        if r.is(id, "type", "single") && t != "single" && facing_of(n) == facing_of(id) && Self::chest_dir(n) == Some(opposite(d)) {
                            return with(id, "type", if t == "left" { "right" } else { "left" });
                        }
                    } else if Self::chest_dir(id) == Some(d) {
                        return with(id, "type", "single");
                    }
                    return id;
                }
                "CampfireBlock" => return if d == DOWN { withb(id, "signal_fire", named(n, "hay_block")) } else { id },
                "FenceBlock" => return if h { withb(id, DIR_NAMES[d], self.fence_connects(id, p, d)) } else { id },
                "IronBarsBlock" => return if h { withb(id, DIR_NAMES[d], self.bars_connect(p, d)) } else { id },
                "WallBlock" => {
                    if d == DOWN {
                        return id;
                    }
                    let mut sides = std::array::from_fn(|k| horizontal(k) && !r.is(id, DIR_NAMES[k], "none"));
                    if h {
                        sides[d] = self.wall_connects(p, d);
                    }
                    return self.wall_state(id, p, sides);
                }
                "FenceGateBlock" => {
                    if axis(cw(facing_of(id))) != axis(d) {
                        return id;
                    }
                    let wall = tag(n, "walls") || tag(self.get(p + vec(opposite(d))), "walls");
                    return withb(id, "in_wall", wall);
                }
                "StairBlock" => return if h { with(id, "shape", self.stairs_shape(id, p)) } else { id },
                "MossyCarpetBlock" => {
                    if !self.survives(id, p) {
                        return AIR;
                    }
                    let s = self.moss_state(id, p, false);
                    return if Self::moss_has_faces(s) { s } else { AIR };
                }
                "RedstoneWireBlock" => {
                    return match d {
                        DOWN => if self.wire_on(p + vec(DOWN)) { id } else { AIR },
                        UP => self.wire_state(id, p),
                        _ => {
                            let side = self.wire_side(p, d, !conductor(self.get(p + vec(UP))));
                            let was = !r.is(id, DIR_NAMES[d], "none");
                            let cross = HORIZONTAL.iter().all(|&k| !r.is(id, DIR_NAMES[k], "none"));
                            if (side != "none") == was && !cross {
                                with(id, DIR_NAMES[d], side)
                            } else {
                                let c = with(Self::wire_cross(), "power", r.get(id, "power").unwrap());
                                self.wire_state(with(c, DIR_NAMES[d], side), p)
                            }
                        }
                    };
                }
                "SpeleothemBlock" => {
                    if h {
                        return id;
                    }
                    let tip = dir_named(r.get(id, "vertical_direction").unwrap_or("up"));
                    if d == opposite(tip) && !self.survives(id, p) {
                        return AIR;
                    }
                    return with(id, "thickness", self.spike_thickness(id, p, tip, r.is(id, "thickness", "tip_merge")));
                }
                "TripWireBlock" => {
                    let c = if named(n, "tripwire_hook") { facing_of(n) == opposite(d) } else { r.same_block(n, id) };
                    return if h { withb(id, DIR_NAMES[d], c) } else { id };
                }
                "VineBlock" => {
                    if d == DOWN {
                        return id;
                    }
                    let s = self.vine_state(id, p);
                    return if (0..6).any(|k| on(s, DIR_NAMES[k])) { s } else { AIR };
                }
                "WallHangingSignBlock" => return id,
                "SnowyBlock" => return if d == UP { withb(id, "snowy", tag(n, "snow")) } else { id },
                "MultifaceBlock" => {
                    let s = if on(id, DIR_NAMES[d]) && !self.attach(p, d) { withb(id, DIR_NAMES[d], false) } else { id };
                    return if (0..6).any(|k| on(s, DIR_NAMES[k])) { s } else { AIR };
                }
                "HugeMushroomBlock" => return if r.same_block(n, id) { withb(id, DIR_NAMES[d], false) } else { id },
                "ChorusPlantBlock" => {
                    if !self.survives(id, p) {
                        return AIR;
                    }
                    let c = r.same_block(n, id) || named(n, "chorus_flower") || d == DOWN && tag(n, "supports_chorus_plant");
                    return withb(id, DIR_NAMES[d], c);
                }
                "HangingMossBlock" => {
                    return if self.survives(id, p) { withb(id, "tip", !r.same_block(self.get(p + vec(DOWN)), id)) } else { AIR };
                }
                "ScaffoldingBlock" => {
                    let s = self.scaffold_state(id, p);
                    return if r.is(s, "distance", "7") { AIR } else { s };
                }
                "BigDripleafBlock" if d == UP && r.same_block(n, id) => return r.copy_props(id, base("big_dripleaf_stem")),
                "GrowingPlantBlock" => {
                    let (head, body, g) = growing(b).unwrap();
                    if d == opposite(g) && !self.survives(id, p) {
                        return AIR;
                    }
                    let q = self.get(p + vec(g));
                    let more = named(q, head) || named(q, body);
                    let want = if more { body } else { head };
                    if b.name == want {
                        return id;
                    }
                    return r.copy_props(id, base(want));
                }
                "BambooSaplingBlock" if d == UP && named(n, "bamboo") => return base("bamboo"),
                "BambooStalkBlock" if d == UP && r.same_block(n, id) && num(n, "age") > num(id, "age") => return with(id, "age", "1"),
                "FarmlandBlock" | "PathBlock" => return if d == UP && !self.survives(id, p) { world::DIRT } else { id },
                // 原版这两类的 `updateShape` 不问能不能待着（模组的子类重写了 `canSurvive` 也一样）
                "TrapDoorBlock" | "SlabBlock" => return id,
                // 门牌、火把、梯子、花草……：靠着的东西没了就掉。
                "Block" => return if self.survives(id, p) { id } else { AIR },
                _ => {}
            }
        }
        id
    }

    // ---------------- 能不能被替换（canBeReplaced） ----------------

    pub(crate) fn replaceable(&self, id: BlockId, c: &Ctx) -> bool {
        if id == AIR {
            return true;
        }
        let r = reg();
        let b = r.block(id);
        if let Some(yes) = crate::behavior::of_state(id).and_then(|b| b.can_be_replaced(id, c.item, c.u.shift)) {
            return yes;
        }
        let same = r.item_id(id) == Some(c.item);
        let stack = |p: &str, max: u32| !c.u.shift && same && num(id, p) < max;
        let more = if b.is("CandleBlock") {
            stack("candles", 4)
        } else if b.is("SeaPickleBlock") {
            stack("pickles", 4)
        } else if b.is("TurtleEggBlock") {
            stack("eggs", 4)
        } else if b.is("FlowerBedBlock") {
            stack("flower_amount", 4)
        } else if b.is("LeafLitterBlock") {
            stack("segment_amount", 4)
        } else if b.is("ScaffoldingBlock") {
            return same;
        } else if b.is("MultifaceBlock") {
            return !same || (0..6).any(|d| r.is(id, DIR_NAMES[d], "false"));
        } else if b.is("SlabBlock") {
            let t = r.get(id, "type").unwrap_or("double");
            if t == "double" || !same {
                return false;
            }
            if !c.replace_clicked {
                return true;
            }
            let up = c.u.point.y - c.u.pos.y as f64 > 0.5;
            return if t == "bottom" { c.u.face == UP || up && horizontal(c.u.face) } else { c.u.face == DOWN || !up && horizontal(c.u.face) };
        } else if b.is("SnowLayerBlock") {
            let l = num(id, "layers");
            return if !same || l >= 8 { l == 1 } else { !c.replace_clicked || c.u.face == UP };
        } else if b.is("IeSawdustBlock") {
            // SawdustBlock.canBeReplaced
            let l = num(id, "layers");
            return if !same || l >= 9 { l == 1 } else { !c.replace_clicked || c.u.face == UP };
        } else if b.is("VineBlock") && same {
            return (0..6).filter(|&d| on(id, DIR_NAMES[d])).count() < 5;
        } else {
            false
        };
        more || r.state(id).flag(flag::REPLACEABLE) && !same
    }

    // ---------------- 放下去是什么状态（getStateForPlacement） ----------------

    fn placement(&mut self, id: BlockId, c: &Ctx) -> Option<BlockId> {
        if crate::level::kind(id) == crate::level::Kind::Mod || crate::behavior::overridden(id, crate::behavior::over::PLACEMENT) {
            return self.mod_placement(id, c);
        }
        self.vanilla_placement(id, c)
    }

    /// 原版和老模块的 [`Self::placement`]；模组子类的 `super.getStateForPlacement` 也走这里。
    pub(crate) fn vanilla_placement(&self, id: BlockId, c: &Ctx) -> Option<BlockId> {
        let r = reg();
        let b = r.block(id);
        let p = c.pos;
        let look = c.looking();
        let front = c.facing();
        let back = opposite(front);
        let here = self.get(p);
        // 放在水源里：能含水的就含水
        let wet = r.state(here).water() && r.state(here).fluid_amount() == 8;
        let id = withb(id, "waterlogged", wet);
        // 沉浸工程：PlacementLimitation 定朝向；变压器、电流表要上面有地方放占位格
        if let Some(s) = self.desk_placement(id, &c.u, p) {
            return s;
        }
        if crate::level::kind(id) == crate::level::Kind::IePost && !self.post_room(p) {
            return None;
        }
        if crate::level::kind(id) == crate::level::Kind::Tech {
            if !self.ie_room(id, p, &c.u) {
                return None;
            }
            if let Some(s) = self.ie_facing(id, &c.u, p) {
                return Some(s);
            }
        }
        // 挨个方向试，哪个站得住就用哪个。
        let try_walls = |s: &Self, toward: bool| {
            look.iter().filter(|&&d| horizontal(d)).map(|&d| face(id, if toward { d } else { opposite(d) })).find(|&q| s.survives(q, p))
        };
        let top_half = c.u.face == DOWN || c.u.face != UP && c.upper();
        for class in b.class.split('>') {
            return Some(match class {
                "AbstractBedBlock" => {
                    // 床头要放得下，还要在世界边界里面
                    let head = p + vec(front);
                    let other = self.get(head);
                    if !self.replaceable(other, c) || !self.lv.border.bounds().has_block(head) {
                        return None;
                    }
                    face(id, front)
                }
                "AbstractFurnaceBlock" | "CarvedPumpkinBlock" | "ChiseledBookShelfBlock" | "CopperGolemStatueBlock" | "DiodeBlock" | "EnderChestBlock" | "GlazedTerracottaBlock"
                | "ShelfBlock" | "StonecutterBlock" | "VaultBlock" | "BeehiveBlock" => face(id, back),
                "SkullBlock" => with(id, "rotation", segment(c.u.yaw)),
                "WallSkullBlock" => {
                    let d = look.iter().copied().find(|&d| horizontal(d) && !self.replaceable(self.get(p + vec(d)), c))?;
                    face(id, opposite(d))
                }
                "AmethystClusterBlock" | "LightningRodBlock" | "ShulkerBoxBlock" => face(id, c.u.face),
                "AnvilBlock" => face(id, cw(front)),
                "BambooStalkBlock" => {
                    let (under, above) = (self.get(p + vec(DOWN)), self.get(p + vec(UP)));
                    if !tag(under, "supports_bamboo") {
                        return None;
                    }
                    if named(under, "bamboo_sapling") {
                        with(id, "age", "0")
                    } else if named(under, "bamboo") {
                        with(id, "age", if num(under, "age") > 0 { "1" } else { "0" })
                    } else if named(above, "bamboo") {
                        with(id, "age", r.get(above, "age").unwrap())
                    } else {
                        base("bamboo_sapling")
                    }
                }
                "BannerBlock" | "StandingSignBlock" => with(id, "rotation", segment(c.u.yaw + 180.0)),
                "WallBannerBlock" | "BaseCoralWallFanBlock" | "WallSignBlock" | "WallTorchBlock" | "RedstoneWallTorchBlock" | "ShelfMushroomBlock" | "TripWireHookBlock" => {
                    try_walls(self, false)?
                }
                "LadderBlock" => {
                    if !c.replace_clicked {
                        let q = self.get(p + vec(opposite(c.u.face)));
                        if r.same_block(q, id) && facing_of(q) == c.u.face {
                            return None;
                        }
                    }
                    try_walls(self, false)?
                }
                "CocoaBlock" => try_walls(self, true)?,
                "WallHangingSignBlock" => {
                    let hold = |s: &Self, f: usize, d: usize| {
                        let q = p + vec(d);
                        let n = s.get(q);
                        if tag(n, "wall_hanging_signs") { axis(facing_of(n)) == axis(f) } else { s.sturdy(q, opposite(d), Support::Full) }
                    };
                    let f = look.iter().filter(|&&d| horizontal(d) && axis(d) != axis(c.u.face)).map(|&d| opposite(d)).find(|&f| hold(self, f, cw(f)) || hold(self, f, ccw(f)))?;
                    face(id, f)
                }
                "CeilingHangingSignBlock" => {
                    let above = self.get(p + vec(UP));
                    let mut middle = !face_full(above, DOWN) || c.u.shift;
                    if tag(above, "all_hanging_signs") && !c.u.shift {
                        if is(above, "WallHangingSignBlock") {
                            middle &= axis(facing_of(above)) != axis(front);
                        } else {
                            // 朝向正好是四个正方向之一时才算同轴
                            let s = num(above, "rotation");
                            middle &= !(s % 4 == 0 && axis(from_yaw(s as f32 * 22.5)) == axis(front));
                        }
                    }
                    let rot = if middle { segment(c.u.yaw + 180.0) } else { segment(yaw_of(back)) };
                    with(withb(id, "attached", middle), "rotation", rot)
                }
                "BarrelBlock" | "DispenserBlock" | "PistonBaseBlock" => face(id, opposite(c.nearest_look())),
                "ObserverBlock" => face(id, c.nearest_look()),
                "CrafterBlock" => {
                    let f = opposite(c.nearest_look());
                    let up = match f {
                        DOWN => back,
                        UP => front,
                        _ => UP,
                    };
                    with(id, "orientation", &format!("{}_{}", DIR_NAMES[f], DIR_NAMES[up]))
                }
                "BaseRailBlock" => with(id, "shape", if axis(front) == 0 { "east_west" } else { "north_south" }),
                "BellBlock" => {
                    let f = c.u.face;
                    if !horizontal(f) {
                        let s = face(with(id, "attachment", if f == DOWN { "ceiling" } else { "floor" }), front);
                        if !self.survives(s, p) {
                            return None;
                        }
                        return Some(s);
                    }
                    let s = face(id, opposite(f));
                    let double = self.sturdy(p + vec(f), opposite(f), Support::Full) && self.sturdy(p + vec(opposite(f)), f, Support::Full);
                    let s = with(s, "attachment", if double { "double_wall" } else { "single_wall" });
                    if self.survives(s, p) {
                        return Some(s);
                    }
                    let floor = self.sturdy(p + vec(DOWN), UP, Support::Full);
                    let s = with(s, "attachment", if floor { "floor" } else { "ceiling" });
                    if !self.survives(s, p) {
                        return None;
                    }
                    s
                }
                "BigDripleafBlock" => {
                    let under = self.get(p + vec(DOWN));
                    face(id, if named(under, "big_dripleaf") || named(under, "big_dripleaf_stem") { facing_of(under) } else { back })
                }
                "CalibratedSculkSensorBlock" => face(id, front),
                "CampfireBlock" => face(withb(withb(id, "lit", !wet), "signal_fire", named(self.get(p + vec(DOWN)), "hay_block")), front),
                "CandleBlock" if r.same_block(here, id) => cycle_num(here, "candles", 4, 1),
                "SeaPickleBlock" if r.same_block(here, id) => cycle_num(here, "pickles", 4, 1),
                "TurtleEggBlock" if r.same_block(here, id) => cycle_num(here, "eggs", 4, 1),
                "SnowLayerBlock" if r.same_block(here, id) => cycle_num(here, "layers", 8, 1),
                "IeSawdustBlock" if r.same_block(here, id) => cycle_num(here, "layers", 9, 1),
                "FlowerBedBlock" | "LeafLitterBlock" => {
                    let k = if class == "FlowerBedBlock" { "flower_amount" } else { "segment_amount" };
                    if r.same_block(here, id) { cycle_num(here, k, 4, 1) } else { face(id, back) }
                }
                "ChestBlock" => {
                    let (mut f, mut t) = (back, "single");
                    if horizontal(c.u.face) && c.u.shift {
                        let side = opposite(c.u.face);
                        if let Some(nf) = self.chest_partner(id, p, side).filter(|&nf| axis(nf) != axis(side)) {
                            f = nf;
                            t = if ccw(nf) == side { "right" } else { "left" };
                        }
                    }
                    if t == "single" && !c.u.shift {
                        if self.chest_partner(id, p, cw(f)) == Some(f) {
                            t = "left";
                        } else if self.chest_partner(id, p, ccw(f)) == Some(f) {
                            t = "right";
                        }
                    }
                    with(face(id, f), "type", t)
                }
                "ChorusPlantBlock" => (0..6).fold(id, |s, d| {
                    let n = self.get(p + vec(d));
                    withb(s, DIR_NAMES[d], r.same_block(n, id) || named(n, "chorus_flower") || d == DOWN && tag(n, "supports_chorus_plant"))
                }),
                "CreakingHeartBlock" | "RotatedPillarBlock" => with(id, "axis", ["x", "y", "z"][axis(c.u.face)]),
                "DoorBlock" => {
                    if p.y >= self.height.max_y() ||!self.replaceable(self.get(p + vec(UP)), c) {
                        return None;
                    }
                    with(face(id, front), "hinge", self.hinge(c, front))
                }
                "SmallDripleafBlock" | "DoublePlantBlock" => {
                    if p.y >= self.height.max_y() ||!self.replaceable(self.get(p + vec(UP)), c) {
                        return None;
                    }
                    face(id, back)
                }
                "EndRodBlock" => {
                    let q = self.get(p + vec(opposite(c.u.face)));
                    face(id, if r.same_block(q, id) && facing_of(q) == c.u.face { opposite(c.u.face) } else { c.u.face })
                }
                "FaceAttachedHorizontalDirectionalBlock" => look
                    .iter()
                    .map(|&d| match d {
                        UP => face(with(id, "face", "ceiling"), front),
                        DOWN => face(with(id, "face", "floor"), front),
                        _ => face(with(id, "face", "wall"), opposite(d)),
                    })
                    .find(|&s| self.survives(s, p))?,
                "FenceBlock" => HORIZONTAL.iter().fold(id, |s, &d| withb(s, DIR_NAMES[d], self.fence_connects(id, p, d))),
                "IronBarsBlock" => HORIZONTAL.iter().fold(id, |s, &d| withb(s, DIR_NAMES[d], self.bars_connect(p, d))),
                "WallBlock" => self.wall_state(id, p, std::array::from_fn(|d| horizontal(d) && self.wall_connects(p, d))),
                "FenceGateBlock" => {
                    let side = cw(front);
                    let wall = tag(self.get(p + vec(side)), "walls") || tag(self.get(p + vec(opposite(side))), "walls");
                    withb(face(id, front), "in_wall", wall)
                }
                "GrowingPlantBlock" => {
                    let (head, body, g) = growing(b).unwrap();
                    let q = self.get(p + vec(g));
                    if named(q, head) || named(q, body) { base(body) } else { base(head) }
                }
                "HopperBlock" => face(id, if horizontal(c.u.face) { opposite(c.u.face) } else { DOWN }),
                // CatwalkStairsBlock.getStateForPlacement：朝玩家面朝的方向
                "IeCatwalkStairsBlock" => face(id, front),
                // StructuralArmBlockEntity.getFacingForPlacement：朝玩家面朝的方向；点底面、或者点侧面的上半截 = 贴顶
                "IeStructuralArmBlock" => withb(face(id, front), "ceiling", c.u.face == DOWN || c.u.face != UP && c.u.point.y - p.y as f64 > 0.5),
                "HugeMushroomBlock" => (0..6).fold(id, |s, d| withb(s, DIR_NAMES[d], !r.same_block(self.get(p + vec(d)), id))),
                "LanternBlock" => look.iter().filter(|&&d| !horizontal(d)).map(|&d| withb(id, "hanging", d == UP)).find(|&s| self.survives(s, p))?,
                "LeavesBlock" => withb(id, "persistent", true),
                "MangrovePropaguleBlock" => with(id, "age", "4"),
                "MossyCarpetBlock" => self.moss_state(id, p, true),
                "MultifaceBlock" => {
                    let old = r.same_block(here, id);
                    let d = look.iter().copied().find(|&d| !(old && on(here, DIR_NAMES[d])) && self.attach(p, d))?;
                    // 默认状态可能自带几个面，先清掉。
                    let empty = (0..6).fold(id, |s, k| withb(s, DIR_NAMES[k], false));
                    withb(if old { here } else { empty }, DIR_NAMES[d], true)
                }
                "VineBlock" => {
                    let old = r.same_block(here, id);
                    let s = if old { here } else { id };
                    match look.iter().copied().find(|&d| d != DOWN && !(old && on(here, DIR_NAMES[d])) && self.vine_support(id, p, d)) {
                        Some(d) => withb(s, DIR_NAMES[d], true),
                        None if old => here,
                        None => return None,
                    }
                }
                "FarmlandBlock" | "PathBlock" => {
                    if self.survives(id, p) {
                        id
                    } else {
                        world::DIRT
                    }
                }
                "RedstoneWireBlock" => self.wire_state(Self::wire_cross(), p),
                "ScaffoldingBlock" => self.scaffold_state(id, p),
                "SlabBlock" => {
                    if r.same_block(here, id) {
                        withb(with(here, "type", "double"), "waterlogged", false)
                    } else {
                        with(id, "type", if top_half { "top" } else { "bottom" })
                    }
                }
                "SnowyBlock" => withb(id, "snowy", tag(self.get(p + vec(UP)), "snow")),
                "SpeleothemBlock" => {
                    let want = if c.u.pitch > 0.0 { UP } else { DOWN };
                    let tip = [want, opposite(want)].into_iter().find(|&t| self.spike_ok(id, p, t))?;
                    with(with(id, "vertical_direction", DIR_NAMES[tip]), "thickness", self.spike_thickness(id, p, tip, !c.u.shift))
                }
                "StairBlock" => {
                    let s = with(face(id, front), "half", if top_half { "top" } else { "bottom" });
                    with(s, "shape", self.stairs_shape(s, p))
                }
                "TrapDoorBlock" => {
                    if !c.replace_clicked && horizontal(c.u.face) {
                        with(face(id, c.u.face), "half", if c.upper() { "top" } else { "bottom" })
                    } else {
                        with(face(id, back), "half", if c.u.face == UP { "bottom" } else { "top" })
                    }
                }
                "TripWireBlock" => HORIZONTAL.iter().fold(id, |s, &d| {
                    let n = self.get(p + vec(d));
                    withb(s, DIR_NAMES[d], if named(n, "tripwire_hook") { facing_of(n) == opposite(d) } else { r.same_block(n, id) })
                }),
                _ => continue,
            });
        }
        Some(id)
    }

    fn hinge(&self, c: &Ctx, f: usize) -> &'static str {
        let r = reg();
        let full = |q: IVec3| r.state(self.get(q)).flag(flag::COLLISION_FULL) as i32;
        let door = |q: IVec3| {
            let id = self.get(q);
            is(id, "DoorBlock") && r.is(id, "half", "lower")
        };
        let (l, rt) = (c.pos + vec(ccw(f)), c.pos + vec(cw(f)));
        let bal = -full(l) - full(l + vec(UP)) + full(rt) + full(rt + vec(UP));
        let (dl, dr) = (door(l), door(rt));
        if (dl && !dr) || bal > 0 {
            return "right";
        }
        if (dr && !dl) || bal < 0 {
            return "left";
        }
        let v = vec(f);
        let (x, z) = (c.u.point.x - c.pos.x as f64, c.u.point.z - c.pos.z as f64);
        let left = (v.x >= 0 || z >= 0.5) && (v.x <= 0 || z <= 0.5) && (v.z >= 0 || x <= 0.5) && (v.z <= 0 || x >= 0.5);
        if left { "left" } else { "right" }
    }

    /// 玩家放方块：和 `place` 一样，另外触发放置事件；被取消返回 None（调用方不扣物品、不出声）。
    /// 有处理器时照 NeoForge 记快照的做法走 [`Self::place_hooked`]（vanilla-parity design.md D8）。
    pub fn place_as(&mut self, item: BlockId, u: Use, who: &crate::hooks::Actor) -> Option<(IVec3, BlockId)> {
        let (p, state) = self.plan(item, u, &who.player.bbox())?;
        self.place_state_as(p, state, u, who)
    }

    /// 同上，放在哪、什么状态已经定了。
    pub(crate) fn place_state_as(&mut self, p: IVec3, state: BlockId, u: Use, who: &crate::hooks::Actor) -> Option<(IVec3, BlockId)> {
        if self.lv.hooks.has::<crate::hooks::PlaceBlock>() {
            return self.place_hooked(p, state, u, who);
        }
        self.placer_use = Some(u);
        let r = self.put_placed(p, state);
        self.placer_use = None;
        Some(r)
    }

    /// 有放置事件处理器时放方块（NeoForge `CommonHooks.onPlaceItemIntoWorld`，vanilla-parity design.md D8）：
    /// 1. 用 `put` 悄悄写上主格（床、门、双格植物连另一半），不引起任何后果（记快照期间推迟的 `onPlace`、通知）；
    /// 2. 发放置事件（处理器读到的是写上以后的），交出的命令马上执行；
    /// 3. 取消：倒着把每一格 `set` 回原来的方块（`BlockSnapshot.restoreToLocation`，邻居收到一次形状更新），返回 None；
    /// 4. 放行：主格还是同一种方块（状态可能被形状更新改了）就撤掉悄悄写的、按现在的状态正式 `put_placed`；
    ///    主格被命令换成别的方块就不动它，别的格子还保持悄悄写的
    ///    先写回原来的、再 `set` 成悄悄写的（补上写入后果），返回主格现在的方块。
    #[inline(never)]
    fn place_hooked(&mut self, p: IVec3, state: BlockId, u: Use, who: &crate::hooks::Actor) -> Option<(IVec3, BlockId)> {
        let mut snap = [(p, self.get(p), state); 2];
        let mut n = 1;
        self.put(p, state);
        if let Some((q, s)) = other_half(p, state) {
            snap[1] = (q, self.get(q), s);
            n = 2;
            self.put(q, s);
        }
        let snap = &snap[..n];
        let mut ev = crate::hooks::PlaceBlock { pos: p, state, actor: who, cancel: false };
        let (cmds, layer) = self.fire_later::<crate::hooks::PlaceBlock>(&mut ev);
        self.exec(cmds, layer);
        if ev.cancel {
            // 还原期间形状更新拆掉另一半不掉东西（NeoForge `restoringBlockSnapshots` 压住掉落）
            let keep = std::mem::replace(&mut self.set_flags, crate::behavior::UPDATE_ALL);
            let quiet = std::mem::replace(&mut self.quiet, Some(reg().state(state).block));
            for &(q, was, _) in snap.iter().rev() {
                self.set(q, was);
            }
            self.set_flags = keep;
            self.flush();
            self.quiet = quiet;
            return None;
        }
        let now = self.get(p);
        if reg().same_block(now, state) {
            // `set` 看到新旧一样会直接返回：先撤掉悄悄写的，再和没有处理器时一样放
            for &(q, was, _) in snap {
                self.put(q, was);
            }
            self.placer_use = Some(u);
            let r = self.put_placed(p, now);
            self.placer_use = None;
            return Some(r);
        }
        for &(q, was, s) in &snap[1..] {
            if self.get(q) == s {
                self.put(q, was);
                self.set(q, s);
            }
        }
        Some((p, self.get(p)))
    }

    /// BlockItem.useOn：把手里的方块放下去。`player` = 玩家碰撞箱。成功返回 (位置, 状态)。
    pub fn place(&mut self, item: BlockId, u: Use, player: &Aabb) -> Option<(IVec3, BlockId)> {
        let (p, state) = self.plan(item, u, player)?;
        self.placer_use = Some(u);
        let r = self.put_placed(p, state);
        self.placer_use = None;
        Some(r)
    }

    /// BlockItem.getPlacementState：这样点一下会放成什么状态（放不下 = None），不动世界。
    pub fn placement_state(&mut self, item: BlockId, u: Use, player: &Aabb) -> Option<BlockId> {
        self.plan(item, u, player).map(|(_, s)| s)
    }

    /// BlockState.canBeReplaced(BlockPlaceContext)：拿着 item 这样点，那一格能不能直接被换掉。
    pub fn can_replace(&self, item: BlockId, u: Use) -> bool {
        let c = Ctx { u, pos: u.pos, replace_clicked: true, item };
        self.replaceable(self.get(u.pos), &c)
    }

    /// 放成这个确切的状态，再做放下以后的事（床头、门上半、铁轨接上……；BlockItem.setBlockOnly + Block.setPlacedBy）。
    /// 床头、门上半、双格植物上半的位置和状态见 [`other_half`]。
    pub fn put_placed(&mut self, p: IVec3, state: BlockId) -> (IVec3, BlockId) {
        let r = reg();
        self.set(p, state);
        let b = r.block(state);
        if let Some((q, s)) = other_half(p, state) {
            self.set(q, s);
        } else if b.is("MossyCarpetBlock") {
            self.moss_topper(p);
        } else if b.is("BaseRailBlock") {
            Rail::at(self, p).place(self);
        } else if crate::level::kind(state) == crate::level::Kind::Tech {
            self.ie_placed(p, state);
        } else if crate::level::kind(state) == crate::level::Kind::IePost {
            self.post_placed(p, state);
        } else if crate::level::kind(state) == crate::level::Kind::Mod {
            self.mod_placed_by(p);
        }
        // 原版类的子类重写了 setPlacedBy：原版那一份（门的上半……）上面已经做了，再调它的
        if crate::behavior::overridden(state, crate::behavior::over::PLACED_BY) {
            self.mod_placed_by(p);
        }
        (p, self.get(p))
    }

    /// 放在哪、放成什么（BlockItem.place 里 setBlock 之前那些）。
    pub(crate) fn plan(&mut self, item: BlockId, u: Use, player: &Aabb) -> Option<(IVec3, BlockId)> {
        let r = reg();
        // 没有方块物品的方块（精妙背包那种）也能放，就放它自己
        let it = r.item_of(item);
        if it.is_none() && r.as_block(item).is_none() {
            return None;
        }
        let mut c = Ctx { u, pos: u.pos, replace_clicked: true, item };
        c.replace_clicked = self.replaceable(self.get(u.pos), &c);
        if !c.replace_clicked {
            c.pos = u.pos + vec(u.face);
            if !self.replaceable(self.get(c.pos), &c) {
                return None;
            }
        }
        if !self.height.contains(c.pos.y) {
            return None;
        }
        // ScaffoldingBlockItem：点在脚手架上时沿着方向找到头再放。
        if named(item, "scaffolding") {
            if !named(self.get(c.pos), "scaffolding") {
                if self.scaffold_distance(c.pos) == 7 {
                    return None;
                }
            } else {
                let d = if u.shift {
                    if u.inside { opposite(u.face) } else { u.face }
                } else if u.face == UP {
                    c.facing()
                } else {
                    UP
                };
                let (mut q, mut steps) = (c.pos + vec(d), 0);
                loop {
                    if steps >= 7 || !self.height.contains(q.y) {
                        return None;
                    }
                    let s = self.get(q);
                    if !named(s, "scaffolding") {
                        if !self.replaceable(s, &c) {
                            return None;
                        }
                        c.pos = q;
                        break;
                    }
                    q += vec(d);
                    steps += horizontal(d) as i32;
                }
            }
        }
        // 模组的方块物品改放的地方（BlockItem.updatePlacementContext）
        if let Some(b) = crate::item_behavior::of(item) {
            let hit = crate::behavior::Hit { pos: u.pos, face: u.face, point: u.point, inside: u.inside };
            let (q, d) = b.update_placement_context(&crate::behavior::BlockView { v: &*self }, &hit, u.shift, (c.pos, u.face))?;
            if q != c.pos {
                if !self.height.contains(q.y) || !self.replaceable(self.get(q), &c) {
                    return None;
                }
                (c.pos, c.u.face, c.replace_clicked) = (q, d, true);
            }
        }
        // 精妙背包：背包不是方块物品，直接拿方块状态来放
        let own = match it.and_then(|i| i.block) {
            Some(b) => r.blocks[b as usize].base,
            None if r.as_block(item).is_some() => item,
            None => return None,
        };
        let free = |id: BlockId, p: IVec3| {
            let o = r.shape_offset(id, p.x, p.z);
            named(id, "scaffolding")
                || !r.collision(id).iter().any(|b| {
                    let at = |i: usize| p.as_dvec3() + DVec3::new((b[i] + o[0]) as f64, (b[i + 1] + o[1]) as f64, (b[i + 2] + o[2]) as f64);
                    Aabb { min: at(0), max: at(3) }.intersects(player)
                })
        };
        let state = match it.and_then(|i| Some((i.wall?, i.hanging))) {
            // StandingAndWallBlockItem：按看的方向决定立着还是贴墙。
            Some((w, hanging)) => {
                let attach = if hanging { UP } else { DOWN };
                let wall = self.placement(r.blocks[w as usize].base, &c);
                let stand = self.placement(own, &c);
                c.looking()
                    .into_iter()
                    .filter(|&d| d != opposite(attach))
                    .find_map(|d| if d == attach { stand } else { wall }.filter(|&s| self.survives(s, c.pos)))?
            }
            None => self.placement(own, &c)?,
        };
        if !(self.survives(state, c.pos) || is(state, "ScaffoldingBlock")) || !free(state, c.pos) {
            return None;
        }
        Some((c.pos, state))
    }

    /// MossyCarpetBlock.setPlacedBy：往上长一截，四面各一半机会。
    fn moss_topper(&mut self, p: IVec3) {
        let up = p + vec(UP);
        let prev = self.get(up);
        let me = base("pale_moss_carpet");
        let same = reg().same_block(prev, me);
        if same && on(prev, "bottom") || !same && prev != AIR && !reg().state(prev).flag(flag::REPLACEABLE) {
            return;
        }
        let mut s = self.moss_state(withb(me, "bottom", false), up, true);
        for d in HORIZONTAL {
            if self.random() & 1 == 0 {
                s = with(s, DIR_NAMES[d], "none");
            }
        }
        if Self::moss_has_faces(s) && s != prev {
            self.set(up, s);
        }
    }
}

/// 原版 RailState：铁轨怎么跟旁边的铁轨接上。
struct Rail {
    pos: IVec3,
    state: BlockId,
    straight: bool,
    links: Vec<IVec3>,
}

/// 弯轨的名字 → 两头的方向。
const CURVES: [(&str, usize, usize); 4] = [("south_east", S, E), ("south_west", S, W), ("north_west", N, W), ("north_east", N, E)];

impl Rail {
    fn at(e: &Edits, pos: IVec3) -> Self {
        let state = e.get(pos);
        let mut r = Self { pos, state, straight: !named(state, "rail"), links: Vec::new() };
        r.relink(reg().get(state, "shape").unwrap_or("north_south"));
        r
    }

    fn relink(&mut self, shape: &str) {
        let p = self.pos;
        self.links = if let Some(up) = shape.strip_prefix("ascending_").map(dir_named) {
            vec![p + vec(up) + vec(UP), p + vec(opposite(up))]
        } else if let Some(c) = CURVES.iter().find(|c| c.0 == shape) {
            vec![p + vec(c.1), p + vec(c.2)]
        } else if shape == "east_west" {
            vec![p + vec(W), p + vec(E)]
        } else {
            vec![p + vec(N), p + vec(S)]
        };
    }

    fn near(e: &Edits, p: IVec3) -> Option<Self> {
        [p, p + vec(UP), p + vec(DOWN)].into_iter().find(|&q| is_rail(e.get(q))).map(|q| Self::at(e, q))
    }

    fn links_to(&self, p: IVec3) -> bool {
        self.links.iter().any(|l| l.x == p.x && l.z == p.z)
    }

    fn drop_soft(&mut self, e: &Edits) {
        let me = self.pos;
        self.links = self.links.iter().filter_map(|&l| Self::near(e, l).filter(|r| r.links_to(me)).map(|r| r.pos)).collect();
    }

    fn can_link(&self, o: &Rail) -> bool {
        self.links_to(o.pos) || self.links.len() != 2
    }

    fn neighbour(&self, e: &Edits, d: usize) -> bool {
        Self::near(e, self.pos + vec(d)).is_some_and(|mut r| {
            r.drop_soft(e);
            r.can_link(self)
        })
    }

    /// 直轨旁边高一格有铁轨就变成上坡。
    fn slope(&self, e: &Edits, shape: &'static str) -> &'static str {
        let up = |d: usize| is_rail(e.get(self.pos + vec(d) + vec(UP)));
        match shape {
            "north_south" if up(S) => "ascending_south",
            "north_south" if up(N) => "ascending_north",
            "east_west" if up(W) => "ascending_west",
            "east_west" if up(E) => "ascending_east",
            s => s,
        }
    }

    fn connect_to(&mut self, e: &mut Edits, o: IVec3) {
        self.links.push(o);
        let c: [bool; 6] = std::array::from_fn(|d| horizontal(d) && self.links_to(self.pos + vec(d)));
        let mut shape = "north_south";
        if c[W] || c[E] {
            shape = "east_west";
        }
        if !self.straight
            && let Some(q) = CURVES.iter().find(|q| c[q.1] && c[q.2] && !c[opposite(q.1)] && !c[opposite(q.2)])
        {
            shape = q.0;
        }
        self.state = with(self.state, "shape", self.slope(e, shape));
        e.set(self.pos, self.state);
    }

    fn place(mut self, e: &mut Edits) {
        let default = if reg().is(self.state, "shape", "east_west") { "east_west" } else { "north_south" };
        let c: [bool; 6] = std::array::from_fn(|d| horizontal(d) && self.neighbour(e, d));
        let (ns, ew) = (c[N] || c[S], c[W] || c[E]);
        let mut shape = match (ns, ew) {
            (true, false) => "north_south",
            (false, true) => "east_west",
            _ => default,
        };
        if !self.straight && ns && ew {
            // 两边都有时拐弯；三四个方向都有时按原版的优先顺序（东南最后覆盖）。
            for k in [2, 3, 1, 0] {
                let q = CURVES[k];
                if c[q.1] && c[q.2] {
                    shape = q.0;
                }
            }
        }
        let shape = self.slope(e, shape);
        self.relink(shape);
        self.state = with(self.state, "shape", shape);
        e.set(self.pos, self.state);
        for l in self.links.clone() {
            if let Some(mut n) = Self::near(e, l) {
                n.drop_soft(e);
                if n.can_link(&self) {
                    n.connect_to(e, self.pos);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::HashMap;
    struct Sim(HashMap<IVec3, BlockId>, Level);

    impl Sim {
        fn new() -> Self {
            Self(HashMap::new(), Level::new(7))
        }
        fn get(&self, p: IVec3) -> BlockId {
            self.0.get(&p).copied().unwrap_or(if p.y < 10 { world::STONE } else { AIR })
        }
        /// 在这个世界上做一批改动并写回。
        fn edit<R>(&mut self, f: impl FnOnce(&mut Edits) -> R) -> R {
            let map = &self.0;
            let g = |p: IVec3| map.get(&p).copied().unwrap_or(if p.y < 10 { world::STONE } else { AIR });
            let mut e = Edits::new(&g, &mut self.1);
            let r = f(&mut e);
            let list = e.finish();
            for (p, id) in list {
                self.0.insert(IVec3::from(p), id);
            }
            r
        }
        /// 在 `pos` 这一格的 `face` 面上放。
        fn put(&mut self, name: &str, pos: [i32; 3], face: usize, yaw: f32, dy: f64) -> Option<(IVec3, BlockId)> {
            let item = reg().default_of(name).unwrap_or_else(|| panic!("没有 {name}"));
            let pos = IVec3::from(pos);
            let n = vec(face).as_dvec3() * 0.5;
            let mut point = pos.as_dvec3() + 0.5 + n;
            if horizontal(face) {
                point.y = pos.y as f64 + dy;
            }
            let u = Use { pos, face, point, inside: false, yaw, pitch: if face == UP { 60.0 } else { 0.0 }, shift: false };
            let far = Aabb::at_feet(DVec3::new(1000.0, 10.0, 0.0), 0.6, 1.8);
            self.edit(|e| e.place(item, u, &far))
        }
        fn name(&self, p: [i32; 3]) -> String {
            reg().full_name(self.get(IVec3::from(p)))
        }
        fn prop(&self, p: [i32; 3], k: &str) -> &'static str {
            reg().get(self.get(IVec3::from(p)), k).unwrap_or("?")
        }
        fn dig(&mut self, p: [i32; 3]) -> usize {
            self.1.events.clear();
            self.edit(|e| e.set(IVec3::from(p), AIR));
            self.1.events.iter().filter(|e| matches!(e, crate::level::Event::Broke { .. })).count()
        }
    }

    #[test]
    fn indirect_write_limits() {
        use crate::behavior::{BlockCtx, UPDATE_LIMIT};
        Sim::new().edit(|e| {
            let mut c = BlockCtx { e };
            let p = IVec3::new(0, 10, 0);
            let fence = base("oak_fence");
            c.e.put(p + IVec3::X, fence);
            c.e.shape_depth = UPDATE_LIMIT;
            let budget = c.e.budget;
            assert!(c.set(p, world::STONE));
            assert_eq!(c.get(p), world::STONE);
            assert_eq!(c.get(p + IVec3::X), fence);
            assert_eq!(c.e.budget, budget);
            c.e.shape_depth = UPDATE_LIMIT - 1;
            assert!(c.set(p, AIR));
            assert!(c.set(p, world::STONE));
            assert!(reg().is(c.get(p + IVec3::X), "west", "true"));
            assert_eq!(c.e.shape_depth, UPDATE_LIMIT - 1);
            c.e.budget = 1;
            let mut calls = 0;
            c.e.run_indirect(|e| {
                assert_eq!(e.budget, 1);
                e.run_indirect(|e| {
                    calls += 1;
                    assert_eq!(e.budget, 0);
                    assert!((BlockCtx { e }).set(p, AIR));
                    assert_eq!(e.get(p), AIR);
                });
                e.run_indirect(|_| panic!("预算用尽仍调了嵌套回调"));
            });
            c.e.run_indirect(|_| calls += 1);
            assert_eq!(calls, 2);
            assert!(!c.e.in_indirect);
        });
    }

    #[test]
    fn known_shape_only_applies_to_outer_write() {
        use crate::behavior::{BlockCtx, UPDATE_CLIENTS, UPDATE_KNOWN_SHAPE};
        let flags = UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE;
        for via_ctx in [true, false] {
            Sim::new().edit(|e| {
                let p = IVec3::new(0, 10, 0);
                let q = p + IVec3::Y;
                let pump = reg().default_of("fluid_pump").unwrap();
                let fence = base("oak_fence");
                e.put(p, pump);
                e.put(q, withb(pump, "multiblockslave", true));
                e.put(p - IVec3::X, fence);
                e.put(q + IVec3::X, withb(fence, "west", true));
                assert!(on(e.get(q + IVec3::X), "west"));

                // 下半格换成石头时跳过形状更新，连带拆掉上半格的 Edits::set 仍要更新栅栏。
                if via_ctx {
                    assert!((BlockCtx { e }).set_block(p, world::STONE, flags));
                } else {
                    e.set_with(p, world::STONE, flags);
                }
                assert_eq!(e.get(p), world::STONE);
                assert_eq!(e.get(q), AIR);
                assert_eq!(e.get(p - IVec3::X), fence);
                assert_eq!(e.get(q + IVec3::X), fence);
            });
        }
    }

    #[test]
    fn powered_wire_on_place() {
        for dy in [0, 1] {
            let mut sim = Sim::new();
            let p = IVec3::new(0, 10, 0);
            let q = p + IVec3::new(1, dy, 0);
            sim.0.insert(p - IVec3::X, base("redstone_block"));
            sim.0.insert(q - IVec3::Y, world::STONE);
            sim.0.insert(q, reg().parse("redstone_wire[east=none,north=side,power=0,south=side,west=none]").unwrap());
            sim.edit(|e| {
                let wire = e.wire_state(Edits::wire_cross(), p);
                e.set_flags = 18;
                assert!(e.set_with_limit(p, wire, 0));
                e.flush();
            });
            assert_eq!(sim.prop(p.to_array(), "power"), "15");
            assert_eq!(sim.prop(q.to_array(), "west"), "side");
            assert_eq!(sim.prop(q.to_array(), "power"), "14");
        }
    }

    #[test]
    fn powered_observer_on_place_skips_shapes() {
        for powered in [false, true] {
            let mut sim = Sim::new();
            let p = IVec3::new(0, 10, 0);
            sim.0.insert(p + IVec3::X, base("oak_fence"));
            sim.edit(|e| e.set(p, withb(base("observer"), "powered", powered)));
            assert_eq!(sim.prop([0, 10, 0], "powered"), "false");
            assert_eq!(sim.prop([1, 10, 0], "west"), if powered { "false" } else { "true" });
        }
    }

    #[test]
    fn shape_destruction_only_on_server() {
        for client in [false, true] {
            let mut sim = Sim::new();
            sim.1.client_side = client;
            let p = IVec3::new(0, 10, 0);
            let torch = reg().default_of("torch").unwrap();
            sim.0.insert(p, world::STONE);
            sim.0.insert(p + IVec3::Y, torch);
            sim.edit(|e| e.set(p, AIR));
            assert_eq!(sim.get(p + IVec3::Y), if client { torch } else { AIR });
        }
    }

    #[test]
    fn valid_chunk_boundary() {
        Sim::new().edit(|e| {
            for (x, valid) in [(-33_552_977, false), (-33_552_976, true), (33_552_991, true), (33_552_992, false)] {
                assert_eq!(e.set_with_limit(IVec3::new(x, 10, 0), world::STONE, 0), valid);
            }
        });
    }

    #[test]
    fn shape_destruction_keeps_remaining_limit() {
        let mut sim = Sim::new();
        let base = IVec3::new(0, 10, 0);
        let torch = reg().default_of("torch").unwrap();
        sim.0.insert(base, world::STONE);
        sim.0.insert(base + IVec3::Y, torch);
        sim.0.insert(base + IVec3::Y * 2, torch);
        sim.edit(|e| e.set_with_limit(base, AIR, 1));
        assert_eq!(sim.get(base + IVec3::Y), AIR);
        assert_eq!(sim.get(base + IVec3::Y * 2), torch);
    }

    #[test]
    fn slabs_and_stairs() {
        let mut s = Sim::new();
        s.put("oak_slab", [0, 9, 0], UP, 0.0, 0.0).unwrap();
        assert_eq!(s.prop([0, 10, 0], "type"), "bottom");
        s.put("oak_slab", [0, 10, 0], UP, 0.0, 0.0).unwrap();
        assert_eq!(s.prop([0, 10, 0], "type"), "double");
        // 朝南的楼梯，旁边放一个朝东的 → 拐角。
        s.put("oak_stairs", [5, 9, 5], UP, 0.0, 0.0).unwrap();
        assert_eq!(s.prop([5, 10, 5], "facing"), "south");
        s.put("oak_stairs", [5, 9, 6], UP, 270.0, 0.0).unwrap();
        assert_ne!(s.prop([5, 10, 5], "shape"), "straight", "{}", s.name([5, 10, 5]));
    }

    #[test]
    fn connections() {
        let mut s = Sim::new();
        for x in 0..3 {
            s.put("oak_fence", [x, 9, 0], UP, 0.0, 0.0).unwrap();
            s.put("glass_pane", [x, 9, 4], UP, 0.0, 0.0).unwrap();
            s.put("cobblestone_wall", [x, 9, 8], UP, 0.0, 0.0).unwrap();
        }
        for (z, yes) in [(0, "true"), (4, "true"), (8, "low")] {
            assert_eq!((s.prop([1, 10, z], "east"), s.prop([1, 10, z], "west")), (yes, yes), "{}", s.name([1, 10, z]));
        }
        assert_eq!(s.prop([1, 10, 8], "up"), "false");
        assert_eq!(s.prop([0, 10, 8], "up"), "true");
        s.dig([0, 10, 0]);
        assert_eq!(s.prop([1, 10, 0], "west"), "false");
    }

    #[test]
    fn two_part_blocks() {
        let mut s = Sim::new();
        s.put("oak_door", [0, 9, 0], UP, 0.0, 0.0).unwrap();
        assert_eq!((s.prop([0, 10, 0], "half"), s.prop([0, 11, 0], "half")), ("lower", "upper"));
        // 开门两半一起动。
        let u = Use { pos: IVec3::new(0, 11, 0), face: N, point: DVec3::ZERO, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
        let mut hand = crate::uses::Hand { held: &mut None, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: Vec::new(), hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (crate::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
        assert_eq!(s.edit(|e| e.use_block(&u, &mut hand)), crate::uses::Did::Done);
        assert_eq!((s.prop([0, 10, 0], "open"), s.prop([0, 11, 0], "open")), ("true", "true"));
        // 挖掉脚下的石头，整扇门掉。
        assert!(s.dig([0, 9, 0]) >= 1);
        assert_eq!((s.name([0, 10, 0]), s.name([0, 11, 0])), ("air".into(), "air".into()));
        s.put("red_bed", [5, 9, 5], UP, 0.0, 0.0).unwrap();
        assert_eq!(s.prop([5, 10, 6], "part"), "head");
        s.dig([5, 10, 5]);
        assert_eq!(s.name([5, 10, 6]), "air");
    }

    #[test]
    fn attached() {
        let mut s = Sim::new();
        s.0.insert(IVec3::new(0, 10, 0), world::STONE);
        s.put("torch", [0, 10, 0], E, 90.0, 0.5).unwrap();
        assert_eq!((s.name([1, 10, 0]).split('[').next().unwrap(), s.prop([1, 10, 0], "facing")), ("wall_torch", "east"));
        s.put("torch", [0, 10, 0], UP, 90.0, 0.5).unwrap();
        assert_eq!(s.name([0, 11, 0]), "torch");
        assert_eq!(s.dig([0, 10, 0]), 2);
        assert_eq!(s.name([1, 10, 0]), "air");
        // 花要种在土上。
        assert!(s.put("dandelion", [9, 9, 9], UP, 0.0, 0.0).is_none());
        s.0.insert(IVec3::new(9, 9, 9), world::GRASS);
        assert!(s.put("dandelion", [9, 9, 9], UP, 0.0, 0.0).is_some());
    }

    #[test]
    fn chests_and_rails() {
        let mut s = Sim::new();
        s.put("chest", [0, 9, 0], UP, 180.0, 0.0).unwrap();
        s.put("chest", [1, 9, 0], UP, 180.0, 0.0).unwrap();
        let t = (s.prop([0, 10, 0], "type"), s.prop([1, 10, 0], "type"));
        assert!(t == ("left", "right") || t == ("right", "left"), "{t:?}");
        for (x, z) in [(5, 5), (6, 5), (6, 6)] {
            s.put("rail", [x, 9, z], UP, 0.0, 0.0).unwrap();
        }
        assert_eq!(s.prop([6, 10, 5], "shape"), "south_west", "{}", s.name([6, 10, 5]));
    }

    /// 每种物品都在平地、墙面、天花板上放一遍：不能崩，不能放出站不住的东西。
    #[test]
    fn every_item_places() {
        let r = reg();
        let mut never = Vec::new();
        for it in &r.items {
            let Some(b) = it.block else { continue };
            let name = r.blocks[b as usize].name;
            let mut ok = false;
            for ground in ["grass_block", "stone", "sand", "farmland", "jungle_log", "end_stone", "mycelium"] {
                for (f, y) in [(UP, 9), (N, 12), (DOWN, 15)] {
                    let mut s = Sim::new();
                    s.0.insert(IVec3::new(0, y, 0), r.default_of(ground).unwrap());
                    let water = r.default_of("water").unwrap();
                    // 稻子种在水源里
                    if ["kelp", "seagrass", "rice_crop"].contains(&name) {
                        s.0.insert(IVec3::new(0, y + 1, 0), water);
                    }
                    if ["sugar_cane", "lily_pad", "frogspawn"].contains(&name) {
                        for q in [[1, y, 0], [0, y - 1, 1]] {
                            s.0.insert(IVec3::from(q), water);
                        }
                    }
                    if ["lily_pad", "frogspawn"].contains(&name) {
                        s.0.insert(IVec3::new(0, y, 0), water);
                    }
                    // 睡莲、蛙卵点在水面上：算点了水上面那格
                    let on_water = ["lily_pad", "frogspawn"].contains(&name) as i32;
                    if let Some((p, id)) = s.put(name, [0, y + on_water, 0], f, 30.0, 0.5) {
                        ok = true;
                        assert!(s.edit(|e| e.survives(id, p)), "{name} 放出来站不住：{}", r.full_name(id));
                    }
                }
            }
            if !ok {
                never.push(name);
            }
        }
        assert!(never.is_empty(), "这些哪都放不下：{never:?}");
    }
}
