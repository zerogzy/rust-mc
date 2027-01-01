//! 模组和事件总线（openspec 变更 mod-event-bus，design.md D1～D12）。
//!
//! - 模组是一个常量 [`ModDef`]：id（命名空间）、依赖、初始化函数。模组列表在 `crates/modlist`。
//! - 启动时 [`build`] 检查模组列表，按顺序调用每个模组的 `init`，模组在 [`Registrar`] 上订阅事件；建好的 [`Hooks`] 冻结，
//!   由 `Level` 和 `Mobs` 各持有一份。
//! - 处理器只能读世界（[`Ctx`]），要改世界或玩家就交出命令（[`Cmd`]），所有处理器跑完后按交出的顺序执行。
//! - 每种事件一个字段，没人订阅时触发只是一次判空。

use crate::item::{Slot, Stack};
use crate::level::View;
use crate::mob::Kind;
use crate::player::{GameMode, Player};
use crate::vitals::Effect;
use glam::{DVec3, IVec3};
use crate::behavior::BlockBehaviour;
pub use crate::attach::{AnyKey, AttachData, AttachKey, AttachmentSyncHandler, AttachmentType, Attachments, Holder, Shared, Sources, SyncHolder, SyncPlayer};
use std::path::{Path, PathBuf};
use world::blocks::{BlockProps, Builder, CreativeTab, ItemProps, Registry};
use world::{BlockId, Identifier};

mod interaction;
mod farming;
pub use farming::{BellRing, BonemealEvent, ComposterExtract, FarmlandRandomTick};
mod payload;
mod edit_step;
mod mob_step;
pub use edit_step::{EditCx, EditStep, PlayerItems};
pub use mob_step::{LevelTick, LevelTickHandler, MobStep, MobsCx, Players};
mod riders;
pub use riders::Riders;
mod tasks;
pub use tasks::{Moment, MomentHandler, TaskCx, Tasks};
pub use payload::{But, LatePayloads, Payload, PayloadFlow, PayloadTarget, PayloadType, PayloadValue, deliver_payload, deliver_payloads};
pub use interaction::{AttackEntity, BreakSpeed, EntityInteract, HURTS_MAX, ItemEntityPickupPost, ItemEntityPickupPre, ItemToss, LevelChange, NearItem, NearbyItems, PickupXp, UseItemFinish, Life, PlayerClone, PlayerLoggedIn, XpChange, TriState, life_events};
/// 模组指令要用的服务端接口（ftb-essentials-mod）。
pub mod server;
pub(crate) mod damage;
pub use damage::{DamageBus, DeathSource, Living, LivingDamagePost, LivingDamagePre, LivingDeath, LivingExperienceDrop, LivingIncomingDamage};
mod ext;
mod entity;
mod fluid;
mod inside;
mod blocks;
pub use blocks::{BlockSource, DispenseFn, OnPlaceFn};
mod time;
pub use time::{TimeCtx, TimeService};
mod trees;
pub use trees::TreeRules;
mod menus;
mod poi;
mod generator;
mod worldgen;
pub(crate) use worldgen::holder_ids;
/// 模组配置（mod-config-commands）。
pub mod config;
/// 模组指令（mod-config-commands）。
pub mod command;
mod placement;
mod snapshot;
pub use snapshot::{BlockSnapshot, Hands, SnapshotCodec, set_snapshot_codec};
mod slots;
pub use slots::{ExtraSlots, SlotAt, SlotTable, SlotType};
mod data;
pub use data::DataTypes;
pub(crate) use data::installed as installed_data;

// ---------------- 模组 ----------------

/// 一个模组。永远只有这三个字段，新能力都加成 [`Registrar`] 的方法（design.md D1）。
pub struct ModDef {
    /// 命名空间，写法照原版 `Identifier.isValidNamespace`；不能是 `minecraft`。
    pub id: &'static str,
    /// 依赖的模组 id，必须排在本模组前面。
    pub deps: &'static [&'static str],
    /// 启动时调用一次。
    pub init: fn(&mut Registrar),
}

/// 同一个事件里处理器的先后：先按优先级，同一档按模组在列表里的位置，同一个模组按注册顺序。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Prio {
    First,
    Early,
    Normal,
    Late,
    Last,
}

/// 建事件总线时外面给的东西。
#[derive(Clone, Debug, Default)]
pub struct Env {
    /// 游戏的规则目录（客户端给 `paths::rules()`）。
    pub rules_dir: PathBuf,
}

/// 模组在 `init` 里用它订阅事件、注册内容。
pub struct Registrar<'e> {
    hooks: Hooks,
    env: &'e Env,
    /// 模组在列表里的位置；框架内的遗留处理器是 -1。
    module: i32,
    /// 这个模组注册到第几个了。
    seq: u32,
    /// 正在初始化的模组 id，注册内容时当命名空间。
    mod_id: &'static str,
    /// 在 [`Self::in_namespace`] 里时是那个命名空间。
    namespace: Option<&'static str>,
    /// 注册表；第一次注册内容时才从原版加老模块建起来（只订阅事件的模组列表不用建）。
    content: Option<Builder>,
    /// 模组方块的行为：(方块下标, 行为)。
    behaviors: Vec<(u16, Box<dyn BlockBehaviour>)>,
    /// 注册时出的错，`build` 最后一起报（报错带模组 id）。
    errors: Vec<String>,
    /// 注册的实体类型（mod-entities，见 `entity.rs`）。
    entities: entity::Pending,
    /// 模组物品的行为：(物品下标, 行为)（mod-item-blockentity design.md D2）。
    item_behaviors: Vec<(u16, Box<dyn crate::item_behavior::ItemBehaviour>)>,
    /// 模组注册的方块实体类型，按注册顺序（mod-item-blockentity design.md D4）。
    block_entities: Vec<(Identifier, crate::block_entity::BlockEntityType)>,
    /// 模组登记的地物类型（mod-worldgen design.md D1，见 `worldgen.rs`）。
    feature_types: Vec<(Identifier, world::worldgen::FeatureCodec)>,
    /// 生成器类型和世界预设，自带的在前（vanilla-terrain design.md D4，见 `generator.rs`）。
    generators: world::generator::Registry,
    /// 去掉实体碰撞的方块：(模组 id, 标签, 实体在里面时的回调)（见 `inside.rs`）。
    no_collision: Vec<crate::entity_inside::Entry>,
    /// 方块被放上、发射器的回调（vanilla-extra-iron-golem，见 `blocks.rs`）。
    block_calls: blocks::Pending,
}

/// 注册过的方块：完整 id 和编号（原版、老模块先注册，模组注册时编号已经定了，不用延迟解析，design.md D4）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockKey {
    pub id: Identifier,
    /// 方块下标。
    pub block: u16,
    /// 默认状态。
    pub default: BlockId,
}

/// 注册过的物品：完整 id 和背包里的编号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemKey {
    pub id: Identifier,
    pub item: BlockId,
}

impl Registrar<'_> {
    /// 订阅事件 `E`：`r.on::<BreakBlock>(Prio::Normal, |ev, ctx| ...)`。
    pub fn on<E: Event>(&mut self, prio: Prio, f: impl for<'a, 'b, 'c> Fn(&'c mut E::Of<'a>, &'c mut Ctx<'b>) + Send + Sync + 'static) {
        E::list_mut(&mut self.hooks).push(Entry { key: (prio, self.module, self.seq), f: Box::new(f) });
        self.seq += 1;
    }

    /// 给方块注册不同名的方块物品 `<模组 id>:<path>`（`DeferredRegister.Items#registerBlockItem(name, block)`）。
    pub fn block_item_named(&mut self, path: &str, block: BlockKey, props: ItemProps) -> ItemKey {
        if block == BlockKey::NONE {
            return ItemKey::NONE;
        }
        let Some(id) = self.own_id("物品", path) else { return ItemKey::NONE };
        self.add_item(id, &props, Some(block.default))
    }

    /// 立着和贴墙是两种方块的方块物品（`StandingAndWallBlockItem`；`hanging` 是吊着的那种，`HangingSignItem`）：放的时候按看的方向选。
    pub fn standing_and_wall_block_item(&mut self, path: &str, block: BlockKey, wall: BlockKey, hanging: bool, props: ItemProps) -> ItemKey {
        let key = self.block_item_named(path, block, props);
        if key != ItemKey::NONE
            && wall != BlockKey::NONE
            && let Some(b) = &mut self.content
        {
            b.wall_of(key.item, wall.block, hanging);
        }
        key
    }

    /// 游戏的规则目录。
    pub fn rules_dir(&self) -> &Path {
        &self.env.rules_dir
    }

    /// 注册方块 `<模组 id>:<path>`（NeoForge `DeferredRegister.Blocks#registerBlock`）。形状在这里对每个状态算一次。
    /// 路径不合法或重复时，错误记下来由 `build` 报（报错带模组 id 和路径），这里返回的键不能用。
    pub fn block(&mut self, path: &str, props: BlockProps, behavior: impl BlockBehaviour) -> BlockKey {
        let Some(id) = self.own_id("方块", path) else { return BlockKey::NONE };
        let b = self.content.get_or_insert_with(Builder::vanilla);
        let light = props.light;
        let state = &mut |s: &world::blocks::StateView| world::blocks::StateInfo {
            shapes: crate::behavior::shapes_of(&behavior, s),
            dampen: behavior.get_light_dampening(s),
            light: behavior.get_light_emission(s).unwrap_or(light),
            fluid: behavior.get_fluid_state(s).bits(),
        };
        match b.block_with(id, &props, state) {
            Ok(default) => {
                b.flag_states(default, world::blocks::flag::ANALOG, &mut |s| behavior.has_analog_output_signal(s));
                b.flag_states(default, world::blocks::flag::SIGNAL_SOURCE, &mut |s| behavior.is_signal_source(s));
                b.flag_states(default, world::blocks::flag::SHAPE_LIGHT, &mut |s| behavior.use_shape_for_light_occlusion(s));
                let block = b.registry().state(default).block;
                self.behaviors.push((block, Box::new(behavior)));
                BlockKey { id, block, default }
            }
            Err(e) => {
                self.errors.push(format!("模组 {}：{e}", self.mod_id));
                BlockKey::NONE
            }
        }
    }

    /// 注册物品 `<模组 id>:<path>`（`DeferredRegister.Items#registerItem`）。出错时同 [`Self::block`]。
    pub fn item(&mut self, path: &str, props: ItemProps) -> ItemKey {
        let Some(id) = self.own_id("物品", path) else { return ItemKey::NONE };
        self.add_item(id, &props, None)
    }

    /// 给方块注册同名的方块物品（`DeferredRegister.Items#registerSimpleBlockItem`），放下去是这个方块。
    pub fn block_item(&mut self, block: BlockKey, props: ItemProps) -> ItemKey {
        if block == BlockKey::NONE {
            return ItemKey::NONE; // 方块没注册成，错误已经记了
        }
        self.add_item(block.id, &props, Some(block.default))
    }

    /// 已经注册过的方块（原版的、排在前面的模组的），按完整 id 取，给它挂方块实体用（vanilla-extra-banners design.md D1）。
    /// 没有这个方块时启动失败，报错带 id。引擎自己带方块实体的方块（箱子、熔炉……）挂了也不生效。
    /// 挂在底层方块上的类型，`ticker` 和 `pre_remove_side_effects` 现在不会被调用。
    pub fn existing_block(&mut self, id: &str) -> BlockKey {
        let reg = self.content.get_or_insert_with(Builder::vanilla).registry();
        let found = Identifier::parse(id).ok().and_then(|id| {
            let default = reg.default_of(id.as_str())?;
            Some(BlockKey { id, block: reg.state(default).block, default })
        });
        found.unwrap_or_else(|| {
            self.errors.push(format!("模组 {}：没有方块 {id}", self.mod_id));
            BlockKey::NONE
        })
    }

    /// 已经注册过的物品，按完整 id 取，给它加行为、模型用。没有时同 [`Self::existing_block`]。
    pub fn existing_item(&mut self, id: &str) -> ItemKey {
        let reg = self.content.get_or_insert_with(Builder::vanilla).registry();
        let found = Identifier::parse(id).ok().and_then(|id| Some(ItemKey { id, item: reg.item(id.as_str())? }));
        found.unwrap_or_else(|| {
            self.errors.push(format!("模组 {}：没有物品 {id}", self.mod_id));
            ItemKey::NONE
        })
    }

    fn add_item(&mut self, id: Identifier, props: &ItemProps, block: Option<BlockId>) -> ItemKey {
        match self.content.get_or_insert_with(Builder::vanilla).item(id, props, block) {
            Ok(item) => ItemKey { id, item },
            Err(e) => {
                self.errors.push(format!("模组 {}：{e}", self.mod_id));
                ItemKey::NONE
            }
        }
    }

    /// 登记别名 `from` → `to`，两边都是完整 id（`Registry#addAlias`，方块、物品两张表都登记）。
    /// 一个别名指向两个目标、成环时由 `build` 报错，报错里含有出问题的 id。
    pub fn alias(&mut self, from: &str, to: &str) {
        let (f, t) = match (Identifier::parse(from), Identifier::parse(to)) {
            (Ok(f), Ok(t)) => (f, t),
            (Err(e), _) | (_, Err(e)) => {
                self.errors.push(format!("模组 {} 登记别名 {from} → {to}：{}", self.mod_id, e.0));
                return;
            }
        };
        if let Err(e) = self.content.get_or_insert_with(Builder::vanilla).alias(f, t) {
            self.errors.push(format!("模组 {}：{e}", self.mod_id));
        }
    }

    /// 注册创造模式物品页 `<模组 id>:<path>`，排在已有的页后面。
    pub fn creative_tab(&mut self, path: &str, tab: CreativeTab) {
        let Some(id) = self.own_id("创造模式物品页", path) else { return };
        if let Err(e) = self.content.get_or_insert_with(Builder::vanilla).creative_tab(id, tab) {
            self.errors.push(format!("模组 {}：{e}", self.mod_id));
        }
    }

    /// 声明这个模组的资源和数据（方块状态、模型、贴图、物品模型、语言、声音、标签、配方、战利品表）从 `run/mods/` 里
    /// modId 相同的 jar 读（design.md D9）；`version` 是移植时对照的 jar 版本。找不到 jar、版本不同时只写警告、照常启动。
    pub fn resources_from_jar(&mut self, version: &'static str) {
        let id = self.mod_id;
        if !self.hooks.jar_resources.iter().any(|j| j.0 == id) {
            self.hooks.jar_resources.push((id, version));
        }
    }

    /// 注册附件类型 `<模组 id>:<path>`（NeoForge `DeferredRegister<AttachmentType<?>>`，design.md D7）。
    /// 同一个 id 注册两次由 `build` 报错，报错里含有这个 id；出错时返回的键不能用。
    pub fn attachment<T: AttachData>(&mut self, path: &str, ty: AttachmentType<T>) -> AttachKey<T> {
        let id = self.own_id("附件类型", path).unwrap_or(Identifier::AIR);
        // NeoForge `AttachmentType.Builder#build`："copyOnDeath requires a serializer"
        if ty.copy_on_death && !ty.serialize {
            self.errors.push(format!("模组 {} 注册附件类型 {id}：标了死后保留（copy_on_death）却不随存档（serialize），NeoForge 不允许", self.mod_id));
        }
        let meta = crate::attach::Meta::of(id, ty);
        if id != Identifier::AIR {
            if self.hooks.attachments.iter().any(|m| m.id == id) {
                self.errors.push(format!("模组 {} 注册附件类型 {id}：这个 id 已经注册过了", self.mod_id));
            } else {
                self.hooks.attachments.push(meta);
            }
        }
        AttachKey::new(meta)
    }

    /// 注册带行为的物品 `<模组 id>:<path>`（物品子类覆盖 `finishUsingItem` 的写法，mod-item-blockentity design.md D2）。
    /// 出错时同 [`Self::block`]。
    pub fn item_with(&mut self, path: &str, props: ItemProps, behaviour: impl crate::item_behavior::ItemBehaviour) -> ItemKey {
        let key = self.item(path, props);
        self.behave(key, behaviour)
    }

    /// 给方块注册带行为的同名方块物品（`BlockItem` 的子类，mod-item-actions design.md D2）。
    pub fn block_item_with(&mut self, block: BlockKey, props: ItemProps, behaviour: impl crate::item_behavior::ItemBehaviour) -> ItemKey {
        let key = self.block_item(block, props);
        self.behave(key, behaviour)
    }

    /// 给注册好的物品带上行为。`key` 是 `NONE` 时什么都不做。
    pub fn behave(&mut self, key: ItemKey, behaviour: impl crate::item_behavior::ItemBehaviour) -> ItemKey {
        if key != ItemKey::NONE
            && let Some(i) = self.content.as_ref().and_then(|b| b.registry().item_index_of(key.item))
        {
            self.item_behaviors.push((i, Box::new(behaviour)));
        }
        key
    }

    /// 注册方块实体类型 `<模组 id>:<path>`（`DeferredRegister<BlockEntityType<?>>`，mod-item-blockentity design.md D4）。
    /// 全部模组注册完以后检查（格子数、方块重复、方块没注册），不过时由 `build` 报错，报错里含有类型的 id。
    pub fn block_entity(&mut self, path: &str, ty: crate::block_entity::BlockEntityType) {
        let Some(id) = self.own_id("方块实体类型", path) else { return };
        if self.block_entities.iter().any(|(i, _)| *i == id) {
            self.errors.push(format!("模组 {} 注册方块实体类型 {id}：这个 id 已经注册过了", self.mod_id));
            return;
        }
        self.block_entities.push((id, ty));
    }

    /// `f` 里注册的东西挂在 `namespace` 下，不用模组 id（NeoForge `DeferredRegister.create(注册表, 命名空间)`，补原版缺的内容用
    /// `minecraft`，vanilla-extra-mobs design.md D2）。和已有的全名重复时照常由 `build` 报错，报错里仍写模组 id。
    pub fn in_namespace<R>(&mut self, namespace: &'static str, f: impl FnOnce(&mut Self) -> R) -> R {
        let old = std::mem::replace(&mut self.namespace, Some(namespace));
        let out = f(self);
        self.namespace = old;
        out
    }

    /// `<模组 id>:<path>`（在 [`Self::in_namespace`] 里是那个命名空间）；路径不合法时记下错误（带模组 id 和路径）。
    pub(crate) fn own_id(&mut self, what: &str, path: &str) -> Option<Identifier> {
        match Identifier::of(self.namespace.unwrap_or(self.mod_id), path) {
            Ok(id) => Some(id),
            Err(e) => {
                self.errors.push(format!("模组 {} 注册{what} “{path}”：路径不合法（{}）", self.mod_id, e.0));
                None
            }
        }
    }
}

impl BlockKey {
    /// 注册失败时返回的键（下标 0 是空气，不会是模组方块）。
    pub const NONE: BlockKey = BlockKey { id: Identifier::AIR, block: 0, default: world::AIR };
}

impl ItemKey {
    pub const NONE: ItemKey = ItemKey { id: Identifier::AIR, item: world::AIR };
}
/// `Identifier.isValidNamespace`（`world::id`），另外不许空（原版的空命名空间会被当成 `minecraft`，模组不能这样）。
fn valid_id(id: &str) -> bool {
    !id.is_empty() && world::id::valid_namespace(id)
}

/// 只做检查，不初始化。
fn check(mods: &[&ModDef]) -> Result<(), String> {
    for (i, m) in mods.iter().enumerate() {
        if !valid_id(m.id) {
            return Err(format!("模组 id “{}” 不合法：只能用 a-z 0-9 _ . -，不能为空，不能是 ..", m.id));
        }
        if m.id == "minecraft" {
            return Err("模组 id 不能是 “minecraft”：它留给原版".into());
        }
        if mods[..i].iter().any(|o| o.id == m.id) {
            return Err(format!("模组 id “{}” 重复了", m.id));
        }
        for d in m.deps {
            if !mods[..i].iter().any(|o| o.id == *d) {
                let why = if mods[i + 1..].iter().any(|o| o.id == *d) { "排在它后面" } else { "不在模组列表里" };
                return Err(format!("模组 “{}” 依赖的 “{d}” {why}：被依赖的模组要排在前面", m.id));
            }
        }
    }
    Ok(())
}

/// 检查模组列表，按顺序初始化，建好事件总线。检查不通过返回的信息里写明是哪个模组、哪里不对。
/// 模组注册的内容建进注册表以后丢掉（要装注册表用 [`build_all`]）；注册内容出的错照样报。
///
/// 检查：id 照 `Identifier.isValidNamespace`（非空、只有 `a-z0-9_.-`、不是 `..`），不是 `minecraft`，不重复，
/// 依赖存在而且排在前面。
pub fn build(mods: &[&ModDef], env: &Env) -> Result<Hooks, String> {
    let mut r = run(mods, env)?;
    // 编号按装着的注册表算：这样建的总线用在它的世界里。没人登记时不去碰它，免得把注册表提前冻结
    if !r.block_calls.is_empty() {
        r.hooks.block_calls = r.block_calls.resolve(world::blocks::reg())?;
    }
    Ok(r.hooks)
}

/// 检查、初始化，返回初始化完的 [`Registrar`]（事件总线已经排好序）。模组初始化期间 `reg()` 给临时表（design.md D3）。
fn run<'e>(mods: &[&ModDef], env: &'e Env) -> Result<Registrar<'e>, String> {
    check(mods)?;
    let mut r = Registrar {
        hooks: Hooks::empty(),
        env,
        module: -1,
        seq: 0,
        mod_id: "minecraft",
        namespace: None,
        content: None,
        behaviors: Vec::new(),
        errors: Vec::new(),
        entities: Default::default(),
        item_behaviors: Vec::new(),
        block_entities: Vec::new(),
        feature_types: Vec::new(),
        generators: world::generator::Registry::builtin(),
        no_collision: Vec::new(),
        block_calls: Default::default(),
    };
    world::blocks::during_init(|| {
        for (i, m) in mods.iter().enumerate() {
            (r.module, r.seq, r.mod_id) = (i as i32, 0, m.id);
            (m.init)(&mut r);
        }
        entity::finish(&mut r);
        slots::finish(&mut r);
    });
    // 方块实体类型等全部模组注册完再查（类型里的方块可以是别的模组后注册的）
    if !r.block_entities.is_empty() {
        if r.content.is_none() {
            r.content = Some(world::blocks::during_init(Builder::vanilla));
        }
        if let Some(c) = &r.content
            && let Err(e) = crate::block_entity::Table::build(&r.block_entities, c.registry())
        {
            r.errors.push(e);
        }
    }
    menus::check(&mut r);
    poi::check(&mut r);
    r.errors.extend(r.generators.check());
    if !r.errors.is_empty() {
        return Err(r.errors.join("\n"));
    }
    r.hooks.mods = mods.iter().map(|m| m.id).collect();
    r.hooks.freeze();
    Ok(r)
}

/// 建好的事件总线和注册表，还没装（design.md D3）。
pub struct Built {
    pub hooks: Hooks,
    pub registry: Registry,
    /// 按方块下标的行为，原版和老模块的是 None。
    pub behaviors: Vec<Option<Box<dyn BlockBehaviour>>>,
    /// 模组注册的实体类型，按编号（mod-entities）。
    pub entities: Vec<crate::mob::types::EntityType>,
    /// 群系修改器加了生成项以后的自然生成名单；没加是 None（mod-entities design.md D11）。
    pub spawns: Option<crate::mob::types::SpawnTable>,
    /// 群系修改器本身，有群系的世界用（vanilla-biome-spawns design.md D1）。
    pub spawn_modifiers: crate::mob::biome_spawns::SpawnModifiers,
    /// 按物品下标的行为，没带行为的是 None（mod-item-blockentity design.md D2）。
    pub item_behaviors: Vec<Option<Box<dyn crate::item_behavior::ItemBehaviour>>>,
    /// 模组的方块实体类型（mod-item-blockentity design.md D4）。
    pub block_entities: crate::block_entity::Table,
    /// 模组的地物表；没有地物、也没有删掉自带矿时是 None（mod-worldgen design.md D2）。
    pub worldgen: Option<std::sync::Arc<world::worldgen::Table>>,
    /// 生成器类型和世界预设（vanilla-terrain design.md D4）。
    pub generators: world::generator::Registry,
    /// 按方块下标的"实体在方块里"的回调；没有模组登记时是空的。
    pub entity_inside: Vec<Option<crate::entity_inside::EntityInsideFn>>,
}

/// 和 [`build`] 一样检查、初始化，另外按"原版 → 老模块 → 模组列表的顺序"建好注册表（不装）。数据文件从全局的模组 jar 表读。
pub fn build_all(mods: &[&ModDef], env: &Env) -> Result<Built, String> {
    build_all_in(mods, env, modjar::get())
}

/// 同 [`build_all`]，数据文件（方块标签、群系修改器、群系标签）从给定的 jar 表读。
pub fn build_all_in(mods: &[&ModDef], env: &Env, jars: &modjar::Jars) -> Result<Built, String> {
    let mut r = run(mods, env)?;
    if r.hooks.poi_types().is_some() {
        r.ext::<crate::mob::poi::PoiTypes>().add_tags(entity::read_tags(jars, "point_of_interest_type"));
    }
    let entities = std::mem::take(&mut r.entities.done);
    let spawns = entity::spawn_table(&r.entities.modifiers, &entities, jars);
    let spawn_modifiers = entity::spawn_modifiers(&r.entities.modifiers, jars);
    let mut content = world::blocks::during_init(|| r.content.unwrap_or_else(Builder::vanilla));
    // 模组 jar 里的方块标签（design.md D9）：没有时不重建，标签就是原版和老模块的
    let tags: Vec<world::blocks::TagFile> = jars
        .data_files("tags/block")
        .into_iter()
        .filter_map(|f| {
            let id = format!("{}:{}", f.namespace, f.path);
            match world::Identifier::parse(&id) {
                Ok(id) => Some(world::blocks::TagFile { id, source: f.jar, json: f.bytes }),
                Err(e) => {
                    world::log::warn(format!("标签 {id}（{}）的名字不合法：{}", f.jar, e.0));
                    None
                }
            }
        })
        .collect();
    // 模组补的原版方块（vanilla-extra-workstations design.md D3）：原版标签里本来就写着它们，重建一遍才算进去
    let added = r.behaviors.iter().any(|(b, _)| content.registry().blocks[*b as usize].ident.namespace() == "minecraft");
    if added || !tags.is_empty() {
        content.tags(&tags);
    }
    let mut registry = content.finish()?;
    let entity_inside = crate::entity_inside::table(&r.no_collision, &mut registry)?;
    r.hooks.block_calls = std::mem::take(&mut r.block_calls).resolve(&registry)?;
    let mut behaviors: Vec<Option<Box<dyn BlockBehaviour>>> = Vec::new();
    behaviors.resize_with(registry.blocks.len(), || None);
    for (b, f) in r.behaviors {
        behaviors[b as usize] = Some(f);
    }
    let mut item_behaviors: Vec<Option<Box<dyn crate::item_behavior::ItemBehaviour>>> = Vec::new();
    item_behaviors.resize_with(registry.items.len(), || None);
    for (i, f) in r.item_behaviors {
        item_behaviors[i as usize] = Some(f);
    }
    let block_entities = crate::block_entity::Table::build(&r.block_entities, &registry)?;
    let worldgen = worldgen::table(&r.feature_types, &registry, jars);
    let mut generators = r.generators;
    // NeoForge 自带的 `c:` 标签在前，模组的加在后面
    generators.biome_tags = world::biome::neoforge_tags();
    for (tag, values) in entity::read_tags(jars, "worldgen/biome") {
        generators.biome_tags.entry(tag).or_default().extend(values);
    }
    Ok(Built { hooks: r.hooks, registry, behaviors, entities, spawns, spawn_modifiers,item_behaviors, block_entities, worldgen, generators, entity_inside })
}

impl Built {
    /// 装全局注册表和行为表（冻结），返回事件总线。注册表已经装过时报错，报错里含有"冻结"。
    pub fn install(self) -> Result<Hooks, String> {
        world::blocks::install(self.registry)?;
        crate::behavior::install(self.behaviors)?;
        crate::item_behavior::install(self.item_behaviors)?;
        crate::block_entity::install(self.block_entities)?;
        crate::entity_inside::install(self.entity_inside)?;
        crate::effect::install(&self.hooks)?;
        crate::alchemy::install(&self.hooks)?;
        data::install(self.hooks.data_types())?;
        if !self.entities.is_empty() {
            crate::mob::types::install(self.entities)?;
        }
        if let Some(s) = self.spawns {
            crate::mob::types::install_spawns(s)?;
        }
        crate::mob::biome_spawns::install(self.spawn_modifiers)?;
        if let Some(t) = self.worldgen {
            world::worldgen::install(t)?;
        }
        world::generator::install(self.generators)?;
        Ok(self.hooks)
    }
}
// ---------------- 事件总线 ----------------

/// 能取消的事件实现它返回 `cancel` 字段；不能取消的永远是 false。
pub trait Cancel {
    fn cancelled(&self) -> bool {
        false
    }
}

/// 事件种类。`Of<'a>` 是带着借用的事件本身；`Self` 只是个名字（`BreakBlock<'static>` 之类）。
pub trait Event: Sized + 'static {
    type Of<'a>: Cancel;
    #[doc(hidden)]
    fn list(h: &Hooks) -> &Vec<Entry<Self>>;
    #[doc(hidden)]
    fn list_mut(h: &mut Hooks) -> &mut Vec<Entry<Self>>;
    /// 做这件事的玩家（没有的事件是 None）：上下文读 `Holder::Player` 的附件用。
    #[doc(hidden)]
    fn actor<'a>(_ev: &Self::Of<'a>) -> Option<&'a Actor<'a>> {
        None
    }
    /// 事件说的那只生物（没有的事件是 None）：上下文读 `Holder::Entity` 的附件用。
    #[doc(hidden)]
    fn mob<'a>(_ev: &Self::Of<'a>) -> Option<&'a crate::mob::Mob> {
        None
    }
}

/// 一个处理器。
pub type Handler<E> = Box<dyn for<'a, 'b, 'c> Fn(&'c mut <E as Event>::Of<'a>, &'c mut Ctx<'b>) + Send + Sync>;

/// 排好序的一个处理器：(优先级, 模组位置, 注册顺序)。
#[doc(hidden)]
pub struct Entry<E: Event> {
    key: (Prio, i32, u32),
    f: Handler<E>,
}

/// 一个处理器交出的命令嵌套到第几层就停：第 `MAX_DEPTH + 1` 层交出的命令丢掉。
pub const MAX_DEPTH: u8 = 8;

/// 建好以后冻结的事件总线。每种事件一个字段。
#[derive(Default)]
pub struct Hooks {
    break_block: Vec<Entry<BreakBlock<'static>>>,
    block_drops: Vec<Entry<BlockDrops<'static>>>,
    block_broken: Vec<Entry<BlockBroken<'static>>>,
    place_block: Vec<Entry<PlaceBlock<'static>>>,
    left_click_block: Vec<Entry<LeftClickBlock<'static>>>,
    use_item_on: Vec<Entry<UseItemOn<'static>>>,
    use_item: Vec<Entry<UseItem<'static>>>,
    mob_spawn: Vec<Entry<MobSpawn>>,
    mob_drops: Vec<Entry<MobDrops>>,
    player_tick: Vec<Entry<PlayerTick<'static>>>,
    equipment_change: Vec<Entry<EquipmentChange<'static>>>,
    level_load: Vec<Entry<LevelLoad<'static>>>,
    level_save: Vec<Entry<LevelSave<'static>>>,
    level_unload: Vec<Entry<LevelUnload<'static>>>,
    /// 注册过的附件类型，按注册顺序。
    attachments: Vec<&'static crate::attach::Meta>,
    /// 声明了要从 jar 读资源的模组：(modId, 移植时对照的 jar 版本)，按模组列表的顺序（design.md D9）。
    jar_resources: Vec<(&'static str, &'static str)>,
    /// 按类型存的扩展数据（mod-client-ui D1，见 `ext.rs`）。
    exts: ext::Exts,
    /// 方块被放上、发射器的回调（vanilla-extra-iron-golem，见 `blocks.rs`）。
    pub(crate) block_calls: blocks::Table,
    /// 模组 id，按列表里的位置（处理器 panic 时写日志用，openspec 变更 vanilla-parity 的 design.md D1）。
    mods: Vec<&'static str>,
    // mod-interaction-events（design.md D1）
    entity_interact: Vec<Entry<EntityInteract<'static>>>,
    attack_entity: Vec<Entry<AttackEntity<'static>>>,
    break_speed: Vec<Entry<BreakSpeed<'static>>>,
    living_damage_post: Vec<Entry<LivingDamagePost<'static>>>,
    living_death: Vec<Entry<LivingDeath<'static>>>,
    living_experience_drop: Vec<Entry<LivingExperienceDrop<'static>>>,
    living_incoming_damage: Vec<Entry<LivingIncomingDamage<'static>>>,
    living_damage_pre: Vec<Entry<LivingDamagePre<'static>>>,
    player_clone: Vec<Entry<PlayerClone<'static>>>,
    player_logged_in: Vec<Entry<PlayerLoggedIn<'static>>>,
    item_pickup_pre: Vec<Entry<ItemEntityPickupPre<'static>>>,
    item_pickup_post: Vec<Entry<ItemEntityPickupPost<'static>>>,
    nearby_items: Vec<Entry<NearbyItems<'static>>>,
    item_toss: Vec<Entry<ItemToss<'static>>>,
    pickup_xp: Vec<Entry<PickupXp<'static>>>,
    xp_change: Vec<Entry<XpChange<'static>>>,
    level_change: Vec<Entry<LevelChange<'static>>>,
    use_item_finish: Vec<Entry<UseItemFinish<'static>>>,
    bonemeal: Vec<Entry<BonemealEvent>>,
    farmland_tick: Vec<Entry<FarmlandRandomTick>>,
    composter_extract: Vec<Entry<ComposterExtract>>,
    bell_ring: Vec<Entry<BellRing>>,
    /// 注册过的消息，按注册顺序（design.md D12）。
    payloads: std::sync::Arc<payload::Types>,
    /// 发出、还没送达的消息。
    payload_queue: payload::Queue,
    /// 世界每刻末尾的处理器（pointblank-mod）。
    level_ticks: Vec<LevelTickHandler>,
    /// 自己记着每个玩家的模组（兼容桥）。
    riders: Option<std::sync::Arc<dyn Riders>>,
    /// 模组交给服务端线程、两刻之间办的事（兼容桥）。
    tasks: Option<std::sync::Arc<dyn Tasks>>,
    /// 每刻四个点的处理器（兼容桥）。
    moments: Vec<MomentHandler>,
}

/// 派发时放在栈上的守卫（vanilla-parity design.md D1）：记着现在调到哪个模组的处理器。处理器 panic、守卫随着展开被丢掉时
/// 写一条错误日志（模组 id 和事件名），panic 照常往外传，照 NeoForge 事件总线 `EventBus.post`（记日志后原样再抛）。
struct Firing<'h, E: Event> {
    hooks: &'h Hooks,
    /// 模组在列表里的位置；遗留处理器是 -1。
    module: i32,
    _e: std::marker::PhantomData<fn() -> E>,
}

impl<E: Event> Drop for Firing<'_, E> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.hooks.log_panic::<E>(self.module);
        }
    }
}

impl Hooks {
    /// 一个处理器也没有。
    pub fn empty() -> Self {
        Self::default()
    }

    /// 共用的一份空事件总线（`Level::new`、`Mobs::new` 用，不每次分配）。
    pub fn shared_empty() -> std::sync::Arc<Hooks> {
        static EMPTY: std::sync::LazyLock<std::sync::Arc<Hooks>> = std::sync::LazyLock::new(|| std::sync::Arc::new(Hooks::empty()));
        EMPTY.clone()
    }

    /// 事件 `E` 有没有处理器。
    #[inline]
    pub fn has<E: Event>(&self) -> bool {
        !E::list(self).is_empty()
    }

    /// 声明了要从 jar 读资源的模组：(modId, 移植时对照的 jar 版本)，按模组列表的顺序（[`Registrar::resources_from_jar`]）。
    pub fn jar_resources(&self) -> &[(&'static str, &'static str)] {
        &self.jar_resources
    }

    /// 按完整 id 查注册过的附件类型（读档时用）。
    pub fn attachment_type(&self, id: &str) -> Option<AnyKey> {
        let id = Identifier::parse(id).ok()?;
        self.attachments.iter().find(|m| m.id == id).map(|&m| AnyKey(m))
    }

    /// 要发给客户端的附件类型。
    pub(crate) fn synced_attachment(&self, id: Identifier) -> Option<(&'static crate::attach::Meta, &'static dyn crate::attach::AnySync)> {
        let &m = self.attachments.iter().find(|m| m.id == id)?;
        Some((m, &**m.sync.as_ref()?))
    }

    /// 按完整 id 查注册过的附件类型，值的类型也要对上（测试、别的模组拿键用）。
    pub fn attachment<T: AttachData>(&self, id: &str) -> Option<AttachKey<T>> {
        self.attachment_type(id).filter(|k| k.0.ty == std::any::TypeId::of::<T>()).map(|k| AttachKey::new(k.0))
    }

    /// 事件 `E` 有几个处理器。
    pub fn count<E: Event>(&self) -> usize {
        E::list(self).len()
    }

    /// 按顺序调用 `E` 的处理器；事件被取消就不再往后调。命令留在 `ctx` 里，由调用方执行。
    /// 处理器 panic 时不接住：先写一条含模组 id 和事件名的错误日志，panic 照常往外传（vanilla-parity design.md D1）。
    #[inline]
    pub fn fire<E: Event>(&self, ev: &mut E::Of<'_>, ctx: &mut Ctx<'_>) {
        let mut at = Firing::<E> { hooks: self, module: -1, _e: std::marker::PhantomData };
        for e in E::list(self) {
            at.module = e.key.1;
            (e.f)(ev, ctx);
            if ev.cancelled() {
                break;
            }
        }
    }

    /// 模组列表里有没有这个模组（照 NeoForge `ModList.isLoaded`）。
    pub fn has_mod(&self, id: &str) -> bool {
        self.mods.contains(&id)
    }

    /// 装着的模组 id，按列表的先后（照 `ModList.getMods`）。
    pub fn mod_ids(&self) -> &[&'static str] {
        &self.mods
    }

    /// 处理器 panic 了：写"模组 `<id>` 处理 `<事件名>` 时出错"。不内联，不挤派发的循环。
    #[cold]
    #[inline(never)]
    fn log_panic<E: Event>(&self, module: i32) {
        let id = usize::try_from(module).ok().and_then(|i| self.mods.get(i)).copied().unwrap_or("内置");
        world::log::error(format!("模组 {id} 处理 {} 时出错", event_name::<E>()));
    }

    /// 所有模组都注册完：各个事件的处理器按（优先级，模组位置，注册顺序）排好。
    fn freeze(&mut self) {
        fn sort<E: Event>(h: &mut Hooks) {
            E::list_mut(h).sort_by_key(|e| e.key);
        }
        sort::<BreakBlock>(self);
        sort::<BlockDrops>(self);
        sort::<BlockBroken>(self);
        sort::<PlaceBlock>(self);
        sort::<LeftClickBlock>(self);
        sort::<UseItemOn>(self);
        sort::<UseItem>(self);
        sort::<MobSpawn>(self);
        sort::<MobDrops>(self);
        sort::<PlayerTick>(self);
        sort::<EquipmentChange>(self);
        sort::<LevelLoad>(self);
        sort::<LevelSave>(self);
        sort::<LevelUnload>(self);
        sort::<EntityInteract>(self);
        sort::<AttackEntity>(self);
        sort::<BreakSpeed>(self);
        sort::<LivingDamagePost>(self);
        sort::<LivingDeath>(self);
        sort::<LivingExperienceDrop>(self);
        sort::<LivingIncomingDamage>(self);
        sort::<LivingDamagePre>(self);
        sort::<PlayerClone>(self);
        sort::<PlayerLoggedIn>(self);
        sort::<ItemEntityPickupPre>(self);
        sort::<ItemEntityPickupPost>(self);
        sort::<NearbyItems>(self);
        sort::<ItemToss>(self);
        sort::<PickupXp>(self);
        sort::<XpChange>(self);
        sort::<LevelChange>(self);
        sort::<UseItemFinish>(self);
        sort::<BonemealEvent>(self);
        sort::<FarmlandRandomTick>(self);
        sort::<ComposterExtract>(self);
        sort::<BellRing>(self);
    }
}

/// 事件名：类型名的最后一段（`BreakBlock`、`PlaceBlock`……）。
fn event_name<E: Event>() -> &'static str {
    let full = std::any::type_name::<E>();
    let path = full.split('<').next().unwrap_or(full);
    path.rsplit("::").next().unwrap_or(path)
}

macro_rules! event {
    ($field:ident, $ty:ident<'_>, |$ev:ident| $actor:expr $(, |$em:ident| $mob:expr)?) => {
        impl Event for $ty<'static> {
            type Of<'a> = $ty<'a>;
            fn list(h: &Hooks) -> &Vec<Entry<Self>> {
                &h.$field
            }
            fn list_mut(h: &mut Hooks) -> &mut Vec<Entry<Self>> {
                &mut h.$field
            }
            fn actor<'a>($ev: &Self::Of<'a>) -> Option<&'a Actor<'a>> {
                $actor
            }
            $(fn mob<'a>($em: &Self::Of<'a>) -> Option<&'a crate::mob::Mob> {
                $mob
            })?
        }
    };
    ($field:ident, $ty:ident) => {
        impl Event for $ty {
            type Of<'a> = $ty;
            fn list(h: &Hooks) -> &Vec<Entry<Self>> {
                &h.$field
            }
            fn list_mut(h: &mut Hooks) -> &mut Vec<Entry<Self>> {
                &mut h.$field
            }
        }
    };
}

event!(break_block, BreakBlock<'_>, |e| Some(e.actor));
event!(block_drops, BlockDrops<'_>, |e| e.actor);
event!(block_broken, BlockBroken<'_>, |e| e.actor);
event!(place_block, PlaceBlock<'_>, |e| Some(e.actor));
event!(left_click_block, LeftClickBlock<'_>, |e| Some(e.actor));
event!(use_item_on, UseItemOn<'_>, |e| Some(e.actor));
event!(use_item, UseItem<'_>, |e| Some(e.actor));
event!(mob_spawn, MobSpawn);
event!(mob_drops, MobDrops);
event!(player_tick, PlayerTick<'_>, |e| Some(e.actor));
event!(equipment_change, EquipmentChange<'_>, |e| Some(e.actor));
event!(level_load, LevelLoad<'_>, |_e| None);
event!(level_save, LevelSave<'_>, |_e| None);
event!(level_unload, LevelUnload<'_>, |_e| None);
event!(entity_interact, EntityInteract<'_>, |e| Some(e.actor));
event!(attack_entity, AttackEntity<'_>, |e| Some(e.actor));
event!(break_speed, BreakSpeed<'_>, |e| Some(e.actor));
event!(living_damage_post, LivingDamagePost<'_>, |e| e.entity.player(), |m| m.entity.mob());
event!(living_death, LivingDeath<'_>, |e| e.entity.player(), |m| m.entity.mob());
event!(living_experience_drop, LivingExperienceDrop<'_>, |e| e.entity.player(), |m| m.entity.mob());
event!(living_incoming_damage, LivingIncomingDamage<'_>, |e| e.entity.player(), |m| m.entity.mob());
event!(living_damage_pre, LivingDamagePre<'_>, |e| e.entity.player(), |m| m.entity.mob());
event!(player_clone, PlayerClone<'_>, |e| Some(e.actor));
event!(player_logged_in, PlayerLoggedIn<'_>, |e| Some(e.actor));
event!(item_pickup_pre, ItemEntityPickupPre<'_>, |e| Some(e.actor));
event!(item_pickup_post, ItemEntityPickupPost<'_>, |e| Some(e.actor));
event!(nearby_items, NearbyItems<'_>, |e| Some(e.actor));
event!(item_toss, ItemToss<'_>, |e| Some(e.actor));
event!(pickup_xp, PickupXp<'_>, |e| Some(e.actor));
event!(xp_change, XpChange<'_>, |e| Some(e.actor));
event!(level_change, LevelChange<'_>, |e| Some(e.actor));
event!(use_item_finish, UseItemFinish<'_>, |e| Some(e.actor));
event!(bonemeal, BonemealEvent);
event!(farmland_tick, FarmlandRandomTick);
event!(composter_extract, ComposterExtract);
event!(bell_ring, BellRing);

// ---------------- 事件上下文和命令 ----------------

/// 处理器那一路随机数的初始状态：由世界种子派生，`salt` 区分 `Level` 和 `Mobs` 两路。
pub fn rng_seed(seed: u64, salt: u64) -> u64 {
    let mut h = seed ^ salt;
    h = (h ^ h >> 33).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h = (h ^ h >> 33).wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    (h ^ h >> 33) | 1
}

/// 世界的时间和天气（design.md D9），是哪个维度。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct World {
    /// 累计的时刻（不取余的 dayTime）。
    pub clock: i64,
    pub rain: bool,
    pub thunder: bool,
    /// 世界一共走了多少刻（`getGameTime`），不跟着 `/time` 变。
    pub time: u64,
    /// 默认是主世界。
    pub dimension: Identifier,
}

impl Default for World {
    fn default() -> Self {
        Self { clock: 0, rain: false, thunder: false, time: 0, dimension: ::world::dimension::overworld() }
    }
}

/// 处理器能用的东西：只读的世界、时间天气、生物数量、随机数，以及交命令的地方。
pub struct Ctx<'w> {
    view: &'w dyn View,
    world: World,
    /// 每种活着的生物几只，按 `mob::Kind as usize` 编号。
    census: &'w [u32],
    rng: u64,
    cmds: Vec<Cmd>,
    depth: u8,
    /// 能读的附件。
    data: Sources<'w>,
}

impl<'w> Ctx<'w> {
    /// `depth` = 这个事件在第几层（玩家的一次操作直接引起的是 1）；`rng` 是这一路随机数现在的状态。
    pub fn new(view: &'w dyn View, world: World, census: &'w [u32], rng: u64, depth: u8) -> Self {
        // xorshift 的状态不能是 0
        Self { view, world, census, rng: rng | 1, cmds: Vec::new(), depth, data: Sources::default() }
    }

    /// 给上下文能读的附件（世界、做这件事的玩家、方块实体）。
    pub fn with_data(mut self, data: Sources<'w>) -> Self {
        self.data = data;
        self
    }

    /// 读一个持有者上的附件，没有时是默认值（照 `getData`）。处理器只读，所以这里不把默认值存进持有者（design.md D7）。
    /// 持有者不在（那一格没有方块实体，或这个事件没有玩家）时也是默认值。
    pub fn data<T: AttachData>(&self, holder: Holder, key: AttachKey<T>) -> T {
        self.holder(holder).and_then(|a| a.get(key)).cloned().unwrap_or_else(|| key.default_value())
    }

    fn holder(&self, h: Holder) -> Option<&'w Attachments> {
        match h {
            Holder::Server => self.data.server,
            Holder::Level => self.data.level,
            Holder::Player => self.data.player,
            Holder::BlockEntity(p) => self.data.entities?.get(&p).map(|b| &b.attachments),
            Holder::Entity(id) => self.data.entity.filter(|e| e.0 == id).map(|e| e.1),
        }
    }

    /// 是连着服务器的客户端自己走的那一份（`Level.isClientSide`）：方块、生物、血量由服务器说了算，这里改了也要被盖掉。
    /// 只该在服务端做的（NeoForge 的 `ServerTickEvent`）先问它。
    pub fn is_client_side(&self) -> bool {
        self.data.client_side
    }

    /// 持有者上有没有这种附件（`hasData`）。
    pub fn has_data<T>(&self, holder: Holder, key: AttachKey<T>) -> bool {
        self.holder(holder).is_some_and(|a| a.has_data(key))
    }

    /// 一格的方块。
    pub fn block(&self, p: IVec3) -> BlockId {
        self.view.block(p)
    }

    /// 世界从哪一层到哪一层（原版 `LevelHeightAccessor`）。
    pub fn height(&self) -> ::world::LevelHeight {
        self.view.height()
    }

    /// 一格的 (天空光, 方块光)。
    pub fn light(&self, p: IVec3) -> [u8; 2] {
        self.view.light(p)
    }

    /// 这一格能不能看见天空。
    pub fn sees_sky(&self, p: IVec3) -> bool {
        p.y >= self.view.roof(p.x, p.z)
    }

    /// 事情发生在哪个维度（`Level.dimension()`）。
    pub fn dimension(&self) -> Identifier {
        self.world.dimension
    }

    /// 世界一共走了多少刻（`getGameTime`），不跟着 `/time` 变。
    pub fn game_time(&self) -> u64 {
        self.world.time
    }

    /// 一天里的时刻 0..=23999。
    pub fn time(&self) -> i64 {
        self.world.clock.rem_euclid(24000)
    }

    /// 过了几天。
    pub fn days(&self) -> i64 {
        self.world.clock.div_euclid(24000)
    }

    pub fn raining(&self) -> bool {
        self.world.rain
    }

    pub fn thundering(&self) -> bool {
        self.world.thunder
    }

    /// 世界里活着的某种生物几只；None = 全部。
    pub fn count(&self, kind: Option<Kind>) -> usize {
        match kind {
            Some(k) => self.census.get(k.index()).copied().unwrap_or(0) as usize,
            None => self.census.iter().map(|&n| n as usize).sum(),
        }
    }

    /// 0..1 的确定性随机数（design.md D12）。
    pub fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    /// 交一条命令。
    pub fn cmd(&mut self, c: Cmd) {
        self.cmds.push(c);
    }

    /// 这个事件在第几层。
    pub fn depth(&self) -> u8 {
        self.depth
    }

    /// 交出的命令（按交出的顺序）。
    pub fn cmds(&self) -> &[Cmd] {
        &self.cmds
    }

    /// 结束：随机数的新状态和交出的命令。
    pub fn finish(self) -> (u64, Vec<Cmd>) {
        (self.rng, self.cmds)
    }

    /// 读一格的方块实体（照 `Level.getBlockEntity`，mod-interaction-events design.md D8）：箱子里的物品、熔炉的进度、
    /// 告示牌的字、附件……只读；那一格没有方块实体（或这个触发点不带方块实体表）时是 None。读到的是这一刻命令执行之前的样子。
    /// 要带走的 `clone` 一份包进 `Arc`，交给 `Cmd::SetBlockEntity`。
    pub fn block_entity(&self, p: IVec3) -> Option<&'w crate::level::BlockEntity> {
        self.data.entities?.get(&p)
    }
}

/// 处理器交出的命令（design.md D6）。前三种由 sim 在触发处执行，其余是玩家命令，交给持有玩家数据的一方。
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// 把一格换成某个方块。
    SetBlock(IVec3, BlockId),
    /// 按破坏的规则拆掉一格（掉东西）。
    Break(IVec3),
    /// 从这格中心往上 0.2 扔出物品。
    Drop(IVec3, Stack),
    /// 给玩家物品，放不下的掉在脚下。
    Give(Stack),
    /// 扣玩家血（魔法伤害）。
    Damage(f32),
    /// 按这种伤害受一次伤（`Entity.hurt(source, amount)`），无敌时间照算。
    Hurt { cause: crate::vitals::Cause, amount: f32 },
    /// 让玩家着火几秒（取较长的）。
    Fire(i32),
    /// 药水效果：(效果, 刻, 等级（从 0 数）)。
    Potion(Effect, i32, u8),
    /// 快捷栏上方的提示。
    Message(String),
    /// 把持有者上的附件整值换成 `value`（照 `setData`，执行时 clone 一份放进去）。持有者是方块实体而那一格没有时丢掉、写警告。
    /// 用 [`Cmd::set_data`] 建。
    SetData { holder: Holder, key: AnyKey, value: Shared },
    /// 往玩家物品栏里加 `count` 个 `item`（`item.count` 不看），照 26.3 `Inventory.add(ItemStack)`。
    /// 没全放进去（原版返回 false）时接着执行 `or_else`（vanilla-parity design.md D4）。
    InventoryAdd { item: Stack, count: i32, or_else: Vec<Cmd> },
    /// 在玩家身上生成 `count` 个 `item` 的掉落物，照 26.3 `Entity.spawnAtLocation(ItemStack, float)`：
    /// 位置是玩家坐标、y 加 `dy`（vanilla-parity design.md D4）。
    SpawnAtPlayer { item: Stack, count: i32, dy: f32 },
    // ---- mod-interaction-events（design.md D10、D11） ----
    /// 把玩家身上这种效果整个去掉（照 `LivingEntity.removeEffect`）；没有时什么都不发生。玩家命令。
    RemoveEffect(Effect),
    /// 在 `pos` 放一次声音（照 `Level.playSound`，不排除任何玩家）。世界命令。
    PlaySound { name: Identifier, pos: DVec3, volume: f32, pitch: f32 },
    /// 让玩家那只手的挥手动画从头开始（照 `LivingEntity.swing(hand, true)`）。玩家命令。
    Swing { offhand: bool },
    /// 把编号是这个的生物从世界里拿走（照 `Entity.remove`，不算死、不掉东西）；不在时什么都不做。世界命令，最迟在下一刻的
    /// 生物更新之前生效。
    RemoveMob(u32),
    /// 把一只生物放进世界（照 `ServerLevel.addFreshEntity`）：数据照给的，编号是新的，不触发生物生成事件。世界命令，最迟在
    /// 下一刻的生物更新之前生效。
    AddMob { mob: MobSnap, pos: DVec3 },
    /// 整格拿走（照 `removeBlockEntity` 加 `removeBlock(pos, false)`，design.md D9）：方块实体去掉（连线解开、比较器知道），
    /// 方块换成流体留下的那种（含水的留水，否则空气）。不掉东西、不触发破坏和掉落事件；邻居照常更新。世界命令。
    RemoveBlock(IVec3),
    /// 摆一格并装回方块实体（照 `setBlockAndUpdate` 加 `BlockEntity.loadStatic`，D9）：换成 `state`，给了内容就装回
    /// （开着的人数归零）；`state` 不带方块实体而给了内容时方块照摆、内容丢掉、写一条含位置的警告。不触发放置事件。世界命令。
    SetBlockEntity { pos: IVec3, state: BlockId, entity: Option<std::sync::Arc<crate::level::BlockEntity>> },
    // ---- carryon-logic（design.md D2、D3） ----
    /// 玩家点在 `hit`，把 `state` 连里面的东西放在 `pos`（放在哪、什么状态先用 [`Ctx::placement`] 算），触发放置事件
    /// （NeoForge `EventHooks.onBlockPlace`）。放上了接着执行 `then`，事件取消了执行 `or_else`。不扣物品。玩家命令。
    PlaceBlock { pos: IVec3, state: BlockId, entity: Option<std::sync::Arc<crate::level::BlockEntity>>, hit: crate::behavior::Hit, sneaking: bool, then: Vec<Cmd>, or_else: Vec<Cmd> },
    /// 引擎自己用：蜂箱、喂食器被整格拿走（`state` 是空气）或摆上，`Mobs` 里的记录跟着改。
    #[doc(hidden)]
    Homes { pos: IVec3, state: BlockId, hive: Option<Box<crate::mob::bee::Hive>> },
    // ---- mod-effects-particles（design.md D4～D9） ----
    /// 给玩家加效果，带粒子、图标的开关（照 `LivingEntity.addEffect(MobEffectInstance)`）。玩家命令。
    AddEffect(crate::effect::MobEffectInstance),
    /// 瞬时效果当场作用在玩家身上一次，`scale` 是强度（照 `MobEffect.applyInstantaneousEffect`）；不是瞬时的什么都不做。玩家命令。
    InstantEffect { effect: Effect, amplifier: u8, scale: f64 },
    /// 把玩家的冻结刻数设成这个（照 `Entity.setTicksFrozen`）。玩家命令。
    Freeze(i32),
    /// 给编号是这个的生物加效果；不在、死了时什么都不做。世界命令，最迟在下一刻的生物更新之前生效。
    AddMobEffect { mob: u32, effect: crate::effect::MobEffectInstance },
    /// 去掉生物身上的这种效果。世界命令，生效的时机同上。
    RemoveMobEffect { mob: u32, effect: Effect },
    /// 过 `ticks` 刻再执行 `cmds`（MCreator 模组的 `queueServerWork`，D6）；小于等于 0 是这一刻。不存档。世界命令。
    After { ticks: i32, cmds: Vec<Cmd> },
    /// 在这一格生成一只（照 `EntityType.spawn(level, pos, MOB_SUMMONED)`，D7）。世界命令，生效的时机同 `AddMob`。
    SpawnMob { entity: Identifier, pos: IVec3 },
    /// 爆炸（照 `Level.explode`，D8）。世界命令。
    Explode { pos: DVec3, power: f32, interaction: ExplosionInteraction },
    /// 放粒子（D9），用 `Cmd::send_particles`、`Cmd::add_particle` 建。世界命令。
    Particles(crate::particle::ParticleCmd),
    // ---- mod-entity-ai（design.md D8） ----
    /// 给编号是这个的生物加属性修饰符，同一个 id 的换掉；`permanent` 的随存档。不在、死了时什么都不做。世界命令，生效的时机同 `AddMobEffect`。
    AddAttributeModifier { mob: u32, attribute: crate::mob::types::Attribute, modifier: crate::mob::attributes::AttributeModifier, permanent: bool },
    /// 去掉生物身上这个 id 的属性修饰符。世界命令，生效的时机同上。
    RemoveAttributeModifier { mob: u32, attribute: crate::mob::types::Attribute, id: Identifier },
    // ---- ftb-essentials-mod（design.md D2），都是玩家命令 ----
    /// 传送，速度清零，下坐骑、起床（照 `ServerPlayer.teleportTo`）；`rot` 是 [偏航, 俯仰]，None 是不变。
    Teleport { pos: DVec3, rot: Option<[f32; 2]> },
    /// 打开一个不靠方块的菜单（照 `ServerPlayer.openMenu`）；`title` 是 None 时用方块自己的标题。
    OpenMenu { menu: server::VanillaMenu, title: Option<command::Text> },
    /// 照 `LivingEntity.setHealth`：夹在 0 和生命上限之间。
    SetHealth(f32),
    /// 照 `FoodData.setSaturation`：夹在 0 和饥饿值之间。
    SetSaturation(f32),
    /// 照 `FoodData.eat(int, float)`：加饥饿值，再按系数加饱和度。
    Eat { food: i32, saturation: f32 },
    /// 当场吃掉一个 `stack`（照 `ItemStack.finishUsingItem` 里吃的那部分：饥饿、饱和、效果、打嗝），不扣物品栏；不是食物时什么都不做。
    Consume(Stack),
    /// 藏起来、现身：藏着时第三人称不画这个玩家，生物也找不到（`RenderPlayerEvent.Pre`、
    /// `LivingChangeTargetEvent` 一起取消的效果）。玩家命令。
    Hide(bool),
    /// 照 `Player.causeFoodExhaustion`。玩家命令。
    Exhaust(f32),
    /// 照 `Entity.clearFire`。
    ClearFire,
    /// 照 `LivingEntity.removeAllEffects`。
    RemoveAllEffects,
    SetAbilities(server::Abilities),
    /// 移动速度属性上的修饰符（`ADD_MULTIPLIED_BASE`），同一个 id 的换掉；None 是去掉。不存档，死后没有。
    SetSpeedModifier { id: Identifier, amount: Option<f32> },
    /// 照 `Inventory.setItem`：0..36 是主栏，36..40 是脚、腿、胸、头，40 是副手；编号超出时什么都不做。
    SetInventorySlot { slot: usize, stack: Slot },
    /// 快捷栏上方的一行字（照 `displayClientMessage(text, true)`）；[`Cmd::Message`] 是已经翻译好的。
    Overlay(command::Text),
    /// 模组拿着能写的世界和玩家的物品栏自己做一批（effortless-mod design.md D4），用 [`Cmd::edit`] 建。玩家命令。
    Edit(EditStep),
    /// 同 [`Cmd::Edit`]，还能动生物（pointblank-mod）。排在这一批别的命令后面做。
    EditMobs(MobStep),
    /// 里面那条玩家命令对编号是这个的玩家做，不管现在在办谁的事（openspec 变更 bridge-threading，design.md D5）；
    /// 不在场时什么都不做。排在这一批别的命令后面做。
    To(u32, Box<Cmd>),
}

/// 爆炸怎么对待方块（照 26.3 `Level.ExplosionInteraction`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExplosionInteraction {
    /// 不动方块。
    None,
    /// 破坏方块，掉落按 1/威力 的概率留下。
    Block,
    /// 生物引起的，同 `Block`。
    Mob,
    /// 破坏方块，掉落全留。
    Tnt,
    /// 只触发机关；现在当成不动方块（见变更的 debt.md）。
    Trigger,
}

/// 一只生物的拷贝（`Cmd::AddMob` 用）：`Mob` 不能比较，照 [`Shared`] 的做法包一层、按指针比。
#[derive(Clone, Debug)]
pub struct MobSnap(pub std::sync::Arc<crate::mob::Mob>);

impl PartialEq for MobSnap {
    fn eq(&self, o: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &o.0)
    }
}

impl Cmd {
    /// 是玩家命令（要交给持有玩家数据的一方）。
    pub fn for_player(&self) -> bool {
        !matches!(self, Cmd::SetBlock(..) | Cmd::Break(_) | Cmd::Drop(..) | Cmd::SetData { holder: Holder::Server | Holder::Level | Holder::BlockEntity(_), .. } | Cmd::PlaySound { .. } | Cmd::RemoveMob(_) | Cmd::AddMob { .. } | Cmd::RemoveBlock(_) | Cmd::SetBlockEntity { .. })
            && !matches!(self, Cmd::AddMobEffect { .. } | Cmd::RemoveMobEffect { .. } | Cmd::After { .. } | Cmd::SpawnMob { .. } | Cmd::Explode { .. } | Cmd::Particles(_))
            && !matches!(self, Cmd::Homes { .. } | Cmd::AddAttributeModifier { .. } | Cmd::RemoveAttributeModifier { .. } | Cmd::SetData { holder: Holder::Entity(_), .. })
    }

    /// `SetData` 命令。
    pub fn set_data<T: AttachData>(holder: Holder, key: AttachKey<T>, value: T) -> Cmd {
        Cmd::SetData { holder, key: key.erase(), value: Shared(std::sync::Arc::new(value)) }
    }
}

// ---------------- 玩家 ----------------

/// 做这件事的玩家（design.md D8）。物品栏在 client，所以手上身上的几格单独带。
#[derive(Clone, Copy)]
pub struct Actor<'a> {
    pub player: &'a Player,
    pub held: Slot,
    pub offhand: Slot,
    /// 脚、腿、胸、头。
    pub armor: [Slot; 4],
}

impl<'a> Actor<'a> {
    /// 只拿着主手这一样。
    pub fn new(player: &'a Player, held: Slot) -> Self {
        Self { player, held, offhand: None, armor: [const { None }; 4] }
    }

    /// 创造模式。
    pub fn creative(&self) -> bool {
        self.player.mode == GameMode::Creative
    }

    /// 只留名字和位置的样子（给生物事件用）。
    pub fn who(&self) -> Who {
        Who { pos: self.player.pos, held: self.held.clone().map(|s| s.name()), off: self.offhand.clone().map(|s| s.name()), worn: self.armor.clone().map(|s| s.map(|s| s.name())) }
    }
}

/// 附近玩家的位置和手上身上东西的名字（生物事件用：`Mobs` 里没有 `Player`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Who {
    pub pos: DVec3,
    pub held: Option<&'static str>,
    pub off: Option<&'static str>,
    /// 脚、腿、胸、头。
    pub worn: [Option<&'static str>; 4],
}

// ---------------- 事件 ----------------

/// 玩家挖掉一个方块（生存模式挖完或创造模式敲掉），方块移除之前。能取消：取消后方块留着、不掉东西、工具不掉耐久、不耗饥饿。
pub struct BreakBlock<'a> {
    pub pos: IVec3,
    pub state: BlockId,
    pub actor: &'a Actor<'a>,
    pub cancel: bool,
}

/// 一个方块按会掉东西的方式被移除（玩家生存模式挖掉、爆炸、`Cmd::Break`），东西掉出来之前。列表空也触发。
pub struct BlockDrops<'a> {
    pub pos: IVec3,
    pub state: BlockId,
    /// 要掉的东西；改了就按改过的掉。
    pub drops: Vec<Stack>,
    /// 给几点经验（NeoForge `BlockDropsEvent.getDroppedExperience`），附魔已经算过；改了就按改过的给。
    pub xp: i32,
    /// 玩家挖掉的才有。
    pub actor: Option<&'a Actor<'a>>,
    /// 这一格方块实体自己的数据（NeoForge `BlockDropsEvent.getBlockEntity`），没有的是空的。
    pub block_entity: crate::block_entity::Extra,
}

/// 方块被移除以后。不能取消。
pub struct BlockBroken<'a> {
    pub pos: IVec3,
    /// 原来的方块。
    pub state: BlockId,
    pub actor: Option<&'a Actor<'a>>,
}

/// 玩家用方块物品放方块，放成什么状态已经定了；发事件时已经悄悄写进世界（床、门、双格植物连另一半），
/// 处理器读世界看到的是放上以后的，写入后果要等放行才补上。能取消：那几格还原，手里数量不变。
pub struct PlaceBlock<'a> {
    pub pos: IVec3,
    pub state: BlockId,
    pub actor: &'a Actor<'a>,
    pub cancel: bool,
}

/// 玩家开始攻击一个方块（刚按下左键，或按住时准星换到了另一个方块）。能取消：这次不开始挖。
pub struct LeftClickBlock<'a> {
    pub pos: IVec3,
    pub state: BlockId,
    pub actor: &'a Actor<'a>,
    pub cancel: bool,
}

/// 玩家右键一个方块，主手副手处理之前。能取消：两只手都不处理，方块自己的反应也不发生。
pub struct UseItemOn<'a> {
    pub pos: IVec3,
    pub state: BlockId,
    /// 点到的面（朝外的法向）。
    pub face: IVec3,
    /// 点到的点（世界坐标）；`hit()` 把这几样合成一个 `Hit`。
    pub point: DVec3,
    /// 准星在方块里面。
    pub inside: bool,
    pub actor: &'a Actor<'a>,
    pub cancel: bool,
}

/// 玩家拿着物品右键，轮到物品自己用（NeoForge `PlayerInteractEvent.RightClickItem`）。能取消：这件物品这次不用。
/// 准星没指着方块时一次右键触发一次；指着方块时，方块和物品的 `use_on` 都没理会才触发，每只拿着东西的手各一次。
pub struct UseItem<'a> {
    /// 副手。
    pub off: bool,
    pub item: Stack,
    pub actor: &'a Actor<'a>,
    pub cancel: bool,
}

/// 生物为什么出现。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// 自然生成。
    Natural,
    /// 刷怪蛋。
    Egg,
    /// 处理器的命令召唤的（`EntitySpawnReason.MOB_SUMMONED`）。
    Summoned,
    /// `/summon`（`COMMAND`）。
    Command,
    /// 挨打的僵尸叫来的（`REINFORCEMENT`）。
    Reinforcement,
    /// 骑着、被骑着一起来的（`JOCKEY`）。
    Jockey,
    /// 一种变成另一种（`CONVERSION`）。
    Conversion,
    /// 僵尸围攻这类事件放的（`EVENT`）。
    Event,
    /// 别的事引起的，比如史莱姆死了裂开（`TRIGGERED`）。
    Triggered,
    /// 结构的模板里带的（`STRUCTURE`）。
    Structure,
}

/// 生物出现在世界里之前。能取消：不出现；刷怪蛋不消耗。
pub struct MobSpawn {
    pub kind: Kind,
    /// 脚底中心。
    pub pos: DVec3,
    pub baby: bool,
    pub why: Why,
    /// 生成后的血量（一开始是这种生物的满血）。
    pub health: f32,
    /// 不会消失。
    pub keep: bool,
    /// 附近的玩家。
    pub near: Option<Who>,
    pub cancel: bool,
}

/// 生物死了、掉东西之前。
pub struct MobDrops {
    pub kind: Kind,
    pub baby: bool,
    pub pos: DVec3,
    /// 是玩家杀的。
    pub by_player: bool,
    /// 玩家杀的才有。
    pub near: Option<Who>,
    /// 死的那只（`getEntity`），附件从它身上读。
    pub mob: MobSnap,
    /// 要掉的东西；改了就按改过的掉。
    pub drops: Vec<Stack>,
}

/// 玩家活着、不在睡觉时每刻一次。不能取消。
pub struct PlayerTick<'a> {
    pub actor: &'a Actor<'a>,
    /// 当前的游戏刻。
    pub tick: u64,
}

/// 玩家的盔甲格里换成了另一种东西（NeoForge `LivingEquipmentChangeEvent`，只有玩家、只有盔甲格）。不能取消。
pub struct EquipmentChange<'a> {
    pub actor: &'a Actor<'a>,
    /// 0 脚、1 腿、2 胸、3 头。
    pub slot: usize,
    pub from: Slot,
    pub to: Slot,
    /// 这个人进世界第几刻（`Entity.tickCount`）：进来时身上本来就穿着的在第 1 刻触发。
    pub age: u32,
}

/// 世界打开了（新建或读档）：方块、方块实体、玩家、附件都恢复好以后、第一刻之前（NeoForge `LevelEvent.Load`）。不能取消。
pub struct LevelLoad<'a> {
    pub level: &'a crate::level::Level,
}

/// 世界保存了：这次要写的内容取好以后（`LevelEvent.Save`，在 `ServerLevel#save` 末尾），改的东西进下一次保存。不能取消。
pub struct LevelSave<'a> {
    pub level: &'a crate::level::Level,
}

/// 世界关闭了：最后一次保存以后（`LevelEvent.Unload`）。不能取消；交出的命令不执行。
pub struct LevelUnload<'a> {
    pub level: &'a crate::level::Level,
}

macro_rules! cancel {
    ($($ty:ty),*) => { $(impl Cancel for $ty { fn cancelled(&self) -> bool { self.cancel } })* };
}
cancel!(BreakBlock<'_>, PlaceBlock<'_>, LeftClickBlock<'_>, UseItemOn<'_>, UseItem<'_>, MobSpawn);
impl Cancel for BlockDrops<'_> {}
impl Cancel for BlockBroken<'_> {}
impl Cancel for MobDrops {}
impl Cancel for PlayerTick<'_> {}
impl Cancel for EquipmentChange<'_> {}
impl Cancel for LevelLoad<'_> {}
impl Cancel for LevelSave<'_> {}
impl Cancel for LevelUnload<'_> {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Level;
    use crate::place::Edits;
    use std::cell::{Cell, RefCell};
    use world::{AIR, STONE};

    // ---------- 数分配：只数本线程的，测试并行跑也不互相干扰 ----------

    struct Counting;
    thread_local! {
        static ALLOCS: Cell<usize> = const { Cell::new(0) };
        static LOG: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }
    unsafe impl std::alloc::GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
            let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
            unsafe { std::alloc::System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
            unsafe { std::alloc::System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static GLOBAL: Counting = Counting;

    fn allocs() -> usize {
        ALLOCS.with(Cell::get)
    }

    fn log(s: &'static str) {
        LOG.with(|l| l.borrow_mut().push(s));
    }

    fn take_log() -> Vec<&'static str> {
        LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
    }

    /// y < 64 是石头。
    fn stone(p: IVec3) -> BlockId {
        if p.y < 64 { STONE } else { AIR }
    }

    fn broke(h: &Hooks) {
        let view = |_: IVec3| AIR;
        let mut ctx = Ctx::new(&view, World::default(), &[], 1, 1);
        h.fire::<BlockBroken>(&mut BlockBroken { pos: IVec3::ZERO, state: AIR, actor: None }, &mut ctx);
    }

    fn init_p(r: &mut Registrar) {
        r.on::<BlockBroken>(Prio::Last, |_, _| log("p-last"));
        r.on::<BlockBroken>(Prio::Normal, |_, _| log("p-normal-1"));
        r.on::<BlockBroken>(Prio::First, |_, _| log("p-first"));
        r.on::<BlockBroken>(Prio::Normal, |_, _| log("p-normal-2"));
    }
    fn init_q(r: &mut Registrar) {
        r.on::<BlockBroken>(Prio::Early, |_, _| log("q-early"));
        r.on::<BlockBroken>(Prio::Normal, |_, _| log("q-normal"));
        r.on::<BlockBroken>(Prio::First, |_, _| log("q-first"));
    }

    #[test]
    fn sorted_by_prio_then_mod_then_order() {
        const P: ModDef = ModDef { id: "p", deps: &[], init: init_p };
        const Q: ModDef = ModDef { id: "q", deps: &[], init: init_q };
        let h = build(&[&P, &Q], &Env::default()).unwrap();
        take_log();
        broke(&h);
        assert_eq!(take_log(), ["p-first", "q-first", "q-early", "p-normal-1", "p-normal-2", "q-normal", "p-last"]);
        // 列表换个顺序，同一档里跟着换
        let h = build(&[&Q, &P], &Env::default()).unwrap();
        broke(&h);
        assert_eq!(take_log(), ["q-first", "p-first", "q-early", "q-normal", "p-normal-1", "p-normal-2", "p-last"]);
    }

    fn init_cancel(r: &mut Registrar) {
        r.on::<BreakBlock>(Prio::Early, |ev, ctx| {
            ctx.cmd(Cmd::Give(Stack::named("diamond", 1).unwrap()));
            ev.cancel = true;
        });
        r.on::<BreakBlock>(Prio::Normal, |_, _| log("after-cancel"));
    }

    #[test]
    fn cancel_stops_but_keeps_cmds() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_cancel };
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let pl = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        take_log();
        let dug = Edits::new(&stone, &mut lv).dig(IVec3::new(0, 63, 0), &who);
        assert!(!dug);
        assert!(take_log().is_empty());
        let give: Vec<_> = lv.events.iter().filter(|e| matches!(e, crate::level::Event::Cmd(Cmd::Give(_)))).collect();
        assert_eq!(give.len(), 1);
        assert!(!lv.events.iter().any(|e| matches!(e, crate::level::Event::Pop { .. } | crate::level::Event::Broke { .. })));
    }

    fn init_chain(r: &mut Registrar) {
        r.on::<BlockBroken>(Prio::Normal, |ev, ctx| {
            log("broken");
            ctx.cmd(Cmd::Break(ev.pos + IVec3::Y));
        });
    }

    #[test]
    fn nesting_stops_at_max_depth() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_chain };
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        // 一根 30 格高的石柱（y = 0..30），从底下拆
        let pillar = |p: IVec3| if p.x == 0 && p.z == 0 && (0..30).contains(&p.y) { STONE } else { AIR };
        take_log();
        let mut e = Edits::new(&pillar, &mut lv);
        e.run(vec![Cmd::Break(IVec3::ZERO)]);
        let gone: Vec<i32> = (0..30).filter(|&y| e.get(IVec3::new(0, y, 0)) == AIR).collect();
        assert!(e.warned);
        drop(e);
        // run 的命令在第 1 层执行：拆 y=0 引起的事件在第 2 层……第 9 层的事件（y=7）交出的命令丢掉
        assert_eq!(gone, (0..=7).collect::<Vec<_>>());
        assert_eq!(take_log().len(), 8);
    }

    fn init_fan(r: &mut Registrar) {
        r.on::<BlockBroken>(Prio::Normal, |ev, ctx| {
            log("broken");
            // 6 个邻格都填上石头再拆：每层分 6 叉，层数上限挡不住总量（6^8 次）
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                ctx.cmd(Cmd::SetBlock(ev.pos + d, STONE));
                ctx.cmd(Cmd::Break(ev.pos + d));
            }
        });
    }

    /// 命令总数上限（D6）：一次交很多条只执行 MAX_CMDS 条；分叉的连锁（层数上限挡不住总量）也停在 MAX_CMDS 条。
    #[test]
    fn commands_stop_at_max_cmds() {
        use crate::place::MAX_CMDS;
        let mut lv = Level::new(1);
        let air = |_: IVec3| AIR;
        let mut e = Edits::new(&air, &mut lv);
        e.run((0..MAX_CMDS + 500).map(|i| Cmd::Message(i.to_string())).collect());
        assert!(e.warned);
        assert_eq!(e.spent, MAX_CMDS);
        drop(e);
        assert_eq!(lv.events.iter().filter(|ev| matches!(ev, crate::level::Event::Cmd(_))).count(), MAX_CMDS as usize);

        const M: ModDef = ModDef { id: "m", deps: &[], init: init_fan };
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let ground = |p: IVec3| if p.y < 64 { STONE } else { AIR };
        take_log();
        let mut e = Edits::new(&ground, &mut lv);
        e.run(vec![Cmd::Break(IVec3::new(0, 60, 0))]);
        assert!(e.warned, "应有警告（层数或总数上限，先碰到哪个算哪个）");
        assert_eq!(e.spent, MAX_CMDS, "分叉的连锁应正好停在命令总数上限");
        drop(e);
        // 每次拆掉触发一次 BlockBroken；每个事件交 6 条换石头、6 条拆，执行的命令里大约一半是拆
        let broken = take_log().len();
        assert!(broken <= MAX_CMDS as usize);
        assert!(broken >= MAX_CMDS as usize / 4, "拆方块命令应接着触发方块被破坏事件，只拆了 {broken} 次");
    }

    fn init_swap(r: &mut Registrar) {
        let gold = || world::blocks::reg().default_of("gold_block").unwrap();
        r.on::<BreakBlock>(Prio::Normal, move |ev, ctx| ctx.cmd(Cmd::SetBlock(ev.pos, gold())));
        r.on::<PlaceBlock>(Prio::Normal, move |ev, ctx| ctx.cmd(Cmd::SetBlock(ev.pos, gold())));
    }

    /// 没取消的破坏、放置事件。破坏（按 vanilla-parity design.md D7 的新规格改）：命令先执行，换上的金块也被挖掉，
    /// 按原来的泥土掉落。放置（vanilla-parity design.md D8）：命令在事件里马上执行，主格被换成金块就不再正式放，金块留下来。
    #[test]
    fn break_and_place_cmds_run_after() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_swap };
        let r = world::blocks::reg();
        let (dirt, gold) = (r.default_of("dirt").unwrap(), r.default_of("gold_block").unwrap());
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let ground = move |p: IVec3| if p.y < 64 { dirt } else { AIR };
        let pl = Player::new(DVec3::new(5.5, 64.0, 5.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        let mut e = Edits::new(&ground, &mut lv);
        assert!(e.dig(IVec3::new(0, 63, 0), &who));
        assert_eq!(e.get(IVec3::new(0, 63, 0)), AIR);
        let u = crate::place::Use { pos: IVec3::new(2, 63, 0), face: crate::place::UP, point: DVec3::new(2.5, 64.0, 0.5), inside: false, yaw: 0.0, pitch: 90.0, shift: false };
        assert!(e.place_as(dirt, u, &who).is_some());
        assert_eq!(e.get(IVec3::new(2, 64, 0)), gold);
        drop(e);
        let pops: Vec<&str> = lv.events.iter().filter_map(|ev| if let crate::level::Event::Pop { stack, .. } = ev { Some(stack.name()) } else { None }).collect();
        assert_eq!(pops, ["dirt"]);
    }

    fn init_turn_chest(r: &mut Registrar) {
        r.on::<BreakBlock>(Prio::Normal, |ev, ctx| {
            let r = world::blocks::reg();
            ctx.cmd(Cmd::SetBlock(ev.pos, r.with(r.default_of("chest").unwrap(), "facing", "east")));
        });
    }

    /// 换上的方块带方块实体（箱子里有东西）：箱子里的东西掉出来，按记下的方块（朝北的箱子）掉落（vanilla-parity design.md D7）。
    #[test]
    fn dig_replaced_with_block_entity() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_turn_chest };
        let r = world::blocks::reg();
        let chest = r.default_of("chest").unwrap();
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let p = IVec3::new(0, 64, 0);
        let ground = move |q: IVec3| if q == p { chest } else if q.y < 64 { STONE } else { AIR };
        let pl = Player::new(DVec3::new(3.5, 64.0, 3.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        let mut e = Edits::new(&ground, &mut lv);
        e.entity(p).items[0] = Some(Stack::named("diamond", 5).unwrap());
        assert!(e.dig(p, &who));
        assert_eq!(e.get(p), AIR);
        drop(e);
        let mut pops: Vec<(&str, u8)> = lv.events.iter().filter_map(|ev| if let crate::level::Event::Pop { stack, .. } = ev { Some((stack.name(), stack.count)) } else { None }).collect();
        pops.sort();
        assert_eq!(pops, [("chest", 1), ("diamond", 5)]);
        assert!(lv.events.iter().any(|ev| matches!(ev, crate::level::Event::Broke { id, .. } if *id == chest)), "按记下的状态出粒子和声音");
    }

    /// 创造模式：换上的方块被挖空，什么也不掉。
    #[test]
    fn dig_replaced_creative_drops_nothing() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_swap };
        let dirt = world::blocks::reg().default_of("dirt").unwrap();
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let ground = move |p: IVec3| if p.y < 64 { dirt } else { AIR };
        let pl = Player::new(DVec3::new(5.5, 64.0, 5.5), GameMode::Creative);
        let who = Actor::new(&pl, None);
        let mut e = Edits::new(&ground, &mut lv);
        assert!(e.dig(IVec3::new(0, 63, 0), &who));
        assert_eq!(e.get(IVec3::new(0, 63, 0)), AIR);
        drop(e);
        assert!(!lv.events.iter().any(|ev| matches!(ev, crate::level::Event::Pop { .. } | crate::level::Event::Throw { .. })));
    }

    fn init_clear_and_log(r: &mut Registrar) {
        r.on::<BreakBlock>(Prio::Normal, |ev, ctx| {
            let water = world::blocks::reg().default_of("water").unwrap();
            ctx.cmd(Cmd::SetBlock(ev.pos, if ev.pos.x == 0 { AIR } else { water }));
        });
        r.on::<BlockDrops>(Prio::Normal, |_, _| log("drops"));
        r.on::<BlockBroken>(Prio::Normal, |_, _| log("broken"));
    }

    /// 事件后这一格已经是空的（命令换成空气，或者换成水：`getFluidState` 写回的还是水）：`removeBlock` 返回 false，
    /// 不掉东西，不发掉落事件和方块被破坏事件。
    #[test]
    fn dig_replaced_already_empty() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_clear_and_log };
        let r = world::blocks::reg();
        let (dirt, water) = (r.default_of("dirt").unwrap(), r.default_of("water").unwrap());
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let ground = move |p: IVec3| if p.y < 64 { dirt } else { AIR };
        let pl = Player::new(DVec3::new(5.5, 64.0, 5.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        take_log();
        let mut e = Edits::new(&ground, &mut lv);
        assert!(e.dig(IVec3::new(0, 63, 0), &who));
        assert!(e.dig(IVec3::new(2, 63, 0), &who));
        assert_eq!(e.get(IVec3::new(0, 63, 0)), AIR);
        assert_eq!(e.get(IVec3::new(2, 63, 0)), water, "命令放的水留着");
        drop(e);
        assert!(take_log().is_empty(), "不发掉落事件和方块被破坏事件");
        assert!(!lv.events.iter().any(|ev| matches!(ev, crate::level::Event::Pop { .. })));
    }

    fn up_use(at: IVec3) -> crate::place::Use {
        crate::place::Use { pos: at, face: crate::place::UP, point: at.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false, yaw: 0.0, pitch: 90.0, shift: false }
    }

    /// 没有处理器时 `place_as` 和 `place` 的结果逐格一样（门、床、泥土；vanilla-parity design.md D8）。
    #[test]
    fn place_as_without_handlers_same_as_place() {
        let r = world::blocks::reg();
        // 地面是泥土：高草要种在泥土上
        let dirt = r.default_of("dirt").unwrap();
        let ground = move |p: IVec3| if p.y < 64 { dirt } else { AIR };
        let pl = Player::new(DVec3::new(6.5, 64.0, 6.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        for name in ["oak_door", "red_bed", "dirt", "tall_grass"] {
            let item = r.default_of(name).unwrap();
            let (mut la, mut lb) = (Level::new(1), Level::new(1));
            let mut a = Edits::new(&ground, &mut la);
            let mut b = Edits::new(&ground, &mut lb);
            let at = IVec3::new(0, 63, 0);
            let ra = a.place_as(item, up_use(at), &who);
            let rb = b.place(item, up_use(at), &pl.bbox());
            assert_eq!(ra, rb, "{name}");
            assert!(ra.is_some(), "{name} 应放得下");
            for x in -2..=2 {
                for y in 62..=67 {
                    for z in -2..=2 {
                        let q = IVec3::new(x, y, z);
                        assert_eq!(a.get(q), b.get(q), "{name} 在 {q}");
                    }
                }
            }
        }
    }

    fn init_cancel_place(r: &mut Registrar) {
        r.on::<PlaceBlock>(Prio::Normal, |ev, _| ev.cancel = true);
    }

    /// 取消时写回原来的方块是普通的 `set`：对着这一格的侦测器收到形状更新、排上计划刻（`BlockSnapshot.restoreToLocation`）。
    #[test]
    fn place_cancel_updates_observer() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_cancel_place };
        let r = world::blocks::reg();
        // (1,64,0) 的侦测器脸朝西，看着 (0,64,0)
        let observer = r.with(r.default_of("observer").unwrap(), "facing", "west");
        let obs = IVec3::new(1, 64, 0);
        let ground = move |p: IVec3| if p == obs { observer } else if p.y < 64 { STONE } else { AIR };
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let pl = Player::new(DVec3::new(6.5, 64.0, 6.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        let mut e = Edits::new(&ground, &mut lv);
        assert_eq!(e.place_as(r.default_of("dirt").unwrap(), up_use(IVec3::new(0, 63, 0)), &who), None);
        assert_eq!(e.get(IVec3::new(0, 64, 0)), AIR);
        drop(e);
        assert!(lv.scheduled(obs), "侦测器应收到形状更新");
    }

    /// 取消放门、床、高草：还原时形状更新拆掉另一半不掉东西（NeoForge `restoringBlockSnapshots`），不会多出物品。
    #[test]
    fn place_cancel_two_block_no_drops() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_cancel_place };
        let r = world::blocks::reg();
        let dirt = r.default_of("dirt").unwrap();
        let ground = move |p: IVec3| if p.y < 64 { dirt } else { AIR };
        let pl = Player::new(DVec3::new(6.5, 64.0, 6.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        for name in ["oak_door", "red_bed", "tall_grass", "sunflower"] {
            let mut lv = Level::new(1);
            lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
            let mut e = Edits::new(&ground, &mut lv);
            assert_eq!(e.place_as(r.default_of(name).unwrap(), up_use(IVec3::new(0, 63, 0)), &who), None);
            for q in [IVec3::new(0, 64, 0), IVec3::new(0, 65, 0), IVec3::new(0, 64, 1), IVec3::new(0, 64, -1)] {
                assert_eq!(e.get(q), AIR, "{name} 在 {q}");
            }
            drop(e);
            let pops: Vec<_> = lv.events.iter().filter(|ev| matches!(ev, crate::level::Event::Pop { .. } | crate::level::Event::Throw { .. })).collect();
            assert!(pops.is_empty(), "{name} 不应掉东西：{pops:?}");
        }
    }

    fn init_chest_beside(r: &mut Registrar) {
        r.on::<PlaceBlock>(Prio::Normal, |ev, ctx| {
            let r = world::blocks::reg();
            let right = r.with(r.with(r.default_of("chest").unwrap(), "facing", "north"), "type", "right");
            ctx.cmd(Cmd::SetBlock(ev.pos + IVec3::X, right));
        });
    }

    /// 命令在旁边放了箱子，主格的箱子在形状更新里连过去（同一种方块、状态变了）：照常正式放，有方块实体
    /// （NeoForge 放行后对快照格照样 `onPlace`、`markAndNotifyBlock`）。
    #[test]
    fn place_main_state_changed_still_placed() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_chest_beside };
        let r = world::blocks::reg();
        let chest = r.default_of("chest").unwrap();
        let ground = |p: IVec3| if p.y < 64 { STONE } else { AIR };
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let pl = Player::new(DVec3::new(6.5, 64.0, 6.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        let mut e = Edits::new(&ground, &mut lv);
        let p = IVec3::new(0, 64, 0);
        let got = e.place_as(chest, up_use(IVec3::new(0, 63, 0)), &who).expect("应放下");
        let now = e.get(p);
        assert!(r.same_block(now, chest), "主格应还是箱子：{}", r.full_name(now));
        assert_eq!(r.get(now, "type"), Some("left"), "应和旁边的箱子连上");
        assert_eq!(got, (p, now));
        drop(e);
        assert!(lv.entities.contains_key(&p), "主格的箱子应有方块实体");
    }

    /// 主格被命令换掉、门的上半还在：换主格时上半收到形状更新，自己消失（vanilla-parity design.md D8 第 4 步）。
    #[test]
    fn place_main_replaced_door_upper_goes() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_swap };
        let r = world::blocks::reg();
        let gold = r.default_of("gold_block").unwrap();
        let ground = |p: IVec3| if p.y < 64 { STONE } else { AIR };
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let pl = Player::new(DVec3::new(6.5, 64.0, 6.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        let mut e = Edits::new(&ground, &mut lv);
        let p = IVec3::new(0, 64, 0);
        assert_eq!(e.place_as(r.default_of("oak_door").unwrap(), up_use(IVec3::new(0, 63, 0)), &who), Some((p, gold)));
        assert_eq!(e.get(p), gold);
        assert_eq!(e.get(p + IVec3::Y), AIR, "门的上半应自己消失");
    }

    fn init_drops_log(r: &mut Registrar) {
        r.on::<BlockDrops>(Prio::Normal, |ev, _| log(if ev.drops.is_empty() { "drops 0" } else { "drops some" }));
    }

    /// 生存模式空手挖石头（采集不了、本来不掉）：掉落事件也触发一次，列表为空，地上什么也不掉。
    #[test]
    fn drops_fire_when_nothing_drops() {
        const M: ModDef = ModDef { id: "m", deps: &[], init: init_drops_log };
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let ground = |p: IVec3| if p.y < 64 { STONE } else { AIR };
        let pl = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        take_log();
        let mut e = Edits::new(&ground, &mut lv);
        assert!(e.dig(IVec3::new(0, 63, 0), &who));
        drop(e);
        assert_eq!(take_log(), ["drops 0"]);
        assert!(!lv.events.iter().any(|ev| matches!(ev, crate::level::Event::Pop { .. })));
    }

    #[test]
    fn no_handlers_no_alloc() {
        let mut lv = Level::new(1);
        let view = |_: IVec3| AIR;
        let pl = Player::new(DVec3::ZERO, GameMode::Survival);
        let who = Actor::new(&pl, None);
        let before = allocs();
        let cmds = lv.fire::<PlayerTick>(&view, &mut PlayerTick { actor: &who, tick: 1 });
        assert!(cmds.is_empty());
        drop(cmds);
        assert_eq!(allocs(), before, "Level::fire 没有处理器时分配了内存");
        let mut e = Edits::new(&view, &mut lv);
        let before = allocs();
        e.fire::<BlockBroken>(&mut BlockBroken { pos: IVec3::ZERO, state: AIR, actor: None });
        e.fire::<BreakBlock>(&mut BreakBlock { pos: IVec3::ZERO, state: AIR, actor: &who, cancel: false });
        assert_eq!(allocs(), before, "Edits::fire 没有处理器时分配了内存");
    }

    #[test]
    fn event_names() {
        assert_eq!(event_name::<BreakBlock>(), "BreakBlock");
        assert_eq!(event_name::<MobSpawn>(), "MobSpawn");
        assert_eq!(event_name::<PlayerTick>(), "PlayerTick");
    }

    /// 遗留处理器（模组位置 -1）panic：日志写"内置"（vanilla-parity design.md D1）。
    #[test]
    fn legacy_panic_logged_as_builtin() {
        let mut h = Hooks::empty();
        BlockBroken::list_mut(&mut h).push(Entry { key: (Prio::Normal, -1, 0), f: Box::new(|_, _| panic!("rmc-test 遗留处理器出错")) });
        let cap = world::log::Capture::start();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| broke(&h)));
        assert!(r.is_err(), "panic 应传到触发的地方");
        assert!(cap.lines().iter().any(|l| l.contains("内置") && l.contains("BlockBroken")), "{:?}", cap.lines());
    }

    fn init_nested_panic(r: &mut Registrar) {
        // 第 1 层：拆上面一格；第 2 层（拆那一格引起的方块被破坏事件）panic
        r.on::<BlockBroken>(Prio::Normal, |ev, ctx| {
            if ctx.depth() >= 2 {
                panic!("rmc-test 第二层出错");
            }
            ctx.cmd(Cmd::Break(ev.pos + IVec3::Y));
        });
    }

    /// 处理器交出的命令又引起别的事件、在里面那层 panic：命令在外层的 `fire` 返回以后才执行，栈上只有里面那层的守卫，
    /// 只写一条（vanilla-parity design.md D1）。
    #[test]
    fn nested_panic_logged_once() {
        const M: ModDef = ModDef { id: "rmc_nest_panic", deps: &[], init: init_nested_panic };
        let mut lv = Level::new(1);
        lv.set_hooks(std::sync::Arc::new(build(&[&M], &Env::default()).unwrap()));
        let pillar = |p: IVec3| if p.x == 0 && p.z == 0 && (0..3).contains(&p.y) { STONE } else { AIR };
        let pl = Player::new(DVec3::new(5.5, 64.0, 5.5), GameMode::Survival);
        let who = Actor::new(&pl, None);
        let cap = world::log::Capture::start();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut e = Edits::new(&pillar, &mut lv);
            e.dig(IVec3::ZERO, &who);
        }));
        assert!(r.is_err(), "panic 应传到触发的地方");
        let mine: Vec<String> = cap.lines().into_iter().filter(|l| l.contains("rmc_nest_panic")).collect();
        assert_eq!(mine.len(), 1, "只有出错的那一层写一条：{mine:?}");
        assert!(mine.iter().all(|l| l.contains("BlockBroken")), "{mine:?}");
    }

    #[test]
    fn same_seed_same_random() {
        let view = |_: IVec3| AIR;
        let roll = |seed: u64| {
            let mut c = Ctx::new(&view, World::default(), &[], rng_seed(seed, 1), 1);
            (0..100).map(|_| c.random()).collect::<Vec<f32>>()
        };
        assert_eq!(roll(7), roll(7));
        assert_ne!(roll(7), roll(8));
        assert!(roll(7).iter().all(|r| (0.0..1.0).contains(r)));
    }

    /// 原版 Identifier.validNamespaceChar 允许的字符，逐个抄下来：`_` `-` `a`～`z` `0`～`9` `.`。
    const VANILLA: &str = "_-abcdefghijklmnopqrstuvwxyz0123456789.";

    #[test]
    fn id_chars_match_vanilla() {
        // ASCII 全部逐个对照，再加几个非 ASCII 的
        for c in (0u8..128).map(char::from).chain(['é', 'Ａ', '中', 'ı', 'ſ']) {
            assert_eq!(valid_id(&c.to_string()), VANILLA.contains(c), "字符 {c:?}");
        }
    }

    #[test]
    fn id_whole_string() {
        // isValidNamespace：".." 不行，"." 和别的点组合可以；本项目另外不许空
        assert!(!valid_id(".."));
        assert!(!valid_id(""));
        assert!(valid_id("."));
        assert!(valid_id("..."));
        assert!(valid_id("my_mod.v2-x"));
        assert!(!valid_id("InControl"));
        assert!(!valid_id("a:b"));
        assert!(!valid_id("a/b"));
        assert!(!valid_id("in control"));
    }
}
