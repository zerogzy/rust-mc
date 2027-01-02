//! 游戏规则和难度，照原版 26.3 `world/level/gamerules/GameRules`、`GameRule`、`world/Difficulty`（openspec 变更 commands-rules）。
//! 改动：值只有布尔和整数两种，统一存成 `i32`；规则是下标，读一条规则是数组取数。
//!
//! 规则表和 `data/gamerules.txt`（`tools/命令导出/gamerules.py` 从原版源码导出）逐行一致，有测试守着。

use crate::level::Level;
use crate::player::GameMode;
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// 规则的类型（`GameRuleType`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    /// 取值范围，两头都含（`IntegerArgumentType.integer(min, max)`）。
    Int(i32, i32),
}

/// 一条规则的定义。
#[derive(Clone, Copy, Debug)]
pub struct Def {
    /// 不带 `minecraft:` 的名字。
    pub id: &'static str,
    pub kind: Kind,
    /// 布尔是 0、1。
    pub default: i32,
}

/// 一条规则：[`DEFS`] 里的下标。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rule(u8);

const B: Kind = Kind::Bool;
const fn from(min: i32) -> Kind {
    Kind::Int(min, i32::MAX)
}

macro_rules! table {
    ($($name:ident = $id:literal, $kind:expr, $default:expr;)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u8)]
        enum Ix { $($name),* }
        impl Rule {
            $(pub const $name: Rule = Rule(Ix::$name as u8);)*
        }
        /// 全部规则，照原版注册的先后。
        pub const DEFS: &[Def] = &[$(Def { id: $id, kind: $kind, default: $default as i32 }),*];
    };
}

table! {
    ADVANCE_TIME = "advance_time", B, true;
    ADVANCE_WEATHER = "advance_weather", B, true;
    ALLOW_ENTERING_NETHER_USING_PORTALS = "allow_entering_nether_using_portals", B, true;
    BLOCK_DROPS = "block_drops", B, true;
    BLOCK_EXPLOSION_DROP_DECAY = "block_explosion_drop_decay", B, true;
    COMMAND_BLOCKS_WORK = "command_blocks_work", B, true;
    COMMAND_BLOCK_OUTPUT = "command_block_output", B, true;
    DROWNING_DAMAGE = "drowning_damage", B, true;
    ELYTRA_MOVEMENT_CHECK = "elytra_movement_check", B, true;
    ENDER_PEARLS_VANISH_ON_DEATH = "ender_pearls_vanish_on_death", B, true;
    ENTITY_DROPS = "entity_drops", B, true;
    FALL_DAMAGE = "fall_damage", B, true;
    FIRE_DAMAGE = "fire_damage", B, true;
    FIRE_SPREAD_RADIUS_AROUND_PLAYER = "fire_spread_radius_around_player", from(-1), 128;
    FORGIVE_DEAD_PLAYERS = "forgive_dead_players", B, true;
    FREEZE_DAMAGE = "freeze_damage", B, true;
    GLOBAL_SOUND_EVENTS = "global_sound_events", B, true;
    IMMEDIATE_RESPAWN = "immediate_respawn", B, false;
    KEEP_INVENTORY = "keep_inventory", B, false;
    LAVA_SOURCE_CONVERSION = "lava_source_conversion", B, false;
    LIMITED_CRAFTING = "limited_crafting", B, false;
    LOCATOR_BAR = "locator_bar", B, true;
    LOG_ADMIN_COMMANDS = "log_admin_commands", B, true;
    MAX_BLOCK_MODIFICATIONS = "max_block_modifications", from(1), 32768;
    MAX_COMMAND_FORKS = "max_command_forks", from(0), 65536;
    MAX_COMMAND_SEQUENCE_LENGTH = "max_command_sequence_length", from(0), 65536;
    MAX_ENTITY_CRAMMING = "max_entity_cramming", from(0), 24;
    MAX_SNOW_ACCUMULATION_HEIGHT = "max_snow_accumulation_height", Kind::Int(0, 8), 1;
    MOB_DROPS = "mob_drops", B, true;
    MOB_EXPLOSION_DROP_DECAY = "mob_explosion_drop_decay", B, true;
    MOB_GRIEFING = "mob_griefing", B, true;
    NATURAL_HEALTH_REGENERATION = "natural_health_regeneration", B, true;
    PLAYER_MOVEMENT_CHECK = "player_movement_check", B, true;
    PLAYERS_NETHER_PORTAL_CREATIVE_DELAY = "players_nether_portal_creative_delay", from(0), 0;
    PLAYERS_NETHER_PORTAL_DEFAULT_DELAY = "players_nether_portal_default_delay", from(0), 80;
    PLAYERS_SLEEPING_PERCENTAGE = "players_sleeping_percentage", from(0), 100;
    PROJECTILES_CAN_BREAK_BLOCKS = "projectiles_can_break_blocks", B, true;
    PVP = "pvp", B, true;
    RAIDS = "raids", B, true;
    RANDOM_TICK_SPEED = "random_tick_speed", from(0), 3;
    REDUCED_DEBUG_INFO = "reduced_debug_info", B, false;
    RESPAWN_RADIUS = "respawn_radius", from(0), 10;
    SEND_COMMAND_FEEDBACK = "send_command_feedback", B, true;
    SHOW_ADVANCEMENT_MESSAGES = "show_advancement_messages", B, true;
    SHOW_DEATH_MESSAGES = "show_death_messages", B, true;
    SPAWNER_BLOCKS_WORK = "spawner_blocks_work", B, true;
    SPAWN_MOBS = "spawn_mobs", B, true;
    SPAWN_MONSTERS = "spawn_monsters", B, true;
    SPAWN_PATROLS = "spawn_patrols", B, true;
    SPAWN_PHANTOMS = "spawn_phantoms", B, true;
    SPAWN_WANDERING_TRADERS = "spawn_wandering_traders", B, true;
    SPAWN_WARDENS = "spawn_wardens", B, true;
    SPECTATORS_GENERATE_CHUNKS = "spectators_generate_chunks", B, true;
    SPREAD_VINES = "spread_vines", B, true;
    TNT_EXPLODES = "tnt_explodes", B, true;
    TNT_EXPLOSION_DROP_DECAY = "tnt_explosion_drop_decay", B, false;
    UNIVERSAL_ANGER = "universal_anger", B, false;
    WATER_SOURCE_CONVERSION = "water_source_conversion", B, true;
}

/// 从原版导出的清单，一行一条：名字、类型、默认值、最小、最大、类别。
const EXPORT: &str = include_str!("../data/gamerules.txt");

impl Rule {
    pub fn all() -> impl Iterator<Item = Rule> {
        (0..DEFS.len()).map(|i| Rule(i as u8))
    }

    pub fn def(self) -> &'static Def {
        &DEFS[self.0 as usize]
    }

    /// 按名字找，带不带 `minecraft:` 都行。
    pub fn find(name: &str) -> Option<Rule> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        DEFS.iter().position(|d| d.id == name).map(|i| Rule(i as u8))
    }

    /// 值的写法（`GameRule.serialize`）：布尔是 `true`、`false`。
    pub fn text(self, v: i32) -> String {
        match self.def().kind {
            Kind::Bool => (v != 0).to_string(),
            Kind::Int(..) => v.to_string(),
        }
    }

    /// 类别的名字（`GameRule.category`），界面上分组用：从原版导出的清单里查，次序和表一样（下面的测试守着）。
    pub fn category(self) -> &'static str {
        EXPORT.lines().nth(self.0 as usize).and_then(|l| l.split(' ').nth(5)).unwrap_or("misc")
    }

    /// 界面上写进去的字读成值（`GameRule.deserialize`）；读不成、超出范围的是 None。
    pub fn parse(self, s: &str) -> Option<i32> {
        let v = match self.def().kind {
            Kind::Bool => s.parse::<bool>().ok()? as i32,
            // `StringReader.readInt` 不认前面的加号
            Kind::Int(..) if s.starts_with('+') => return None,
            Kind::Int(..) => s.parse().ok()?,
        };
        self.accepts(v).then_some(v)
    }

    /// 这个值合不合这条规则的类型和范围。
    pub fn accepts(self, v: i32) -> bool {
        match self.def().kind {
            Kind::Bool => v == 0 || v == 1,
            Kind::Int(min, max) => (min..=max).contains(&v),
        }
    }
}

/// 一个世界的规则值（`GameRules`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameRules {
    values: Vec<i32>,
}

impl Default for GameRules {
    fn default() -> Self {
        Self { values: DEFS.iter().map(|d| d.default).collect() }
    }
}

impl GameRules {
    /// 整数规则的值；布尔规则是 0、1（也是 `/gamerule` 的返回值，`GameRule.getCommandResult`）。
    pub fn get(&self, r: Rule) -> i32 {
        self.values[r.0 as usize]
    }

    /// 布尔规则开没开。
    pub fn on(&self, r: Rule) -> bool {
        self.get(r) != 0
    }

    /// 改一条；值不合类型或范围时不改，返回 false。
    pub fn set(&mut self, r: Rule, v: i32) -> bool {
        let ok = r.accepts(v);
        if ok {
            self.values[r.0 as usize] = v;
        }
        ok
    }

    /// 存档里的写法（`GameRuleMap.CODEC`）：`{"minecraft:名字": 值}`，布尔写 `true`、`false`。
    fn save(&self) -> Value {
        let map: Map<String, Value> = Rule::all()
            .map(|r| {
                let v = self.get(r);
                (format!("minecraft:{}", r.def().id), if r.def().kind == Kind::Bool { json!(v != 0) } else { json!(v) })
            })
            .collect();
        Value::Object(map)
    }

    /// 读 [`Self::save`] 存的；读不懂的写警告、用默认值。
    fn restore(v: &Value) -> Self {
        let mut rules = Self::default();
        let Some(map) = v.as_object() else {
            if !v.is_null() {
                world::log::warn("存档的游戏规则读不懂，全部用默认值".to_string());
            }
            return rules;
        };
        for (name, v) in map {
            let Some(r) = Rule::find(name) else {
                world::log::warn(format!("存档里有不认识的游戏规则 {name}，忽略"));
                continue;
            };
            let value = match (r.def().kind, v) {
                (Kind::Bool, Value::Bool(b)) => Some(*b as i32),
                (Kind::Int(..), Value::Number(n)) => n.as_i64().and_then(|n| i32::try_from(n).ok()),
                _ => None,
            };
            if !value.is_some_and(|v| rules.set(r, v)) {
                world::log::warn(format!("存档里游戏规则 {name} 的值 {v} 不对，用默认值"));
            }
        }
        rules
    }
}

/// 难度（`Difficulty`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Difficulty {
    Peaceful,
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    pub const ALL: [Difficulty; 4] = [Self::Peaceful, Self::Easy, Self::Normal, Self::Hard];

    /// 编号 0～3（`getId`）。
    pub fn id(self) -> i32 {
        self as i32
    }

    /// 命令和存档里的名字（`getSerializedName`）。
    pub fn name(self) -> &'static str {
        ["peaceful", "easy", "normal", "hard"][self as usize]
    }

    pub fn by_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.name() == name)
    }

    /// 显示名的语言键（`getDisplayName`）。
    pub fn key(self) -> &'static str {
        ["options.difficulty.peaceful", "options.difficulty.easy", "options.difficulty.normal", "options.difficulty.hard"][self as usize]
    }

    /// 按难度缩放的伤害（`Player.hurtServer` 里 `source.scalesWithDifficulty()` 那一段）。
    pub fn scale(self, damage: f32) -> f32 {
        match self {
            Self::Peaceful => 0.0,
            Self::Easy => (damage / 2.0 + 1.0).min(damage),
            Self::Normal => damage,
            Self::Hard => damage * 3.0 / 2.0,
        }
    }

    /// 蜜蜂蜇人中毒几刻（`Bee.doHurtTarget`）。
    pub fn bee_poison(self) -> i32 {
        match self {
            Self::Normal => 200,
            Self::Hard => 360,
            _ => 0,
        }
    }
}

/// 玩家身上要用的规则和难度：`Player` 的方法拿不到 `Level`，每刻由 [`Level::brief`] 抄一份（design.md D1）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ForPlayer {
    pub drowning: bool,
    pub fall: bool,
    pub fire: bool,
    pub freeze: bool,
    /// `natural_health_regeneration`
    pub regen: bool,
    pub difficulty: Difficulty,
}

impl Default for ForPlayer {
    fn default() -> Self {
        Self { drowning: true, fall: true, fire: true, freeze: true, regen: true, difficulty: Difficulty::Normal }
    }
}

/// 生物要用的规则和难度：`Mobs` 的方法拿不到 `Level`，每刻由 [`Level::brief_mobs`] 抄一份。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ForMobs {
    /// `spawn_mobs`
    pub spawn: bool,
    /// `spawn_monsters`
    pub monsters: bool,
    /// `mob_griefing`
    pub griefing: bool,
    /// `mob_drops`
    pub drops: bool,
    /// `pvp`
    pub pvp: bool,
    /// `universal_anger`
    pub universal_anger: bool,
    /// `forgive_dead_players`
    pub forgive_dead_players: bool,
    pub difficulty: Difficulty,
}

impl Default for ForMobs {
    fn default() -> Self {
        Self { spawn: true, monsters: true, griefing: true, drops: true, pvp: true, universal_anger: false, forgive_dead_players: true, difficulty: Difficulty::Normal }
    }
}

impl ForMobs {
    /// 现在生成不生成怪物分类的生物（`ServerLevel.isSpawningMonsters`，加上 `NaturalSpawner` 里和平难度那一条）。
    pub fn spawns_monsters(&self) -> bool {
        self.spawn && self.monsters && self.difficulty != Difficulty::Peaceful
    }
}

impl Level {
    /// 火能不能在这一格附近蔓延（`ServerLevel.canSpreadFireAround`）：规则 `fire_spread_radius_around_player` 是 -1 时哪里都行，
    /// 否则要有不是旁观的玩家离得比它近。没人填过玩家位置（[`Level::players`] 是 None）时当作够近。
    pub fn fire_spreads_at(&self, p: glam::IVec3) -> bool {
        let radius = self.game_rules.get(Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER);
        radius == -1 || self.players.as_ref().is_none_or(|v| v.iter().any(|q| q.distance(p.as_dvec3()) < radius as f64))
    }

    /// 把玩家要用的规则、难度和世界边界抄到他身上，记下他在哪；持有 `Level` 的一方每刻在玩家更新之前调。
    pub fn brief(&mut self, p: &mut crate::player::Player) {
        self.players = Some(if p.mode == GameMode::Spectator { Vec::new() } else { vec![p.pos] });
        p.world = self.for_player();
        p.border = self.border.clone();
    }

    /// 玩家要用的规则和难度，现在的。
    pub fn for_player(&self) -> ForPlayer {
        let r = &self.game_rules;
        ForPlayer {
            drowning: r.on(Rule::DROWNING_DAMAGE),
            fall: r.on(Rule::FALL_DAMAGE),
            fire: r.on(Rule::FIRE_DAMAGE),
            freeze: r.on(Rule::FREEZE_DAMAGE),
            regen: r.on(Rule::NATURAL_HEALTH_REGENERATION),
            difficulty: self.difficulty,
        }
    }

    /// 把生物要用的规则、难度、世界边界、强制加载的区块和维度抄给 `Mobs`，兴趣点的变化交给它；每刻在生物更新之前调。
    pub fn brief_mobs(&mut self, mobs: &mut crate::mob::Mobs) {
        for (p, was, now) in self.poi_changes.drain(..) {
            mobs.poi.block_changed(p, was, now);
        }
        mobs.take_hives(self);
        mobs.shape_changes.append(&mut self.shape_changes);
        self.watch_shapes = mobs.minds;
        mobs.game_time = self.time as i64;
        let r = &self.game_rules;
        mobs.world = ForMobs {
            spawn: r.on(Rule::SPAWN_MOBS),
            monsters: r.on(Rule::SPAWN_MONSTERS),
            griefing: r.on(Rule::MOB_GRIEFING),
            drops: r.on(Rule::MOB_DROPS),
            pvp: r.on(Rule::PVP),
            universal_anger: r.on(Rule::UNIVERSAL_ANGER),
            forgive_dead_players: r.on(Rule::FORGIVE_DEAD_PLAYERS),
            difficulty: self.difficulty,
        };
        mobs.set_sky_darken(self.sky_darken());
        mobs.set_dimension(self.dimension);
        mobs.border = self.border.bounds();
        if !Arc::ptr_eq(&mobs.enchantments, &self.enchantments) {
            mobs.enchantments = self.enchantments.clone();
        }
        mobs.forceloads.clone_from(&self.forceloads);
    }
}

/// 游戏模式在命令和存档里的名字（`GameType.getName`）。
pub fn mode_name(m: GameMode) -> &'static str {
    match m {
        GameMode::Survival => "survival",
        GameMode::Creative => "creative",
        GameMode::Spectator => "spectator",
    }
}

fn mode_by_name(name: &str) -> Option<GameMode> {
    [GameMode::Survival, GameMode::Creative, GameMode::Spectator].into_iter().find(|m| mode_name(*m) == name)
}

/// 存进存档的规则、难度和它的锁、默认游戏模式（design.md D7；锁见 openspec 变更 world-options D1，没锁时不写）。刻速不存。
pub fn save(lv: &Level) -> Value {
    let mut v = json!({ "game_rules": lv.game_rules.save(), "difficulty": lv.difficulty.name(), "game_type": mode_name(lv.default_mode) });
    if lv.difficulty_locked {
        v["difficulty_locked"] = json!(true);
    }
    v
}

/// 和存档里没有这一项时读出来的一样：规则全是默认值、难度普通、默认游戏模式就是玩家的模式 `mode`。这时不用写进存档。
pub fn is_default(lv: &Level, mode: GameMode) -> bool {
    lv.difficulty == Difficulty::default() && !lv.difficulty_locked && lv.default_mode == mode && Rule::all().all(|r| lv.game_rules.get(r) == r.def().default)
}

/// 读 [`save`] 存的；没有的、读不懂的用默认值（默认游戏模式不动）。
pub fn restore(lv: &mut Level, v: &Value) {
    lv.game_rules = GameRules::restore(v.get("game_rules").unwrap_or(&Value::Null));
    lv.difficulty = match v.get("difficulty") {
        None => Difficulty::default(),
        Some(d) => d.as_str().and_then(Difficulty::by_name).unwrap_or_else(|| {
            world::log::warn(format!("存档里的难度 {d} 不认识，用普通"));
            Difficulty::default()
        }),
    };
    lv.difficulty_locked = v.get("difficulty_locked").and_then(Value::as_bool).unwrap_or(false);
    if let Some(m) = v.get("game_type") {
        match m.as_str().and_then(mode_by_name) {
            Some(m) => lv.default_mode = m,
            None => world::log::warn(format!("存档里的默认游戏模式 {m} 不认识，不改")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 规则表和从原版导出的清单逐行一致（design.md D2）。
    #[test]
    fn table_matches_the_export() {
        let lines: Vec<&str> = EXPORT.lines().collect();
        assert_eq!(lines.len(), DEFS.len(), "条数不一样");
        for (line, d) in lines.iter().zip(DEFS) {
            let f: Vec<&str> = line.split(' ').collect();
            assert_eq!(f.len(), 6, "{line}");
            assert_eq!(f[0], d.id);
            match d.kind {
                Kind::Bool => assert_eq!((f[1], f[2], f[3], f[4]), ("bool", if d.default != 0 { "true" } else { "false" }, "-", "-"), "{line}"),
                Kind::Int(min, max) => assert_eq!((f[1], f[2].parse(), f[3].parse(), f[4].parse()), ("int", Ok(d.default), Ok(min), Ok(max)), "{line}"),
            }
        }
        assert!(Rule::find("max_minecart_speed").is_none());
        // 常量和表对得上
        assert_eq!(Rule::KEEP_INVENTORY.def().id, "keep_inventory");
        assert_eq!(Rule::WATER_SOURCE_CONVERSION.def().id, "water_source_conversion");
        assert_eq!(Rule::find("minecraft:random_tick_speed"), Some(Rule::RANDOM_TICK_SPEED));
    }

    #[test]
    fn set_checks_type_and_range() {
        let mut r = GameRules::default();
        assert!(!r.set(Rule::RANDOM_TICK_SPEED, -1) && r.get(Rule::RANDOM_TICK_SPEED) == 3);
        assert!(!r.set(Rule::MAX_SNOW_ACCUMULATION_HEIGHT, 9) && r.set(Rule::MAX_SNOW_ACCUMULATION_HEIGHT, 8));
        assert!(!r.set(Rule::KEEP_INVENTORY, 3) && r.set(Rule::KEEP_INVENTORY, 1) && r.on(Rule::KEEP_INVENTORY));
        assert!(r.set(Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER, -1) && !r.set(Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER, -2));
        assert_eq!((Rule::KEEP_INVENTORY.text(1), Rule::RANDOM_TICK_SPEED.text(7)), ("true".to_string(), "7".to_string()));
    }

    #[test]
    fn difficulty_scales_damage() {
        let d = |d: Difficulty| [d.scale(4.0), d.scale(1.0)];
        assert_eq!(d(Difficulty::Peaceful), [0.0, 0.0]);
        assert_eq!(d(Difficulty::Easy), [3.0, 1.0]);
        assert_eq!(d(Difficulty::Normal), [4.0, 1.0]);
        assert_eq!(d(Difficulty::Hard), [6.0, 1.5]);
    }
}
