// 照抄原版 26.3 net/minecraft/world/entity/npc/villager/{Villager,AbstractVillager,VillagerData,VillagerDataHolder,VillagerProfession}.java
// 改动：
// - 行为在 `core.rs`、`work.rs`、`rest.rs`、`social.rs`、`panic.rs`，菜单在 `menu.rs`，传闻在 `gossip.rs`；
// - 交易要整个世界才掷得了，所以有了职业、升了级当刻记下，这一刻走完时掷（design.md D2）；
// - 女巫、袭击、村庄英雄、经验球等别的变更（变更的 debt.md）。

//! 村民（openspec 变更 vanilla-extra-villager-mob，规格 vanilla-extra-villager）。

pub(crate) mod core;
pub mod gossip;
pub mod menu;
mod panic;
mod rest;
mod sensors;
pub(crate) mod social;
mod work;

pub use menu::{Extra, KEY as MENU};

use crate::zombie_villager::{PLAINS, PROFESSIONS, TYPES};
use gossip::{GossipType, Gossips, Uuid};
use modapi::brain::{Activity, ActivityData, Brain, BrainProvider, MemoryStatus, VILLAGER_ACTIVITY, BABY_VILLAGER_ACTIVITY, memory as mem};
use modapi::serde_json::{Map, Value, json};
use modapi::trading::{self, MerchantOffer, MerchantOffers};
use modapi::{
    Attribute, AttributeSupplier, BellRing, Cause, Cmd, Ctx, Effect, EntityClass, EntityFields, EntityKey, EntityRef, EntityTypeBuilder, GoalCtx, Interaction, Mob, MobCategory, MobEffectInstance, PoiType, Prio, Registrar, Slot, Sounds, Stack,
    Used, item_tag,
};

/// `Villager.SPEED_MODIFIER`
const SPEED: f32 = 0.5;
/// `BREEDING_FOOD_THRESHOLD`
const BREEDING_FOOD: i32 = 12;
const GOSSIP_COOLDOWN: i64 = 1200;
const GOSSIP_DECAY: i64 = 24000;
const MAX_GOSSIP_TOPICS: usize = 10;
/// `VillagerData.NEXT_LEVEL_XP_THRESHOLDS`
const XP: [i32; 5] = [0, 10, 70, 150, 250];
pub const MAX_LEVEL: u8 = 5;

/// 没有职业、傻子、农民在 [`PROFESSIONS`] 里第几个。
pub const NONE: u8 = 0;
pub const FARMER: u8 = 5;
pub const NITWIT: u8 = 11;

const SOUNDS: Sounds =
    Sounds { ambient: "minecraft:entity.villager.ambient", baby_ambient: "minecraft:entity.villager.ambient", hurt: "minecraft:entity.villager.hurt", death: "minecraft:entity.villager.death" };

/// 八格背包（`SimpleContainer(8)`）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inventory(pub [Slot; 8]);

impl Inventory {
    /// `canAddItem`：放得下至少一个。
    pub fn can_add(&self, s: &Stack) -> bool {
        self.0.iter().any(|x| x.as_ref().is_none_or(|x| x.same(s) && x.count < x.max()))
    }

    /// `addItem`：先补满同种的，再放空格。返回放进去几个。
    pub fn add(&mut self, s: Stack) -> u8 {
        let mut left = s.count;
        for x in self.0.iter_mut() {
            if let Some(o) = x.as_ref().filter(|o| o.same(&s)) {
                let n = left.min(o.max().saturating_sub(o.count));
                *x = o.with(o.count + n);
                left -= n;
            }
        }
        if left > 0
            && let Some(x) = self.0.iter_mut().find(|x| x.is_none())
        {
            *x = s.with(left);
            left = 0;
        }
        s.count - left
    }

    pub fn remove(&mut self, slot: usize, n: u8) {
        self.0[slot] = self.0[slot].as_ref().and_then(|s| s.with(s.count.saturating_sub(n)));
    }

    /// `countItem`
    pub fn count(&self, name: &str) -> i32 {
        self.0.iter().flatten().filter(|s| s.name() == name).map(|s| s.count as i32).sum()
    }

    /// `countFoodPointsInInventory`
    pub fn food_points(&self) -> i32 {
        self.0.iter().flatten().map(|s| s.count as i32 * nutrition(s)).sum()
    }
}

/// 物品上的 `minecraft:villager_food`：吃一个顶几点，0 是不吃。
pub fn nutrition(s: &Stack) -> i32 {
    match s.name() {
        "bread" => 4,
        "carrot" | "potato" | "beetroot" => 1,
        _ => 0,
    }
}

/// 物品标签 `villager_plantable_seeds`。
pub fn plantable(s: &Stack) -> bool {
    matches!(s.name(), "wheat_seeds" | "potato" | "carrot" | "beetroot_seeds" | "torchflower_seeds" | "pitcher_pod") || item_tag(s, "villager_plantable_seeds")
}

/// `VillagerProfession.requestedItems`
fn requested(profession: u8, s: &Stack) -> bool {
    profession == FARMER && matches!(s.name(), "wheat" | "wheat_seeds" | "beetroot_seeds" | "bone_meal")
}

/// 正在和谁交易：实体编号和 UUID。
pub type Trader = (u32, Uuid);

/// 村民自己的字段。
#[derive(Clone, Debug, PartialEq)]
pub struct Villager {
    /// [`TYPES`]、[`PROFESSIONS`] 里第几个，几级。
    pub ty: u8,
    pub profession: u8,
    pub level: u8,
    /// `VillagerDataFinalized`：样子定了，不再照群系换。
    pub finalized: bool,
    pub xp: i32,
    pub food: i32,
    pub inventory: Inventory,
    pub gossips: Gossips,
    /// None = 还没掷过。
    pub offers: Option<MerchantOffers>,
    pub last_restock: i64,
    pub restocks_today: i32,
    pub last_gossip_decay: i64,
    /// 要发给客户端的：还摇几刻头。
    pub unhappy: u8,
    // ---- 下面的不进存档 ----
    pub trading: Option<Trader>,
    last_restock_day: i64,
    last_gossip: i64,
    /// 刚做成一笔的（`lastTradedPlayer`）。
    last_traded: Option<Trader>,
    /// 升级了，还没加的再生。
    leveled: bool,
    /// 要掷的那几级。
    to_roll: Vec<u8>,
    /// 上次建 `Brain` 时是不是小的。
    was_baby: Option<bool>,
    /// `Brain` 是照哪种职业建的：存档、命令换了职业要重建。
    built_for: Option<u8>,
    /// 上次对买卖出声是哪一刻。
    pub(self) said: i64,
}

impl Default for Villager {
    fn default() -> Self {
        Self {
            ty: PLAINS,
            profession: NONE,
            level: 1,
            finalized: false,
            xp: 0,
            food: 0,
            inventory: Inventory::default(),
            gossips: Gossips::default(),
            offers: None,
            last_restock: 0,
            restocks_today: 0,
            last_gossip_decay: 0,
            unhappy: 0,
            trading: None,
            last_restock_day: 0,
            last_gossip: 0,
            last_traded: None,
            leveled: false,
            to_roll: Vec::new(),
            was_baby: None,
            built_for: None,
            said: -100,
        }
    }
}

impl Villager {
    pub fn profession_name(&self) -> &'static str {
        PROFESSIONS[self.profession as usize]
    }

    /// 有没有交易可做（`VillagerProfession.getTrades` 不是空的）。
    pub fn has_trades(&self) -> bool {
        !matches!(self.profession, NONE | NITWIT)
    }

    /// `setVillagerData(withProfession)`：换了职业，原来的交易作废。
    pub fn set_profession(&mut self, profession: u8) {
        if self.profession != profession {
            (self.offers, self.profession, self.built_for) = (None, profession, Some(profession));
            self.to_roll.clear();
        }
    }

    /// `getOffers`：没掷过就记下要掷现在这一级的。
    fn ensure_offers(&mut self) {
        if self.offers.is_none() && self.has_trades() {
            self.offers = Some(MerchantOffers::default());
            self.to_roll.push(self.level);
        }
    }

    fn offers_mut(&mut self) -> &mut [MerchantOffer] {
        self.offers.as_mut().map_or(&mut [], |o| &mut o.0)
    }

    /// `VillagerData.getMaxXpPerLevel`：升下一级要攒到多少；满级是 None。
    fn next_level_xp(&self) -> Option<i32> {
        (1..MAX_LEVEL).contains(&self.level).then(|| XP[self.level as usize])
    }

    /// `updateSpecialPrices`：照他的名声重算打折。村庄英雄的效果还没有，接上时在这里再减（`0.3 + 0.0625 * 等级`）。
    pub fn update_special_prices(&mut self, who: Uuid) {
        let reputation = self.gossips.reputation(who);
        for o in self.offers_mut() {
            o.special_price_diff = if reputation == 0 { 0 } else { ((reputation as f32 * o.price_multiplier).floor() as i32).wrapping_neg() };
        }
    }

    fn update_prices_for_trader(&mut self) {
        if let Some((_, who)) = self.trading {
            self.update_special_prices(who);
        }
    }

    /// `stopTrading`
    pub fn stop_trading(&mut self) {
        self.trading = None;
        self.offers_mut().iter_mut().for_each(|o| o.special_price_diff = 0);
    }

    /// `notifyTrade` 和 `rewardTradeXp`：做成了第 `i` 笔。
    pub fn notify_trade(&mut self, i: usize) {
        let Some(o) = self.offers_mut().get_mut(i) else { return };
        o.uses += 1;
        let xp = o.xp;
        self.xp = self.xp.saturating_add(xp);
        self.last_traded = self.trading;
        // 一笔最多升一级
        if self.next_level_xp().is_some_and(|n| self.xp >= n) {
            self.level += 1;
            self.leveled = true;
            self.to_roll.push(self.level);
        }
    }

    fn update_demand(&mut self) {
        self.offers_mut().iter_mut().for_each(MerchantOffer::update_demand);
    }

    /// `restock`
    pub fn restock(&mut self, now: i64) {
        self.update_demand();
        self.offers_mut().iter_mut().for_each(|o| o.uses = 0);
        self.update_prices_for_trader();
        self.last_restock = now;
        self.restocks_today += 1;
    }

    /// `catchUpDemand`
    fn catch_up_demand(&mut self) {
        let missed = 2 - self.restocks_today;
        if missed > 0 {
            self.offers_mut().iter_mut().for_each(|o| o.uses = 0);
        }
        for _ in 0..missed {
            self.update_demand();
        }
        self.update_prices_for_trader();
    }

    /// `shouldRestock`：该不该补货；换了一天顺手把补货次数清掉。`day` 是第几天。
    pub fn should_restock(&mut self, now: i64, day: i64) -> bool {
        let new_day = now > self.last_restock + 12000 || self.last_restock_day > 0 && day > self.last_restock_day;
        self.last_restock_day = day;
        if new_day {
            self.last_restock = now;
            self.catch_up_demand();
            self.restocks_today = 0;
        }
        let allowed = self.restocks_today == 0 || self.restocks_today < 2 && now > self.last_restock + 2400;
        allowed && self.offers.iter().flat_map(|o| &o.0).any(MerchantOffer::needs_restock)
    }

    fn hungry(&self) -> bool {
        self.food < BREEDING_FOOD
    }

    /// `eatAndDigestFood`
    pub fn eat_and_digest(&mut self) {
        for slot in 0..self.inventory.0.len() {
            while self.hungry()
                && let Some(n) = self.inventory.0[slot].as_ref().map(nutrition).filter(|n| *n > 0)
            {
                self.food += n;
                self.inventory.remove(slot, 1);
            }
        }
        self.food -= BREEDING_FOOD;
    }

    /// `hasExcessFood`
    pub fn has_excess_food(&self) -> bool {
        self.inventory.food_points() >= 2 * BREEDING_FOOD
    }

    /// `wantsMoreFood`
    pub fn wants_more_food(&self) -> bool {
        self.inventory.food_points() < BREEDING_FOOD
    }

    /// 记一条传闻；正和他交易的话价钱跟着变（`onReputationEventFrom`）。
    pub fn add_gossip(&mut self, who: Uuid, list: &[(GossipType, i32)]) {
        for &(ty, n) in list {
            self.gossips.add(who, ty, n);
        }
        if self.trading.is_some_and(|t| t.1 == who) {
            self.update_special_prices(who);
        }
    }
}

/// `Villager.canBreed`
pub fn can_breed(m: &Mob) -> bool {
    m.data::<Villager>().is_some_and(|d| d.food + d.inventory.food_points() >= BREEDING_FOOD) && !m.is_sleeping() && m.age == 0
}

// ---------------- 字段 ----------------

fn name(n: &str) -> String {
    format!("minecraft:{n}")
}

fn save(d: &Villager, out: &mut Map<String, Value>) {
    out.insert("VillagerData".into(), json!({ "type": name(TYPES[d.ty as usize].0), "profession": name(d.profession_name()), "level": d.level }));
    out.insert("VillagerDataFinalized".into(), d.finalized.into());
    out.insert("FoodLevel".into(), d.food.into());
    out.insert("Gossips".into(), d.gossips.save());
    out.insert("Xp".into(), d.xp.into());
    out.insert("LastRestock".into(), d.last_restock.into());
    out.insert("LastGossipDecay".into(), d.last_gossip_decay.into());
    out.insert("RestocksToday".into(), d.restocks_today.into());
    if let Some(o) = &d.offers {
        out.insert("Offers".into(), o.write());
    }
    out.insert("Inventory".into(), d.inventory.0.iter().flatten().map(trading::write_stack).collect());
}

fn read(d: &mut Villager, input: &Map<String, Value>) {
    // 写坏的大数夹住，后面算起来不溢出、不转几十亿圈
    let time = |k: &str| (input.get(k).and_then(Value::as_f64).unwrap_or(0.0) as i64).clamp(-(1 << 60), 1 << 60);
    let int = |k: &str| time(k).clamp(-(1 << 30), 1 << 30) as i32;
    if let Some(v) = input.get("VillagerData") {
        let (ty, profession) = (crate::zombie_villager::type_named(v), crate::zombie_villager::profession_named(v));
        (d.ty, d.profession) = (ty, profession);
        d.level = v.get("level").and_then(Value::as_u64).unwrap_or(1).clamp(1, u8::MAX as u64) as u8;
        d.finalized = true;
    }
    d.finalized |= input.get("VillagerDataFinalized").is_some_and(|b| b.as_bool().unwrap_or_else(|| b.as_i64() == Some(1)));
    d.food = int("FoodLevel");
    d.gossips = input.get("Gossips").map(Gossips::read).unwrap_or_default();
    d.xp = int("Xp");
    d.last_restock = time("LastRestock");
    d.last_gossip_decay = time("LastGossipDecay");
    d.restocks_today = int("RestocksToday").max(0);
    d.offers = input.get("Offers").map(MerchantOffers::read);
    d.inventory = Inventory::default();
    for s in input.get("Inventory").and_then(Value::as_array).into_iter().flatten().filter_map(trading::read_stack) {
        d.inventory.add(s);
    }
}

fn fields() -> EntityFields {
    EntityFields::of(Villager::default)
        .save(save)
        .read(read)
        .sync(
            |d, out| out.extend([d.ty, d.profession, d.level, d.unhappy]),
            |d, b| {
                if let &[ty, profession, level, unhappy] = b
                    && (ty as usize) < TYPES.len()
                    && (profession as usize) < PROFESSIONS.len()
                {
                    (d.ty, d.profession, d.level, d.unhappy) = (ty, profession, level, unhappy);
                }
            },
        )
        .into()
}

// ---------------- 每刻 ----------------

/// 这一格的群系的人穿哪一种（`VillagerType.byBiome`）。
fn type_at(c: &GoalCtx, at: modapi::IVec3) -> u8 {
    TYPES.iter().position(|(_, biomes)| biomes.iter().any(|b| c.biome_is(at, b))).map_or(PLAINS, |i| i as u8)
}

/// 自己的字段；村民一定有。
fn me<'a>(c: &'a mut GoalCtx) -> &'a mut Villager {
    c.data_mut::<Villager>().expect("村民登记了字段")
}

/// `Villager.tick` 里 `Brain` 之前的部分。
fn tick(c: &mut GoalCtx) {
    // increaseMerchantCareer：做成交易当场办的，`NoAI` 的也一样
    if std::mem::take(&mut me(c).leveled) {
        c.add_effect(MobEffectInstance::new(Effect::Regeneration, 200, 0));
        roll_due(c);
    }
    let (baby, now) = (c.mob().baby(), c.game_time());
    if !me(c).finalized {
        let ty = type_at(c, c.position().floor().as_ivec3());
        (me(c).ty, me(c).finalized) = (ty, true);
    }
    let d = me(c);
    d.unhappy = d.unhappy.saturating_sub(1);
    // maybeDecayGossip
    if d.last_gossip_decay == 0 {
        d.last_gossip_decay = now;
    } else if now >= d.last_gossip_decay + GOSSIP_DECAY {
        d.gossips.decay();
        d.last_gossip_decay = now;
    }
    // ageBoundaryReached
    // `readAdditionalSaveData` 末尾的 refreshBrain：命令换了职业的
    let changed = d.built_for.replace(d.profession).is_some_and(|p| p != d.profession);
    if d.was_baby.replace(baby).is_some_and(|b| b != baby) || changed {
        c.refresh_brain();
    }
}

/// `customServerAiStep` 里 `Brain` 之后的部分。
fn after_brain(c: &mut GoalCtx) {
    let d = me(c);
    if let Some((_, who)) = d.last_traded.take() {
        d.add_gossip(who, &[(GossipType::Trading, 2)]);
        c.particles_around("minecraft:happy_villager");
    }
    let d = me(c);
    d.ensure_offers();
    if d.to_roll.is_empty() && d.trading.is_some() && d.offers.as_ref().is_none_or(|o| o.0.is_empty()) {
        d.stop_trading();
    }
    roll_due(c);
}

/// 有了职业、升了级要添的交易（`updateTrades`）。
fn roll_due(c: &mut GoalCtx) {
    let d = me(c);
    let (levels, profession) = (std::mem::take(&mut d.to_roll), d.profession_name());
    for n in levels {
        c.roll_offers(&trade_set(profession, n), rolled);
    }
}

fn trade_set(profession: &str, level: u8) -> String {
    format!("minecraft:{profession}/level_{level}")
}

/// 掷好的交易接在后面。
fn rolled(m: &mut Mob, list: Vec<MerchantOffer>) {
    if let Some(d) = m.data_mut::<Villager>() {
        d.offers.get_or_insert_default().0.extend(list);
        d.update_prices_for_trader();
    }
}

/// `setLastHurtByMob`、`die`：挨了 `by` 的打。
fn hurt(c: &mut GoalCtx, _: Cause, by: Option<EntityRef>) {
    let who = by.and_then(|e| c.player_uuid(e));
    if let Some(who) = who {
        me(c).add_gossip(who, &[(GossipType::MinorNegative, 25)]);
        if c.mob().alive() {
            c.particles_around("minecraft:angry_villager");
        }
    }
    if c.mob().alive() {
        return;
    }
    // tellWitnessesThatIWasMurdered
    if let Some(who) = who
        && let Some(seen) = c.brain().memory(&mem::NEAREST_VISIBLE_LIVING_ENTITIES).cloned()
    {
        let kind = c.mob().kind;
        for e in seen.find_all(c, |e| c.kind_of(e) == Some(kind)) {
            if let EntityRef::Mob(id) = e
                && let Some(d) = c.other_mut(id).and_then(|o| o.data_mut::<Villager>())
            {
                d.add_gossip(who, &[(GossipType::MajorNegative, 25)]);
            }
        }
    }
    core::release_all_pois(c);
    me(c).stop_trading();
}

/// `mobInteract`
fn interact(x: &mut Interaction) -> Used {
    let m = x.mob();
    let Some(d) = m.data::<Villager>() else { return Used::Pass };
    if x.held == Some("villager_spawn_egg") || !m.alive() || d.trading.is_some() || m.is_sleeping() {
        return Used::Pass;
    }
    // 只看有没有交易，不看职业：没有职业的也可以用命令给它交易
    let empty = d.offers.as_ref().map_or(!d.has_trades(), |o| o.0.is_empty());
    let refuses = m.baby() || empty && d.to_roll.is_empty();
    let (who, uuid, menu) = (x.player(), x.player_uuid(), x.menu(0));
    let Some(d) = x.mob_mut().data_mut::<Villager>() else { return Used::Pass };
    let (Some(uuid), Some(menu), false) = (uuid, menu, refuses) else {
        d.unhappy = 40;
        x.make_sound("minecraft:entity.villager.no");
        return Used::Done;
    };
    d.trading = Some((who, uuid));
    d.ensure_offers();
    d.update_special_prices(uuid);
    let (levels, profession) = (std::mem::take(&mut d.to_roll), d.profession_name());
    for n in levels {
        x.roll_offers(&trade_set(profession, n), rolled);
    }
    x.open_menu(menu)
}

fn wants_to_pick_up(c: &GoalCtx, s: &Stack) -> bool {
    let Some(d) = c.data::<Villager>() else { return false };
    (plantable(s) || nutrition(s) > 0 || matches!(s.name(), "wheat") || requested(d.profession, s)) && d.inventory.can_add(s)
}

// ---------------- Brain ----------------

fn activities(m: &Mob) -> Vec<ActivityData> {
    let profession = m.data::<Villager>().map_or(NONE, |d| d.profession);
    let mut l = vec![if m.baby() {
        ActivityData::new(Activity::PLAY, social::play_package(SPEED))
    } else {
        ActivityData::new(Activity::WORK, work::work_package(profession, SPEED)).requires(mem::JOB_SITE.key(), MemoryStatus::ValuePresent)
    }];
    l.extend([
        ActivityData::new(Activity::CORE, core::core_package(profession, SPEED)),
        ActivityData::new(Activity::MEET, social::meet_package(SPEED)).requires(mem::MEETING_POINT.key(), MemoryStatus::ValuePresent),
        ActivityData::new(Activity::REST, rest::rest_package(SPEED)),
        ActivityData::new(Activity::IDLE, social::idle_package(SPEED)),
        ActivityData::new(Activity::PANIC, panic::panic_package(SPEED)),
        // 袭击还没有：两种活动先登记着，没有谁会换过去
        ActivityData::new(Activity::PRE_RAID, Vec::new()),
        ActivityData::new(Activity::RAID, Vec::new()),
        ActivityData::new(Activity::HIDE, panic::hide_package(SPEED)),
    ]);
    l
}

fn init(b: &mut Brain, m: &Mob) {
    b.set_schedule(if m.baby() { BABY_VILLAGER_ACTIVITY } else { VILLAGER_ACTIVITY });
}

const BRAIN: BrainProvider = BrainProvider { opens_doors: true, required_path_length: 48.0, sensors: sensors::all, activities, init };

fn class() -> EntityClass {
    let mut class = EntityClass::animal()
        .fields(fields())
        .component(|m, key| (key == "minecraft:villager/variant").then(|| name(TYPES[m.data::<Villager>().map_or(PLAINS, |d| d.ty) as usize].0)))
        .tick(tick)
        .custom_server_ai_step(after_brain)
        .hurt_server(hurt)
        .mob_interact(interact)
        .menu(menu::key(), menu::rules)
        .picks_up(wants_to_pick_up, |c, s| me(c).inventory.add(s))
        .walk_target_value(|_| 0.0)
        .custom_persistence(|_| true)
        .not_leashable()
        // `getBreedOffspring(level, this)`：两个家长是同一个，样子一半随这里的群系（放下时会定），一半随它
        .egg_offspring(|parent, b, n| {
            if n(2) == 0
                && let Some(ty) = parent.data::<Villager>().map(|d| d.ty)
                && let Some(d) = b.data_mut::<Villager>()
            {
                (d.ty, d.finalized) = (ty, true);
            }
        })
        .sounds(SOUNDS)
        .ambient_sound(|m, _| match m.data::<Villager>() {
            _ if m.is_sleeping() => "",
            Some(d) if d.trading.is_some() => "minecraft:entity.villager.trade",
            _ => SOUNDS.ambient,
        })
        .baby_sized(0.49, 0.98, 0.63);
    class.brain = Some(BRAIN);
    class
}

/// `PoiTypes.bootstrap` 里村民用的；蜂箱、传送门、磁石、避雷针没有谁按兴趣点找，不登记。
fn register_pois(r: &mut Registrar) {
    const JOBS: [(&str, &[&str]); 13] = [
        ("armorer", &["blast_furnace"]),
        ("butcher", &["smoker"]),
        ("cartographer", &["cartography_table"]),
        ("cleric", &["brewing_stand"]),
        ("farmer", &["composter"]),
        ("fisherman", &["barrel"]),
        ("fletcher", &["fletching_table"]),
        ("leatherworker", &["cauldron", "lava_cauldron", "water_cauldron", "powder_snow_cauldron"]),
        ("librarian", &["lectern"]),
        ("mason", &["stonecutter"]),
        ("shepherd", &["loom"]),
        ("toolsmith", &["smithing_table"]),
        ("weaponsmith", &["grindstone"]),
    ];
    for (name, blocks) in JOBS {
        r.poi_type(name, blocks.iter().fold(PoiType::new(1, 1), |t, b| t.block(&format!("minecraft:{b}"))));
    }
    let beds = COLORS.iter().fold(PoiType::new(1, 1), |t, c| t.block_state(&format!("minecraft:{c}_bed"), &[("part", "head")]));
    r.poi_type("home", beds);
    r.poi_type("meeting", PoiType::new(32, 6).block("minecraft:bell"));
}

const COLORS: [&str; 16] =
    ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

/// `BellBlockEntity.updateEntities`：32 格以内有 `Brain` 的生物记下听到了钟响。
/// 原版找附近生物的结果记 60 刻，这期间才走近的听不到再敲的那一下；这里每次都现找。
fn hear_bell(e: &mut BellRing, ctx: &mut Ctx) {
    let middle = e.pos.as_dvec3() + 0.5;
    ctx.cmd(Cmd::edit_mobs(move |cx| {
        let now = cx.edits.lv.time as i64;
        for m in cx.mobs.list.iter_mut().filter(|m| m.alive() && m.pos.distance_squared(middle) < 32.0 * 32.0) {
            if let Some(b) = m.brain_mut() {
                b.set_memory(&mem::HEARD_BELL_TIME, now);
            }
        }
    }));
}

pub fn register(r: &mut Registrar) -> EntityKey {
    menu::register(r);
    register_pois(r);
    r.on::<BellRing>(Prio::Normal, hear_bell);
    let builder = EntityTypeBuilder::of(class(), MobCategory::Misc).sized(0.6, 1.95).eye_height(1.62).client_tracking_range(10);
    crate::mob(r, "villager", builder, AttributeSupplier::mob().add(Attribute::MovementSpeed, SPEED as f64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use modapi::trading::ItemCost;

    const WHO: Uuid = [1, 2, 3, 4];

    fn st(name: &str, n: u8) -> Stack {
        // 谁先取物品谁装：没装就取，注册表会冻成只有原版的
        modtest::install_test_mods_with(&[&crate::MOD]);
        Stack::named(name, n).unwrap_or_else(|| panic!("没有 {name}"))
    }

    /// 1 级的农民，一笔 20 小麦换 1 绿宝石，最多 16 次，每笔 2 点经验，系数 0.05。
    fn farmer() -> Villager {
        let offer = MerchantOffer::new(ItemCost::new(st("wheat", 20)), None, st("emerald", 1), 16, 2, 0.05);
        Villager { profession: FARMER, offers: Some(MerchantOffers(vec![offer])), ..Villager::default() }
    }

    /// 攒到 10 点升 2 级，一笔最多升一级；升级时记下要掷新的一级、要加再生。
    #[test]
    fn levels_up_once_per_trade() {
        let mut d = farmer();
        for _ in 0..4 {
            d.notify_trade(0);
        }
        assert_eq!((d.xp, d.level, d.leveled), (8, 1, false));
        d.notify_trade(0);
        assert_eq!((d.xp, d.level, d.leveled, d.to_roll.clone()), (10, 2, true, vec![2]));
        d.xp = 200;
        d.notify_trade(0);
        assert_eq!(d.level, 3);
        d.level = MAX_LEVEL;
        d.notify_trade(0);
        assert_eq!(d.level, MAX_LEVEL);
    }

    /// 一天补两次：头一次随时，第二次要隔 2400 刻；过了 12000 刻算新的一天。
    #[test]
    fn restocks_twice_a_day() {
        let mut d = farmer();
        d.last_restock = 100_000;
        d.offers_mut()[0].uses = 1;
        assert!(d.should_restock(100_001, 4));
        d.restock(100_001);
        assert_eq!(d.offers_mut()[0].uses, 0);
        assert!(!d.should_restock(103_000, 4), "没卖过的不用补");
        d.offers_mut()[0].uses = 1;
        assert!(!d.should_restock(102_401, 4), "还没隔够 2400 刻");
        assert!(d.should_restock(102_402, 4));
        d.restock(102_402);
        d.offers_mut()[0].uses = 1;
        assert!(!d.should_restock(110_000, 4), "一天只补两次");
        // 换了一天：漏掉的不用补需求，次数清零；没补过的把用掉的次数也清了
        d.restocks_today = 2;
        assert!(d.should_restock(110_001, 5));
        assert_eq!(d.restocks_today, 0);
    }

    /// 名声好便宜、坏了贵，向下取整；停下时改回来。
    #[test]
    fn reputation_changes_prices() {
        let mut d = farmer();
        d.trading = Some((1, WHO));
        d.add_gossip(WHO, &[(GossipType::MinorNegative, 25)]);
        assert_eq!(d.offers_mut()[0].special_price_diff, 2, "-25 × 0.05 = -1.25，向下取整 -2，贵 2");
        d.add_gossip(WHO, &[(GossipType::MajorPositive, 20)]);
        assert_eq!(d.offers_mut()[0].special_price_diff, -3, "75 × 0.05 = 3.75");
        d.stop_trading();
        assert_eq!((d.offers_mut()[0].special_price_diff, d.trading), (0, None));
    }

    /// 吃到 12 点就停，再消化掉 12 点。
    #[test]
    fn eats_until_full() {
        let mut d = Villager::default();
        d.inventory.add(st("carrot", 3));
        d.inventory.add(st("bread", 5));
        d.eat_and_digest();
        // 3 根胡萝卜 3 点，再吃 3 个面包到 15 点
        assert_eq!((d.food, d.inventory.count("carrot"), d.inventory.count("bread")), (3, 0, 2));
    }

    /// 存了再读一样；换了职业交易作废。
    #[test]
    fn saves_and_reads() {
        let mut d = farmer();
        (d.ty, d.finalized, d.xp, d.food, d.last_restock, d.last_gossip_decay, d.restocks_today) = (0, true, 7, 5, 1234, 99, 1);
        d.inventory.add(st("bread", 6));
        d.gossips.add(WHO, GossipType::Trading, 10);
        let mut out = Map::new();
        save(&d, &mut out);
        let mut back = Villager::default();
        read(&mut back, &out);
        assert_eq!(back, d);
        d.set_profession(NONE);
        assert_eq!(d.offers, None);
    }

    #[test]
    fn inventory_fills_same_kind_first() {
        let mut i = Inventory::default();
        assert_eq!(i.add(st("wheat", 60)), 60);
        assert_eq!(i.add(st("wheat", 10)), 10);
        assert_eq!((i.0[0].as_ref().map(|s| s.count), i.0[1].as_ref().map(|s| s.count)), (Some(64), Some(6)));
        for _ in 2..8 {
            i.add(st("bread", 64));
        }
        assert!(i.can_add(&st("wheat", 1)) && !i.can_add(&st("bread", 1)));
        assert_eq!(i.add(st("wheat", 64)), 58, "只放得下 58 个");
    }
}
