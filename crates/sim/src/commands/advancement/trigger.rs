//! 进度的触发器和条件（openspec 变更 advancements design.md D1、D3、D6），照原版 26.3 `CriteriaTriggers`、
//! `advancements/triggers/*`。引擎没有对应动作的只读写法，不会触发。

use crate::commands::args::Bounds;
use crate::commands::entity::EntityId;
use crate::commands::item_test::{ItemPredicate, bounds};
use crate::commands::loot::read::{R, float, id, int, list, map, need, opt, string, unknown};
use crate::commands::loot::{Cond, Env, Kind, P, Params, fits};
use crate::commands::nbt::{Compound, Tag};
use crate::item::{Slot, Stack};
use crate::vitals::Cause;
use glam::{DVec3, IVec3};
use std::sync::Arc;
use world::BlockId;

macro_rules! triggers {
    ($($name:ident $id:literal,)*) => {
        /// 触发器（`CriteriaTriggers`）。
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Trigger { $($name,)* }

        impl Trigger {
            const ALL: &[(Trigger, &str)] = &[$((Trigger::$name, $id),)*];
        }
    };
}

triggers! {
    Impossible "impossible",
    PlayerKilledEntity "player_killed_entity",
    EntityKilledPlayer "entity_killed_player",
    EnterBlock "enter_block",
    InventoryChanged "inventory_changed",
    RecipeUnlocked "recipe_unlocked",
    PlayerHurtEntity "player_hurt_entity",
    EntityHurtPlayer "entity_hurt_player",
    EnchantedItem "enchanted_item",
    FilledBucket "filled_bucket",
    BrewedPotion "brewed_potion",
    ConstructBeacon "construct_beacon",
    UsedEnderEye "used_ender_eye",
    SummonedEntity "summoned_entity",
    BredAnimals "bred_animals",
    Location "location",
    SleptInBed "slept_in_bed",
    CuredZombieVillager "cured_zombie_villager",
    VillagerTrade "villager_trade",
    ItemDurabilityChanged "item_durability_changed",
    Levitation "levitation",
    ChangedDimension "changed_dimension",
    Tick "tick",
    TameAnimal "tame_animal",
    PlacedBlock "placed_block",
    ConsumeItem "consume_item",
    EffectsChanged "effects_changed",
    UsedTotem "used_totem",
    NetherTravel "nether_travel",
    FishingRodHooked "fishing_rod_hooked",
    ChanneledLightning "channeled_lightning",
    ShotCrossbow "shot_crossbow",
    SpearMobs "spear_mobs",
    KilledByArrow "killed_by_arrow",
    HeroOfTheVillage "hero_of_the_village",
    VoluntaryExile "voluntary_exile",
    SlideDownBlock "slide_down_block",
    BeeNestDestroyed "bee_nest_destroyed",
    TargetHit "target_hit",
    ItemUsedOnBlock "item_used_on_block",
    DefaultBlockUse "default_block_use",
    AnyBlockUse "any_block_use",
    ContainerLoot "player_generates_container_loot",
    ThrownItemByEntity "thrown_item_picked_up_by_entity",
    ThrownItemByPlayer "thrown_item_picked_up_by_player",
    PlayerInteracted "player_interacted_with_entity",
    PlayerSheared "player_sheared_equipment",
    StartedRiding "started_riding",
    LightningStrike "lightning_strike",
    UsingItem "using_item",
    FallFromHeight "fall_from_height",
    RideInLava "ride_entity_in_lava",
    KillNearSculk "kill_mob_near_sculk_catalyst",
    AllayDrop "allay_drop_item_on_block",
    AvoidVibration "avoid_vibration",
    RecipeCrafted "recipe_crafted",
    CrafterRecipeCrafted "crafter_recipe_crafted",
    FallAfterExplosion "fall_after_explosion",
}

impl Trigger {
    pub(super) fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|t| t.1 == name).map(|t| t.0)
    }

    pub(super) fn bit(self) -> u64 {
        1 << self as u32
    }
}

/// 受了什么伤（`DamageSource`）。
#[derive(Clone, Debug, Default)]
pub struct Hit {
    pub cause: Option<Cause>,
    /// 谁干的、直接碰到的是谁。
    pub by: Option<EntityId>,
    pub direct: Option<EntityId>,
    /// 护甲减之前的伤害（原版 `hurtServer` 里“打出的”和“受到的”传的都是它）。
    pub damage: f32,
    /// 被盾牌全挡住了。
    pub blocked: bool,
}

impl Hit {
    /// 玩家亲手打的。
    pub fn player(cause: Cause, damage: f32) -> Self {
        Self { cause: Some(cause), by: Some(EntityId::DOER), direct: Some(EntityId::DOER), damage, ..Self::default() }
    }
}

/// 玩家做了一件事：触发时的东西。用不上的不填。
#[derive(Clone, Debug, Default)]
pub struct Done {
    /// 吃的、用的、变了的那一叠。
    pub item: Slot,
    /// 哪一格、当时是什么方块。
    pub block: Option<(IVec3, BlockId)>,
    /// 对谁做的；繁殖时是两只亲代和幼崽。
    pub who: Vec<EntityId>,
    pub hit: Option<Hit>,
    /// 配方、战利品表的完整 id。
    pub id: String,
    /// 同一次取出炉子成品结算的配方，要先全学会，再逐条触发合成。
    pub smelted: Option<Box<[crate::item::Name]>>,
    /// 合成用掉的材料；物品栏变了时是身上全部的东西。
    pub items: Vec<Stack>,
    /// 物品栏里满的、空的、有东西的各几格。
    pub slots: [i32; 3],
    /// 从哪开始摔的。
    pub from: DVec3,
    /// 磨损以后用掉了多少耐久。
    pub worn: i32,
}

/// 记在 `Level`、`Mobs` 上等命令引擎取走的事。没人听的不记。
#[derive(Default)]
pub struct Notes {
    /// 有人听的触发器（[`Trigger::bit`]）。
    pub(crate) on: u64,
    pub(crate) list: Vec<(Trigger, Done)>,
}

impl Notes {
    /// 引擎有一刻没来取（没有命令引擎的测试）时不会一直涨。
    const MAX: usize = 4096;

    pub fn wants(&self, t: Trigger) -> bool {
        self.on & t.bit() != 0
    }

    pub fn add(&mut self, t: Trigger, done: impl FnOnce() -> Done) {
        // 合成过的配方要学会，没人听也要记
        if (self.wants(t) || t == Trigger::RecipeCrafted) && self.list.len() < Self::MAX {
            self.list.push((t, done()));
        }
    }
}

type Test = Arc<dyn Fn(&mut Env, &Done) -> bool + Send + Sync>;

/// `Criterion`
pub(crate) struct Criterion {
    pub trigger: Trigger,
    /// 只写了一项物品的 `inventory_changed`：变了的那一叠对不上这些位就不用看（[`item_bit`]）。
    pub mask: Option<u64>,
    /// `player`：玩家自己要对得上的。
    player: Option<Cond>,
    test: Test,
}

impl Criterion {
    /// `SimpleCriterionTrigger.trigger`：先看事情，再看玩家。
    pub fn has(&self, e: &mut Env, d: &Done) -> bool {
        let me = e.c.cmds.myself();
        (self.test)(e, d) && on(e, Some(me), &self.player)
    }
}

/// `EntityPredicate.createContext`：从玩家的位置看这个实体。没写条件的成立。
fn on(e: &mut Env, who: Option<EntityId>, cond: &Option<Cond>) -> bool {
    let Some(f) = cond else { return true };
    if who.is_none() {
        return false;
    }
    e.p = Params { origin: e.c.host.player().pos, this: who, ..Params::default() };
    f(e)
}

fn holds(p: &Option<ItemPredicate>, s: &Slot) -> bool {
    p.as_ref().is_none_or(|p| fits(p, s))
}

const ANY: Bounds<i32> = Bounds { min: None, max: None };

/// 一个触发器的 `conditions`。
struct Read<'a> {
    p: P<'a>,
    c: &'a Compound,
}

impl Read<'_> {
    /// 实体的条件。模组 jar 的旧写法是一列条件，或者直接写实体谓词。
    fn who(&self, k: &str) -> R<Option<Cond>> {
        opt(self.c, k, |t| match t {
            Tag::Compound(c) if self.p.old && !c.contains_key("condition") => {
                let f = self.p.entity_test(t)?;
                Ok(Arc::new(move |e: &mut Env| {
                    let at = e.p.origin;
                    e.p.this.is_some_and(|w| f(e, w, Some(at)))
                }) as Cond)
            }
            Tag::List(_) if self.p.old => self.p.cond_direct(t),
            t => self.p.cond(t),
        })
    }

    fn whos(&self, k: &str) -> R<()> {
        opt(self.c, k, |t| list(t)?.iter().try_for_each(|t| self.p.cond(t).map(drop))).map(drop)
    }

    fn item(&self, k: &str) -> R<Option<ItemPredicate>> {
        opt(self.c, k, |t| ItemPredicate::read(t, self.p.book))
    }

    fn items(&self, k: &str) -> R<Vec<ItemPredicate>> {
        Ok(opt(self.c, k, |t| list(t)?.iter().map(|t| ItemPredicate::read(t, self.p.book)).collect())?.unwrap_or_default())
    }

    fn ints(&self, k: &str) -> R<Bounds<i32>> {
        Ok(opt(self.c, k, bounds)?.unwrap_or(ANY))
    }

    /// 要有的一个或几个 id；`old` 是旧写法里的键。
    fn ids(&self, k: &str, old: &str) -> R<Vec<String>> {
        let t = match self.c.get(old).filter(|_| self.p.old) {
            Some(t) => t,
            None => need(self.c, k)?,
        };
        match t {
            Tag::List(l) => l.iter().map(id).collect(),
            t => Ok(vec![id(t)?]),
        }
    }

    /// `DamagePredicate`
    fn damage(&self, k: &str) -> R<Test> {
        let Some(t) = self.c.get(k) else { return Ok(Arc::new(|_, _| true)) };
        let c = map(t)?;
        let (dealt, taken) = (self.p.doubles(c, "dealt")?, self.p.doubles(c, "taken")?);
        let source = opt(c, "source_entity", |t| self.p.entity_test(t))?;
        let blocked = opt(c, "blocked", |t| t.as_f64().map(|v| v != 0.0).ok_or_else(|| format!("Not a boolean: {t}")))?;
        let kind = self.source(c, "type")?;
        Ok(Arc::new(move |e, d| {
            let Some(h) = &d.hit else { return false };
            let at = e.c.host.player().pos;
            let damage = h.damage as f64;
            dealt.has(damage) && taken.has(damage) && source.as_ref().is_none_or(|f| h.by.is_some_and(|w| f(e, w, Some(at)))) && blocked.is_none_or(|b| b == h.blocked) && kind(e, d)
        }))
    }

    /// `DamageSourcePredicate`
    fn source(&self, c: &Compound, k: &str) -> R<Test> {
        let Some(f) = opt(c, k, |t| self.p.damage_test(t))? else { return Ok(Arc::new(|_, _| true)) };
        Ok(Arc::new(move |e, d| {
            let Some(h) = &d.hit else { return false };
            let at = e.c.host.player().pos;
            e.p = Params { origin: at, damage: h.cause.map(|c| c.kind_id().to_string()), attacker: h.by, direct_attacker: h.direct, ..Params::default() };
            f(e, at)
        }))
    }

    /// 从开始的地方到玩家现在的地方（`DistanceTrigger`）。
    fn travel(&self) -> R<Test> {
        let start = opt(self.c, "start_position", |t| self.p.place_test(t))?;
        let far = opt(self.c, "distance", |t| self.p.distance_test(t))?;
        Ok(Arc::new(move |e, d| {
            let at = e.c.host.player().pos;
            start.as_ref().is_none_or(|f| f(e, d.from)) && far.as_ref().is_none_or(|f| f(d.from - at))
        }))
    }

    /// 方块在 `blocks` 里、`state` 对得上。
    fn block(&self) -> R<Test> {
        let mut c = Compound::new();
        for k in ["blocks", "state"] {
            c.extend(self.c.get(k).map(|t| (k.to_string(), t.clone())));
        }
        if self.p.old && let Some(t) = self.c.get("block") {
            c.insert("blocks".into(), t.clone());
        }
        let f = self.p.block_test(&Tag::Compound(c))?;
        Ok(Arc::new(move |_, d| d.block.is_some_and(|(_, b)| f.state(b))))
    }

    /// `location`：站在那一格看，工具是手里的（`ItemUsedOnLocationTrigger`）。
    fn place(&self) -> R<Test> {
        let Some(f) = opt(self.c, "location", |t| self.p.cond(t).or_else(|e| if self.p.old { self.p.cond_direct(t) } else { Err(e) }))? else {
            return Ok(Arc::new(|_, _| true));
        };
        Ok(Arc::new(move |e, d| {
            let Some((at, b)) = d.block else { return false };
            let origin = at.as_dvec3() + DVec3::splat(0.5);
            e.p = Params { origin, this: Some(e.c.cmds.myself()), block: Some(b), block_entity: Some(at), tool: d.item.clone().map(Some), ..Params::default() };
            f(e)
        }))
    }
}

/// `InventoryChangeTrigger.TriggerInstance.matches`
fn inventory(r: &Read) -> R<Test> {
    let slots = match r.c.get("slots") {
        Some(t) => {
            let c = map(t)?;
            let f = |k: &str| opt(c, k, bounds).map(|b| b.unwrap_or(ANY));
            [f("full")?, f("empty")?, f("occupied")?]
        }
        None => [ANY; 3],
    };
    let items = r.items("items")?;
    Ok(Arc::new(move |_, d| {
        if !slots.iter().zip(d.slots).all(|(b, n)| b.has(n)) {
            return false;
        }
        match items.as_slice() {
            [] => true,
            // 只写了一项的看变了的那一叠，几项的看身上全部
            [one] => d.item.as_ref().is_some_and(|s| one.has(s)),
            many => many.iter().all(|p| d.items.iter().any(|s| p.has(s))),
        }
    }))
}

/// `RecipeCraftedTrigger.TriggerInstance.matches`：每一项各用掉一份材料。
fn crafted(r: &Read) -> R<Test> {
    let (ids, want) = (r.ids("recipes", "recipe_id")?, r.items("ingredients")?);
    Ok(Arc::new(move |_, d| {
        let mut left = d.items.clone();
        ids.contains(&d.id) && want.iter().all(|p| left.iter().position(|s| p.has(s)).map(|i| left.remove(i)).is_some())
    }))
}

impl P<'_> {
    pub(super) fn criterion(&self, t: &Tag) -> R<Criterion> {
        let c = map(t)?;
        let name = id(need(c, "trigger")?)?;
        let Some(trigger) = Trigger::parse(name.strip_prefix("minecraft:").unwrap_or(&name)) else { return unknown("trigger_type", &name) };
        let none = Compound::new();
        let r = Read { p: *self, c: opt_map(c, "conditions")?.unwrap_or(&none) };
        // `ImpossibleTrigger` 什么都没有，连 `player` 也不读
        let player = if trigger == Trigger::Impossible { None } else { r.who("player")? };
        let mask = match (trigger, r.items("items")) {
            (Trigger::InventoryChanged, Ok(l)) if l.len() == 1 => Some(l[0].mask()),
            _ => None,
        };
        Ok(Criterion { trigger, mask, player, test: self.test(trigger, &r)? })
    }

    fn test(&self, trigger: Trigger, r: &Read) -> R<Test> {
        use Trigger::*;
        let never = || -> R<Test> { Ok(Arc::new(|_, _| false)) };
        Ok(match trigger {
            Impossible => return never(),
            Location | SleptInBed | Tick | HeroOfTheVillage | VoluntaryExile | AvoidVibration | StartedRiding => Arc::new(|_, _| true),
            PlayerKilledEntity | EntityKilledPlayer | KillNearSculk => {
                let (entity, blow) = (r.who("entity")?, r.source(r.c, "killing_blow")?);
                Arc::new(move |e, d| blow(e, d) && on(e, d.who.first().copied(), &entity))
            }
            PlayerHurtEntity => {
                let (damage, entity) = (r.damage("damage")?, r.who("entity")?);
                Arc::new(move |e, d| damage(e, d) && on(e, d.who.first().copied(), &entity))
            }
            EntityHurtPlayer => r.damage("damage")?,
            EnterBlock | SlideDownBlock => r.block()?,
            InventoryChanged => inventory(r)?,
            RecipeUnlocked => {
                let ids = r.ids("recipes", "recipe")?;
                Arc::new(move |_, d| ids.contains(&d.id))
            }
            RecipeCrafted | CrafterRecipeCrafted => crafted(r)?,
            ContainerLoot => {
                let ids = r.ids("loot_tables", "loot_table")?;
                Arc::new(move |_, d| ids.contains(&d.id))
            }
            FilledBucket | ConsumeItem | UsingItem | UsedTotem | ShotCrossbow => {
                let item = r.item("item")?;
                Arc::new(move |_, d| holds(&item, &d.item))
            }
            PlayerInteracted | PlayerSheared | ThrownItemByEntity | ThrownItemByPlayer => {
                let (item, entity) = (r.item("item")?, r.who("entity")?);
                Arc::new(move |e, d| holds(&item, &d.item) && on(e, d.who.first().copied(), &entity))
            }
            TameAnimal | SummonedEntity => {
                let entity = r.who("entity")?;
                Arc::new(move |e, d| on(e, d.who.first().copied(), &entity))
            }
            BredAnimals => {
                let (parent, partner, child) = (r.who("parent")?, r.who("partner")?, r.who("child")?);
                Arc::new(move |e, d| {
                    let [a, b] = [0, 1].map(|i| d.who.get(i).copied());
                    let pair = |e: &mut Env, a, b| on(e, a, &parent) && on(e, b, &partner);
                    on(e, d.who.get(2).copied(), &child) && (pair(e, a, b) || pair(e, b, a))
                })
            }
            ItemDurabilityChanged => {
                let (item, left, delta) = (r.item("item")?, r.ints("durability")?, r.ints("delta")?);
                Arc::new(move |_, d| {
                    let Some(s) = &d.item else { return false };
                    holds(&item, &d.item) && left.has(s.durability() as i32 - d.worn) && delta.has(s.damage as i32 - d.worn)
                })
            }
            PlacedBlock | ItemUsedOnBlock | AnyBlockUse | DefaultBlockUse | AllayDrop => r.place()?,
            EffectsChanged => {
                r.who("source")?;
                let known = r.c.contains_key("source");
                let effects = opt(r.c, "effects", |t| self.entity_part("effects", t))?;
                // 引擎不记效果是谁给的，写了 `source` 的不成立
                Arc::new(move |e, _| {
                    let me = e.c.cmds.myself();
                    !known && effects.as_ref().is_none_or(|f| f(e, me, None))
                })
            }
            NetherTravel | FallFromHeight | RideInLava => r.travel()?,
            FallAfterExplosion => {
                r.who("cause")?;
                r.travel()?
            }
            EnchantedItem => {
                (r.item("item")?, r.ints("levels")?);
                return never();
            }
            BrewedPotion => {
                // `PotionsPredicate`
                let want = opt(r.c, "potion", |t| {
                    opt(map(t)?, "potions", |t| {
                        let ids = self.set("potion", t)?;
                        match ids.iter().find(|id| crate::alchemy::Potion::parse(id).is_none()) {
                            Some(id) => unknown("potion", id),
                            None => Ok(ids),
                        }
                    })
                })?;
                Arc::new(move |_, d| {
                    let Some(c) = d.item.as_ref().and_then(crate::alchemy::PotionContents::of) else { return false };
                    want.iter().flatten().all(|w| c.potion.is_some_and(|p| w.contains(&p.get().id.to_string())))
                })
            }
            ConstructBeacon => {
                r.ints("level")?;
                return never();
            }
            UsedEnderEye => {
                self.doubles(r.c, "distance")?;
                return never();
            }
            CuredZombieVillager => {
                let (zombie, villager) = (r.who("zombie")?, r.who("villager")?);
                Arc::new(move |e, d| on(e, d.who.first().copied(), &zombie) && on(e, d.who.get(1).copied(), &villager))
            }
            VillagerTrade => {
                let (villager, item) = (r.who("villager")?, r.item("item")?);
                Arc::new(move |e, d| holds(&item, &d.item) && on(e, d.who.first().copied(), &villager))
            }
            Levitation => {
                opt(r.c, "distance", |t| self.distance_test(t))?;
                r.ints("duration")?;
                return never();
            }
            ChangedDimension => {
                (opt(r.c, "from", id)?, opt(r.c, "to", id)?);
                return never();
            }
            FishingRodHooked => {
                (r.item("rod")?, r.who("entity")?, r.item("item")?);
                return never();
            }
            ChanneledLightning => {
                r.whos("victims")?;
                return never();
            }
            SpearMobs => {
                opt(r.c, "count", int)?;
                return never();
            }
            KilledByArrow => {
                r.whos("victims")?;
                (r.ints("unique_entity_types")?, r.item("fired_from_weapon")?);
                return never();
            }
            BeeNestDestroyed => {
                r.block()?;
                (r.item("item")?, r.ints("num_bees_inside")?);
                return never();
            }
            TargetHit => {
                (r.ints("signal_strength")?, r.who("projectile")?);
                return never();
            }
            LightningStrike => {
                (r.who("lightning")?, r.who("bystander")?);
                return never();
            }
        })
    }

    /// 奖励（`AdvancementRewards`）。
    pub(super) fn rewards(&self, t: &Tag) -> R<Rewards> {
        let c = map(t)?;
        let all = |k: &str| Ok::<_, String>(opt(c, k, |t| list(t)?.iter().map(id).collect::<R<Vec<_>>>())?.unwrap_or_default());
        let loot = all("loot")?;
        if let Some(l) = loot.iter().find(|l| !self.book.loot.has(Kind::Table, l)) {
            return Err(format!("Failed to get element ResourceKey[minecraft:loot_table / {l}]"));
        }
        Ok(Rewards { experience: opt(c, "experience", int)?.unwrap_or(0), loot, recipes: all("recipes")?, function: opt(c, "function", id)? })
    }
}

fn opt_map<'t>(c: &'t Compound, k: &str) -> R<Option<&'t Compound>> {
    c.get(k).map(map).transpose()
}

#[derive(Default)]
pub(crate) struct Rewards {
    /// 给多少点经验。
    pub experience: i32,
    pub loot: Vec<String>,
    pub recipes: Vec<String>,
    pub function: Option<String>,
}

/// `AdvancementType`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Task,
    Challenge,
    Goal,
}

impl Frame {
    pub fn name(self) -> &'static str {
        match self {
            Frame::Task => "task",
            Frame::Challenge => "challenge",
            Frame::Goal => "goal",
        }
    }
}

/// `DisplayInfo`。说明、背景、藏不藏只有进度界面用，读的时候检查写法，不留着。
pub(crate) struct Display {
    pub icon: Slot,
    pub title: Tag,
    pub frame: Frame,
    pub toast: bool,
    pub announce: bool,
}

impl P<'_> {
    /// `root`：没有父进度。根要有背景，别的不能有。
    pub(super) fn display(&self, t: &Tag, root: bool) -> R<Display> {
        let c = map(t)?;
        let flag = |k: &str, d: bool| opt(c, k, |t| t.as_f64().map(|v| v != 0.0).ok_or_else(|| format!("Not a boolean: {t}"))).map(|v| v.unwrap_or(d));
        let text = |k: &str| {
            let t = need(c, k)?;
            crate::commands::check_text(t).map(|()| t.clone())
        };
        let icon = map(need(c, "icon")?)?;
        self.item(&id(need(icon, "id")?)?)?;
        opt(icon, "count", float)?;
        let frame = match opt(c, "frame", string)?.as_deref() {
            None | Some("task") => Frame::Task,
            Some("challenge") => Frame::Challenge,
            Some("goal") => Frame::Goal,
            Some(f) => return Err(format!("Unknown element name:{f}")),
        };
        match (opt(c, "background", id)?, root) {
            (None, true) => return Err("Visible advancement roots must have background".into()),
            (Some(_), false) if !self.old => return Err("Only advancement roots can have background".into()),
            _ => {}
        }
        flag("hidden", false)?;
        text("description")?;
        Ok(Display {
            icon: crate::commands::item_nbt::read(icon),
            title: text("title")?,
            frame,
            toast: flag("show_toast", true)?,
            announce: flag("announce_to_chat", true)?,
        })
    }
}
