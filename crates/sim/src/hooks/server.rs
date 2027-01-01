//! 模组指令要用的服务端接口（openspec 变更 ftb-essentials-mod，design.md D2）。
//!
//! 名字照 26.3：`ServerPlayer.teleportTo`、`openMenu`、`Abilities`、`ServerLevel.getHeightmapPos`；语言表照 NeoForge 模组 jar 里的
//! `assets/<modId>/lang/<代码>.json`。

use super::command::{CommandError, Text};
use super::{AttachKey, AttachData, Cmd, Ctx, Hooks, Registrar};
use crate::collide::{BlockHit, Blocks};
use crate::item::{Slot, Stack};
use crate::level::View;
use crate::place::{Edits, dir_of};
use glam::{DVec3, IVec3};
use std::collections::HashMap;
use world::BlockId;

// ---------------- 只读的服务端 ----------------

/// 指令执行时能问的事（`ServerPlayer`、`ServerLevel`）。只在这条指令执行期间有效。
pub trait ServerView {
    /// 物品栏第几格（编号同 [`Cmd::SetInventorySlot`]，前 9 格是快捷栏）；超出的是空的。
    fn item(&self, slot: usize) -> Slot;
    /// 主手是快捷栏第几格。
    fn selected(&self) -> usize;
    /// 世界出生点和朝向（`getSharedSpawnPos`、`getSharedSpawnAngle`）。
    fn shared_spawn(&self) -> (IVec3, f32);
    /// 玩家的重生点和朝向（`getRespawnPosition`、`getRespawnAngle`）。
    fn respawn_position(&self) -> Option<(IVec3, f32)>;
    /// 视距（区块）。
    fn view_distance(&self) -> i32;
    /// 那一列最上面挡人的东西（或水面）上面一格的 y，树叶不算（`Heightmap.Types.MOTION_BLOCKING_NO_LEAVES`）。
    /// 没加载的列照地形算，不会因此加载；None = 还不知道。
    fn surface(&self, x: i32, z: i32) -> Option<i32>;
    /// 那里的群系是不是 `name`（群系名，或者 `#` 开头的标签）；不要求加载过。没有群系的世界是 false。
    fn biome_is(&self, p: IVec3, name: &str) -> bool;
}

/// 什么都没有的服务端（没有宿主的地方用）。
pub struct NoServer;

impl ServerView for NoServer {
    fn item(&self, _: usize) -> Slot {
        None
    }
    fn selected(&self) -> usize {
        0
    }
    fn shared_spawn(&self) -> (IVec3, f32) {
        (IVec3::ZERO, 0.0)
    }
    fn respawn_position(&self) -> Option<(IVec3, f32)> {
        None
    }
    fn view_distance(&self) -> i32 {
        10
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        None
    }
    fn biome_is(&self, _: IVec3, _: &str) -> bool {
        false
    }
}

/// `Cmd::OpenMenu` 能开的原版菜单（`MenuType`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VanillaMenu {
    Crafting,
    Anvil,
    Stonecutter,
    /// 玩家自己的末影箱。
    EnderChest,
    /// 四行的空箱子，关上里面的东西就没了。
    Generic9x4,
}

/// 改玩家的能力（`Abilities`）；None = 不动。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abilities {
    pub may_fly: Option<bool>,
    pub flying: Option<bool>,
    pub invulnerable: Option<bool>,
}

// ---------------- 看世界 ----------------

/// 只读世界当成碰撞用的世界。
struct Solid<'a>(&'a dyn View);

impl Blocks for Solid<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.block(IVec3::new(x, y, z))
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.0.loaded(x >> 4, z >> 4)
    }
    fn height(&self) -> world::LevelHeight {
        self.0.height()
    }
}

impl Ctx<'_> {
    /// 从 `from` 往 `dir` 看，`range` 格以内指着的方块（`Level.clip`，`ClipContext.Block.OUTLINE`、`Fluid.NONE`）。
    pub fn pick_block(&self, from: DVec3, dir: DVec3, range: f64) -> Option<BlockHit> {
        crate::collide::pick_block(&Solid(self.view), from, dir, range)
    }

    /// 这块地方没有方块挡着（`Level.noCollision(AABB)`，不看生物）。
    pub fn no_collision(&self, area: &crate::collide::Aabb) -> bool {
        crate::collide::no_collision(&Solid(self.view), area, Default::default())
    }

    /// 这一格挡不挡人（`getCollisionShape(..).isEmpty()` 的反面）。
    pub fn has_collision(&self, p: IVec3) -> bool {
        !crate::collide::solid_boxes(self.view.block(p)).is_empty()
    }

    /// 这一格会不会闷人（`BlockState.isSuffocating`）。
    pub fn is_suffocating(&self, p: IVec3) -> bool {
        world::blocks::reg().state(self.view.block(p)).flag(world::blocks::flag::SUFFOCATING)
    }
}

// ---------------- 改世界的一步 ----------------

/// 指令里要当场改世界、并且反馈取决于结果的一步拿到的东西。
pub struct LevelCtx<'e, 'a> {
    e: &'e mut Edits<'a>,
    cmds: Vec<Cmd>,
}

/// 见 [`super::command::CommandContext::with_level`]。返回成功的反馈。
#[derive(Clone)]
pub struct LevelStep(pub(crate) std::sync::Arc<dyn Fn(&mut LevelCtx) -> Result<Vec<Text>, CommandError>>);

impl std::fmt::Debug for LevelStep {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("LevelStep")
    }
}

impl LevelStep {
    /// 走一步：返回反馈（或错误）和交出的命令。
    pub fn run(&self, e: &mut Edits) -> (Result<Vec<Text>, CommandError>, Vec<Cmd>) {
        let mut c = LevelCtx { e, cmds: Vec::new() };
        let r = (self.0)(&mut c);
        (r, c.cmds)
    }
}

impl LevelCtx<'_, '_> {
    /// `pos` 这一格 `face`（朝外的法线）那一面能存取的格子（`Capabilities.ItemHandler.BLOCK`，原版容器和模组登记的都算）；
    /// 没有处理器是 None。
    pub fn items(&self, pos: IVec3, face: IVec3) -> Option<Vec<Slot>> {
        let side = dir_of(face);
        if let Some(h) = self.e.item_handler(pos, Some(side)) {
            let v = crate::capability::HandlerView { e: self.e, pos };
            return Some((0..h.size(&v)).map(|i| h.get(&v, i)).collect());
        }
        if !self.e.is_container(pos) {
            return None;
        }
        let at = |(q, i): (IVec3, usize)| self.e.lv.entities.get(&q).and_then(|b| b.items.get(i).cloned()).flatten();
        Some(self.e.ports(pos, side).into_iter().map(at).collect())
    }

    /// 往那一面放一叠（`ItemHandlerHelper.insertItem`），返回放不下的。没有处理器时原样返回。
    pub fn insert(&mut self, pos: IVec3, face: IVec3, stack: Stack) -> Slot {
        let side = dir_of(face);
        if self.e.item_handler(pos, Some(side)).is_some() {
            let n = self.e.handler_insert(pos, Some(side), &stack).min(stack.count as u32) as u8;
            return stack.with(stack.count - n);
        }
        if self.e.is_container(pos) { self.e.put_into(pos, side, stack) } else { Some(stack) }
    }

    /// 世界上的附件。
    pub fn level_data<T: AttachData>(&self, key: AttachKey<T>) -> T {
        self.e.lv.attachments.get(key).cloned().unwrap_or_else(|| key.default_value())
    }

    /// 服务器上的附件。
    pub fn server_data<T: AttachData>(&self, key: AttachKey<T>) -> T {
        self.e.lv.shared.attachments.get(key).cloned().unwrap_or_else(|| key.default_value())
    }

    /// 在哪个维度（`Level.dimension()`）。
    pub fn dimension(&self) -> world::Identifier {
        self.e.lv.dimension
    }

    /// 交一条命令，这一步之后马上执行。
    pub fn cmd(&mut self, c: Cmd) {
        self.cmds.push(c);
    }
}

// ---------------- 语言 ----------------

/// 模组自带的文字：(语言代码, 键 → 文字)，按注册的先后。
#[derive(Default)]
struct Languages(Vec<(String, HashMap<String, String>)>);

impl Registrar<'_> {
    /// 登记一种语言的文字：`json` 是 `{"键": "文字"}`。写坏了启动失败。
    pub fn language(&mut self, code: &str, json: &str) {
        match serde_json::from_str(json) {
            Ok(m) => self.ext::<Languages>().0.push((code.to_string(), m)),
            Err(e) => {
                let id = self.mod_id();
                self.error(format!("模组 {id} 的语言 {code} 读不出来：{e}"));
            }
        }
    }
}

impl Hooks {
    /// 各模组自带的 `code` 这种语言的文字，后注册的盖住先注册的。
    pub fn language(&self, code: &str) -> impl Iterator<Item = (&str, &str)> {
        let all = self.ext::<Languages>().map_or(&[][..], |l| &l.0);
        let code = code.to_string();
        all.iter().filter(move |(c, _)| *c == code).flat_map(|(_, m)| m.iter().map(|(k, v)| (k.as_str(), v.as_str())))
    }
}

// ---------------- 存进附件的物品 ----------------

/// 物品和存档里的写法互换。
pub type StackCodec = (fn(Stack) -> Option<serde_json::Value>, fn(&serde_json::Value) -> Slot);

static CODEC: std::sync::OnceLock<StackCodec> = std::sync::OnceLock::new();

/// 装上完整的换法（烟花、枪、染色这些带内容的），进程里第一次有效。没装时只认名字、个数、磨损、tag、起的名字和组件。
pub fn set_stack_codec(c: StackCodec) {
    let _ = CODEC.set(c);
}

const PLAIN: StackCodec = (
    |s| Some(serde_json::json!({ "id": s.name(), "count": s.count, "damage": s.damage, "tag": s.tag, "title": s.title().as_str(), "components": crate::components::save(s.comps()) })),
    |v| {
        let n = |k: &str| v.get(k).and_then(serde_json::Value::as_u64).unwrap_or(0);
        let mut s = Stack::named(v.get("id")?.as_str()?, u8::try_from(n("count")).ok().filter(|n| *n > 0)?)?;
        (s.damage, s.tag) = (n("damage") as u16, n("tag") as u32);
        s.set_title(crate::item::Name::new(v.get("title").and_then(|t| t.as_str()).unwrap_or("")));
        s.set_comps(crate::components::load(v.get("components").and_then(|t| t.as_str()).unwrap_or("")));
        Some(s)
    },
);

/// 模组消息里的物品和普通物品栏用同一套组件编码。不能用存档里的内容表。
pub type NetworkCodec = (fn(&Stack) -> Vec<u8>, fn(&[u8]) -> Slot);
static NETWORK: std::sync::OnceLock<NetworkCodec> = std::sync::OnceLock::new();

pub fn set_network_stack_codec(codec: NetworkCodec) {
    let _ = NETWORK.set(codec);
}

#[derive(Clone, Debug, PartialEq)]
pub struct NetworkStack(pub Stack);

impl serde::Serialize for NetworkStack {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let codec = NETWORK.get().ok_or_else(|| serde::ser::Error::custom("没登记物品的网络编码"))?;
        s.serialize_bytes(&(codec.0)(&self.0))
    }
}

impl<'de> serde::Deserialize<'de> for NetworkStack {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let codec = NETWORK.get().ok_or_else(|| serde::de::Error::custom("没登记物品的网络编码"))?;
        let bytes = Vec::<u8>::deserialize(d)?;
        (codec.1)(&bytes).map(Self).ok_or_else(|| serde::de::Error::custom("模组消息里的物品不对"))
    }
}

/// 一串能存进附件的物品（`ItemStack.save`、`ItemStack.parse`）。读档时认不出来的丢掉。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedStacks(pub Vec<Stack>);

impl serde::Serialize for SavedStacks {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let save = CODEC.get().unwrap_or(&PLAIN).0;
        s.collect_seq(self.0.iter().filter_map(|x| save(x.clone())))
    }
}

impl<'de> serde::Deserialize<'de> for SavedStacks {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let load = CODEC.get().unwrap_or(&PLAIN).1;
        Ok(Self(<Vec<serde_json::Value>>::deserialize(d)?.iter().filter_map(load).collect()))
    }
}
