//! 药水和药水内容（openspec 变更 vanilla-extra-potions，design.md D1、D2）。
//!
//! 照抄原版 26.3 net/minecraft/world/item/alchemy/{Potion,PotionContents}.java
//! 改动：药水由模组登记（[`Registrar::potion`]），`hooks::Built::install` 装一次就冻结；内容从物品组件读，按补丁编号记住。
//!
//! 引擎自己没有药水：没有模组登记时表是空的，`/give`、战利品函数照没有药水时的老样子做。

use crate::attribute::Attribute;
use crate::commands::nbt::{Compound, Tag};
use crate::commands::{full_id, ids};
use crate::components::{self, Patch};
use crate::effect::{self, MobEffectInstance};
use crate::hooks::{Cmd, Hooks, Registrar};
use crate::item::Stack;
use crate::item_use::HoverText;
use crate::mob::attributes::ModifierOperation;
use crate::vitals::Effect;
use std::sync::OnceLock;
use world::Identifier;

/// 组件名。
pub const POTION_CONTENTS: &str = "minecraft:potion_contents";
/// 时长打几折（`DataComponents.POTION_DURATION_SCALE`）。
pub const POTION_DURATION_SCALE: &str = "minecraft:potion_duration_scale";
/// `PotionContents.BASE_POTION_COLOR`，不带透明度。
pub const BASE_POTION_COLOR: u32 = 0x38_5DC6;

/// 登记好的一种药水，里面是登记的次序。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Potion(u16);

/// 照 26.3 `Potion`。
#[derive(Clone, Debug, PartialEq)]
pub struct PotionType {
    pub id: Identifier,
    /// 翻译键的后半：长效、强效的和普通的一样。
    pub name: &'static str,
    pub effects: Vec<MobEffectInstance>,
}

#[derive(Default)]
struct Pending(Vec<PotionType>);

static TABLE: OnceLock<Vec<PotionType>> = OnceLock::new();

impl Registrar<'_> {
    /// 登记药水 `<当前命名空间>:<path>`（`Registry.registerForHolder(BuiltInRegistries.POTION, …)`）。`name` 是翻译键的后半。
    /// 同一个 id 登记两次、路径不合法时 `build` 报错。
    pub fn potion(&mut self, path: &str, name: &'static str, effects: &[MobEffectInstance]) -> Potion {
        let m = self.mod_id();
        let Some(id) = self.own_id("药水", path) else { return Potion(u16::MAX) };
        let list = &mut self.ext::<Pending>().0;
        if list.iter().any(|t| t.id == id) {
            self.error(format!("模组 {m} 注册药水 {id}：这个 id 已经注册过了"));
            return Potion(u16::MAX);
        }
        list.push(PotionType { id, name, effects: effects.to_vec() });
        Potion(list.len() as u16 - 1)
    }
}

/// 这份事件总线里登记的药水，按次序。
pub fn registered(h: &Hooks) -> &[PotionType] {
    h.ext::<Pending>().map_or(&[], |p| &p.0)
}

/// 装药水表，只能一次。
pub(crate) fn install(h: &Hooks) -> Result<(), String> {
    TABLE.set(registered(h).to_vec()).map_err(|_| "药水表已经冻结：已经装过一次，不能再装".to_string())
}

fn table() -> &'static [PotionType] {
    TABLE.get().map_or(&[], |t| t)
}

/// 装好的全部药水，按登记的次序；没有模组登记是空的。
pub fn all() -> impl Iterator<Item = Potion> {
    (0..table().len()).map(|i| Potion(i as u16))
}

/// 有没有登记过药水。
pub fn any() -> bool {
    !table().is_empty()
}

impl Potion {
    /// 按完整 id 找。
    pub fn parse(id: &str) -> Option<Potion> {
        table().iter().position(|t| t.id.as_str() == id).map(|i| Potion(i as u16))
    }

    pub fn get(self) -> &'static PotionType {
        &table()[self.0 as usize]
    }

    /// 装着它的一叠物品（`PotionContents.createItemStack`）。
    pub fn stack(self, item: world::BlockId, count: u8) -> Stack {
        let mut s = Stack::new(item, count);
        PotionContents::from(self).put(&mut s);
        s
    }
}

/// 照 26.3 `PotionContents`。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PotionContents {
    pub potion: Option<Potion>,
    /// 0xRRGGBB。
    pub custom_color: Option<u32>,
    pub custom_effects: Vec<MobEffectInstance>,
    pub custom_name: Option<String>,
}

impl From<Potion> for PotionContents {
    fn from(p: Potion) -> Self {
        Self { potion: Some(p), ..Self::default() }
    }
}

static EMPTY: PotionContents = PotionContents { potion: None, custom_color: None, custom_effects: Vec::new(), custom_name: None };

impl PotionContents {
    /// 这一叠的药水内容；这种物品没有这个组件（或者被去掉了）是 None。
    pub fn of(s: &Stack) -> Option<&'static PotionContents> {
        components::potion(s.comps).unwrap_or_else(|| components::default_of(s.id, POTION_CONTENTS).map(|_| &EMPTY))
    }

    /// 读组件的值；认不出的部分当成没有（存档里可能是别的模组的药水）。
    pub fn read(t: &Tag) -> Self {
        let Some(c) = t.as_compound() else {
            return Self { potion: t.as_str().and_then(|s| Potion::parse(&full_id(s))), ..Self::default() };
        };
        let effects = match c.get("custom_effects") {
            Some(Tag::List(l)) => l.iter().filter_map(read_effect).collect(),
            _ => Vec::new(),
        };
        Self {
            potion: c.get("potion").and_then(Tag::as_str).and_then(|s| Potion::parse(&full_id(s))),
            custom_color: c.get("custom_color").and_then(Tag::as_f64).map(|v| v as i64 as u32),
            custom_effects: effects,
            custom_name: c.get("custom_name").and_then(Tag::as_str).map(str::to_string),
        }
    }

    /// 写成组件的值（`FULL_CODEC`）。
    pub fn write(&self) -> Tag {
        let mut c = Compound::new();
        if let Some(p) = self.potion {
            c.insert("potion".into(), Tag::String(p.get().id.as_str().to_string()));
        }
        if let Some(v) = self.custom_color {
            c.insert("custom_color".into(), Tag::Int(v as i32));
        }
        if !self.custom_effects.is_empty() {
            c.insert("custom_effects".into(), Tag::List(self.custom_effects.iter().map(write_effect).collect()));
        }
        if let Some(n) = &self.custom_name {
            c.insert("custom_name".into(), Tag::String(n.clone()));
        }
        Tag::Compound(c)
    }

    /// 写到物品上。
    pub fn put(&self, s: &mut Stack) {
        components::apply(s, &Patch::from([(POTION_CONTENTS.to_string(), Some(self.write()))]));
    }

    /// `PotionContents.is`：正好是这种药水，没有另加效果。
    pub fn is(&self, id: &str) -> bool {
        self.custom_effects.is_empty() && self.potion.is_some_and(|p| p.get().id.as_str() == id)
    }

    /// `getAllEffects`：药水自己的在前，另加的在后。
    pub fn all_effects(&self) -> impl Iterator<Item = MobEffectInstance> + '_ {
        self.potion.iter().flat_map(|p| p.get().effects.iter()).chain(&self.custom_effects).copied()
    }

    /// `forEachEffect`：时长按 `scale` 打折（`withScaledDuration`，最少 1 刻）。
    pub fn scaled_effects(&self, scale: f32) -> impl Iterator<Item = MobEffectInstance> + '_ {
        self.all_effects().map(move |e| if matches!(e.duration, -1 | 0) { e } else { MobEffectInstance { duration: ((e.duration as f32 * scale).floor() as i32).max(1), ..e } })
    }

    /// `applyToLivingEntity`：喝下去要给玩家的命令。瞬时的当场作用，别的加到身上。
    pub fn consumed(&self, scale: f32) -> impl Iterator<Item = Cmd> + '_ {
        self.scaled_effects(scale).map(|e| {
            if effect::is_instantaneous(e.effect) { Cmd::InstantEffect { effect: e.effect, amplifier: e.amplifier, scale: 1.0 } } else { Cmd::AddEffect(e) }
        })
    }

    pub fn has_effects(&self) -> bool {
        self.all_effects().next().is_some()
    }

    /// `getColor`，0xRRGGBB。
    pub fn color(&self) -> u32 {
        self.argb() & 0xFF_FFFF
    }

    /// `getColor`，带最高 8 位：算出来的是不透明的，`custom_color` 照写的。
    pub fn argb(&self) -> u32 {
        self.custom_color.unwrap_or_else(|| 0xFF00_0000 | color_of(self.all_effects()).unwrap_or(BASE_POTION_COLOR))
    }

    /// `getName`：`prefix` 后面接药水的名字。
    pub fn name_key(&self, prefix: &str) -> String {
        let name = self.custom_name.as_deref().or(self.potion.map(|p| p.get().name));
        format!("{prefix}{}", name.unwrap_or("empty"))
    }

    /// `addPotionTooltip`。
    pub fn tooltip(&self, scale: f32, t: &mut HoverText) {
        use crate::item_use::{GRAY, HoverArg};
        const BLUE: u32 = 0xFF55_55FF;
        const RED: u32 = 0xFFFF_5555;
        const PURPLE: u32 = 0xFFAA_00AA;
        let mut modifiers = Vec::new();
        for e in self.all_effects() {
            modifiers.extend(modifiers_of(e.effect, e.amplifier));
            // MobEffectCategory.getTooltipFormatting：中性的也是蓝色
            let color = if e.effect.good() { BLUE } else { RED };
            let name = arg(&e.effect.key());
            let potency = arg(&format!("potion.potency.{}", e.amplifier));
            // endsWithin(20)：看的是没打折的时长
            let time = (e.duration == -1 || e.duration > 20).then(|| duration_arg(e.duration, scale));
            match (e.amplifier > 0, time) {
                (false, None) => t.translatable(&e.effect.key(), color),
                (true, None) => t.translatable_with("potion.withAmplifier", vec![name, potency], color),
                (false, Some(d)) => t.translatable_with("potion.withDuration", vec![name, d], color),
                (true, Some(d)) => t.translatable_with("potion.withDuration", vec![HoverArg::With("potion.withAmplifier".into(), vec![name, potency]), d], color),
            }
        }
        if !self.has_effects() {
            t.translatable("effect.none", GRAY);
        }
        if modifiers.is_empty() {
            return;
        }
        t.literal("", GRAY);
        t.translatable("potion.whenDrank", PURPLE);
        for (attribute, amount, op) in modifiers {
            let (n, op) = match op {
                ModifierOperation::AddValue => (amount, 0),
                ModifierOperation::AddMultipliedBase => (amount * 100.0, 1),
                ModifierOperation::AddMultipliedTotal => (amount * 100.0, 2),
            };
            let (way, color) = match amount {
                a if a > 0.0 => ("plus", BLUE),
                a if a < 0.0 => ("take", RED),
                _ => continue,
            };
            let n = HoverArg::Key { before: number(n.abs()), key: String::new(), after: String::new() };
            t.translatable_with(&format!("attribute.modifier.{way}.{op}"), vec![n, arg(&format!("attribute.name.{attribute}"))], color);
        }
    }
}

fn arg(key: &str) -> crate::item_use::HoverArg {
    crate::item_use::HoverArg::Key { before: String::new(), key: key.to_string(), after: String::new() }
}

/// `MobEffectUtil.formatDuration`。
fn duration_arg(duration: i32, scale: f32) -> crate::item_use::HoverArg {
    if duration == -1 {
        return arg("effect.duration.infinite");
    }
    // StringUtil.formatTickDuration，每秒 20 刻
    let secs = (duration as f32 * scale).floor() as i32 / 20;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    let text = if h > 0 { format!("{h:02}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") };
    crate::item_use::HoverArg::Key { before: text, key: String::new(), after: String::new() }
}

/// `ItemAttributeModifiers.ATTRIBUTE_MODIFIER_FORMAT`：最多两位小数。
fn number(v: f64) -> String {
    let n = format!("{v:.2}");
    n.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// 效果带的属性修饰，提示文字用（`MobEffect.createModifiers`）：(属性翻译键的后半, 加多少, 怎么加)。
/// 引擎自带的效果把数值写在各自的公式里，这里照 26.3 `MobEffects` 列出来。
fn modifiers_of(e: Effect, amplifier: u8) -> Vec<(String, f64, ModifierOperation)> {
    use ModifierOperation::{AddMultipliedTotal as Total, AddValue as Add};
    let k = amplifier as f64 + 1.0;
    let one = |name: &str, amount: f64, op| vec![(name.to_string(), amount * k, op)];
    match e {
        // 原版的 0.2F、-0.15F、0.1F 是单精度
        Effect::Speed => one("movement_speed", 0.2f32 as f64, Total),
        Effect::Slowness => one("movement_speed", -0.15f32 as f64, Total),
        Effect::Haste => one("attack_speed", 0.1f32 as f64, Total),
        Effect::MiningFatigue => one("attack_speed", -0.1f32 as f64, Total),
        Effect::Strength => one("attack_damage", 3.0, Add),
        Effect::Weakness => one("attack_damage", -4.0, Add),
        Effect::JumpBoost => one("safe_fall_distance", 1.0, Add),
        Effect::Invisibility => one("waypoint_transmit_range", -1.0, Total),
        Effect::Absorption => one("max_absorption", 4.0, Add),
        Effect::Luck => one("luck", 1.0, Add),
        Effect::Unluck => one("luck", -1.0, Add),
        Effect::Mod(n) => effect::get(n).map_or(Vec::new(), |t| {
            let list = t.props.modifiers.iter().flatten();
            list.map(|m| (attribute_name(m.attribute), t.behaviour.modifier_amount(m.amount, amplifier), m.operation)).collect()
        }),
        _ => Vec::new(),
    }
}

fn attribute_name(a: Attribute) -> String {
    a.id().trim_start_matches("minecraft:").to_string()
}

/// `getColorOptional`：冒粒子的效果按等级加权，整数除。
pub fn color_of(effects: impl Iterator<Item = MobEffectInstance>) -> Option<u32> {
    let (mut sum, mut weight) = ([0u64; 3], 0u64);
    for e in effects.filter(|e| e.visible) {
        let (c, k) = (effect::color(e.effect).unwrap_or(0) as u64, e.amplifier as u64 + 1);
        for (i, s) in sum.iter_mut().enumerate() {
            *s += k * (c >> (16 - 8 * i) & 0xFF);
        }
        weight += k;
    }
    (weight > 0).then(|| sum.iter().fold(0, |c, s| c << 8 | (s / weight) as u32))
}

/// 这一叠的时长打几折；没写是 1。
pub fn duration_scale(s: &Stack) -> f32 {
    components::get(s, POTION_DURATION_SCALE).and_then(|t| t.as_f64()).map_or(1.0, |v| v as f32)
}

// ---------------- 效果的写法（MobEffectInstance.CODEC） ----------------

fn effect_named(id: &str) -> Option<Effect> {
    let short = id.strip_prefix("minecraft:").and_then(Effect::parse).filter(|e| e.key().starts_with("effect.minecraft."));
    short.or_else(|| Effect::parse(id))
}

fn read_effect(t: &Tag) -> Option<MobEffectInstance> {
    let c = t.as_compound()?;
    let num = |k: &str, or: i64| c.get(k).and_then(Tag::as_f64).map_or(or, |v| v as i64);
    let visible = num("show_particles", 1) != 0;
    // 128 往上的等级存成负的字节
    let e = MobEffectInstance::new(effect_named(&full_id(c.get("id")?.as_str()?))?, num("duration", 0) as i32, num("amplifier", 0) as u8);
    Some(e.visible(visible).show_icon(num("show_icon", visible as i64) != 0).ambient(num("ambient", 0) != 0))
}

fn write_effect(e: &MobEffectInstance) -> Tag {
    let name = e.effect.name();
    let id = if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") };
    let mut c = Compound::from([("id".to_string(), Tag::String(id))]);
    if e.amplifier != 0 {
        // UNSIGNED_BYTE
        c.insert("amplifier".into(), Tag::Byte(e.amplifier as i8));
    }
    if e.duration != 0 {
        c.insert("duration".into(), Tag::Int(e.duration));
    }
    if e.ambient {
        c.insert("ambient".into(), Tag::Byte(1));
    }
    if !e.visible {
        c.insert("show_particles".into(), Tag::Byte(0));
    }
    // 总是写（MobEffectInstance.Details.create）
    c.insert("show_icon".into(), Tag::Byte(e.show_icon as i8));
    Tag::Compound(c)
}

/// 命令里写的药水内容统一成一种写法（design.md D2）。没有登记过药水时照原样收下。
pub(crate) fn check(v: Tag) -> Result<Tag, String> {
    if !any() {
        return Ok(v);
    }
    let potion = |t: &Tag| {
        let id = full_id(t.as_str().ok_or_else(|| format!("Not a string: {t}"))?);
        if Potion::parse(&id).is_some() { Ok(Tag::String(id)) } else { Err(format!("Failed to get element {id}")) }
    };
    let Some(c) = v.as_compound() else {
        return Ok(Tag::Compound(Compound::from([("potion".to_string(), potion(&v)?)])));
    };
    let mut out = Compound::new();
    if let Some(p) = c.get("potion") {
        out.insert("potion".into(), potion(p)?);
    }
    if let Some(n) = c.get("custom_color") {
        out.insert("custom_color".into(), Tag::Int(n.as_f64().ok_or_else(|| format!("Not a number: {n}"))? as i64 as i32));
    }
    match c.get("custom_effects") {
        None => {}
        Some(Tag::List(l)) => {
            let list = l.iter().map(check_effect).collect::<Result<Vec<_>, _>>()?;
            if !list.is_empty() {
                out.insert("custom_effects".into(), Tag::List(list));
            }
        }
        Some(t) => return Err(format!("Not a list: {t}")),
    }
    if let Some(n) = c.get("custom_name") {
        out.insert("custom_name".into(), Tag::String(n.as_str().ok_or_else(|| format!("Not a string: {n}"))?.to_string()));
    }
    Ok(Tag::Compound(out))
}

fn check_effect(t: &Tag) -> Result<Tag, String> {
    let c = t.as_compound().ok_or_else(|| format!("Not a map: {t}"))?;
    let id = full_id(c.get("id").and_then(Tag::as_str).ok_or_else(|| "No key id".to_string())?);
    let mut out = Compound::from([("id".to_string(), Tag::String(id.clone()))]);
    for (k, own) in [("amplifier", 0), ("duration", 0), ("ambient", 0), ("show_particles", 1)] {
        let Some(n) = c.get(k) else { continue };
        let n = n.as_f64().ok_or_else(|| format!("Not a number: {n}"))? as i64;
        // -128～-1 是存成字节的 128～255
        if k == "amplifier" && !(-128..=255).contains(&n) {
            return Err(format!("Value must be within range [0;255]: {n}"));
        }
        if n != own {
            let v = match k {
                "duration" => Tag::Int(n as i32),
                "amplifier" => Tag::Byte(n as u8 as i8),
                _ => Tag::Byte((n != 0) as i8),
            };
            out.insert(k.into(), v);
        }
    }
    let shown = !matches!(out.get("show_particles"), Some(Tag::Byte(0)));
    let icon = match c.get("show_icon") {
        Some(n) => n.as_f64().ok_or_else(|| format!("Not a number: {n}"))? != 0.0,
        None => shown,
    };
    out.insert("show_icon".into(), Tag::Byte(icon as i8));
    // 引擎还没有的原版效果原样留着，喝了不起作用
    if effect_named(&id).is_none() && !ids::vanilla(ids::Registry::Effect, &id) {
        return Err(format!("Failed to get element {id}"));
    }
    Ok(Tag::Compound(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::snbt;

    fn fx(e: Effect, duration: i32, amplifier: u8) -> MobEffectInstance {
        MobEffectInstance::new(e, duration, amplifier)
    }

    fn with(custom_effects: Vec<MobEffectInstance>) -> PotionContents {
        PotionContents { custom_effects, ..PotionContents::default() }
    }

    fn tag(s: &str) -> Tag {
        snbt::parse(s).unwrap_or_else(|e| panic!("{s} 应读得懂：{e:?}"))
    }

    /// 缓慢 0x8BAFE0 占 4 份、抗性提升 0x9146F0 占 3 份，每个分量整数除以 7。
    #[test]
    fn color_is_weighted_by_level() {
        let c = with(vec![fx(Effect::Slowness, 400, 3), fx(Effect::Resistance, 400, 2)]);
        assert_eq!(c.color(), 0x8D_82E6);
        assert_eq!(with(vec![fx(Effect::Speed, 1, 0)]).color(), 3402751);
    }

    #[test]
    fn color_without_visible_effects() {
        assert_eq!(PotionContents::default().color(), BASE_POTION_COLOR);
        assert_eq!(with(vec![fx(Effect::Speed, 1, 0).visible(false)]).color(), BASE_POTION_COLOR, "不冒粒子的不算");
        let c = PotionContents { custom_color: Some(0x12_3456), ..with(vec![fx(Effect::Speed, 1, 0)]) };
        assert_eq!(c.color(), 0x12_3456, "写了颜色的用写的");
    }

    #[test]
    fn contents_survive_write_and_read() {
        let c = PotionContents {
            custom_color: Some(0xFF_00FF),
            custom_name: Some("swiftness".into()),
            ..with(vec![fx(Effect::Speed, 100, 200), fx(Effect::Poison, 7, 0).visible(false).show_icon(true)])
        };
        assert_eq!(PotionContents::read(&c.write()), c);
        assert_eq!(PotionContents::default().write(), Tag::compound());
    }

    /// 存档里什么都可能有：读不懂的部分当没有，不崩。
    #[test]
    fn broken_contents_are_ignored() {
        for s in ["3", "{potion:3}", "{custom_effects:3}", "{custom_effects:[3,{},{id:4},{id:\"no_such\"}]}", "{custom_color:\"red\"}", "\"no such:potion\""] {
            assert_eq!(PotionContents::read(&tag(s)), PotionContents::default(), "{s}");
        }
    }

    /// `withScaledDuration`：向下取整，最少 1 刻；只有 0 和无限的（-1）不变。
    #[test]
    fn scaled_durations() {
        let c = with([900, 1, 0, -1, -5].map(|d| fx(Effect::Speed, d, 0)).into());
        assert_eq!(c.scaled_effects(0.125).map(|e| e.duration).collect::<Vec<_>>(), [112, 1, 0, -1, 1]);
    }

    #[test]
    fn names() {
        assert_eq!(PotionContents::default().name_key("a."), "a.empty");
        assert_eq!(PotionContents { custom_name: Some("x".into()), ..PotionContents::default() }.name_key("a."), "a.x");
    }

    #[test]
    fn numbers_have_at_most_two_decimals() {
        assert_eq!([4.0, 0.2f32 as f64 * 200.0, 2.5, 15.000_000_6].map(number), ["4", "40", "2.5", "15"]);
    }
}
