//! 一叠物品，以及往一排格子里放 / 取的通用规则（箱子、漏斗、物品栏共用）。

use crate::components::Comps;
use crate::shared::{Kind, Shared, Table};
use crate::tech::{ItemData, TechRef};
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use world::BlockId;
use world::blocks::reg;

/// 编号：方块物品 = 那个方块的默认状态；其余从 blocks::ITEM_BASE 起。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Stack {
    pub id: BlockId,
    pub count: u8,
    /// 已经用掉的耐久。
    pub damage: u16,
    /// 看是什么东西：已填地图 = 哪张地图（Level::maps 的编号），背包 = 哪个背包，也有拿它当开关的。0 = 没有。
    pub tag: u32,
    /// 名字、组件这些，没有的不占内存。
    pub data: Data,
}

/// 物品带的数据（openspec 变更 item-data-ownership，design.md D1）：默认是没有。内容相同的只存一份，最后一个不用了就释放。
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Data(Option<Shared<Parts>>);

/// 每样各自共享，所以比指针就是比内容，改一样不抄别的。
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Parts {
    title: Name,
    /// 和默认不一样的组件（openspec 变更 commands-items design.md D1）。
    comps: Comps,
    firework: FireworkRef,
    tech: TechRef,
    contents: Contents,
}

impl Kind for Parts {
    fn table() -> &'static Table<Self> {
        static T: Table<Parts> = Table::new();
        &T
    }

    fn same(&self, o: &Self) -> bool {
        self == o
    }

    fn feed(&self, h: &mut impl Hasher) {
        self.hash(h);
    }
}

impl Data {
    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }

    fn of(p: Parts) -> Self {
        Self((p != Parts::default()).then(|| Shared::new(p)))
    }

    fn parts(&self) -> &Parts {
        static NONE: Parts = Parts { title: Name(None), comps: Comps::NONE, firework: FireworkRef(None), tech: TechRef::NONE, contents: Contents(None) };
        self.0.as_deref().unwrap_or(&NONE)
    }
}

impl std::fmt::Debug for Data {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(p) => (**p).fmt(f),
            None => f.write_str("-"),
        }
    }
}

/// 活着的数据各有几条。测试查有没有漏掉没释放的用；别的线程也在造的时候数不准。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Live {
    /// 物品带的，几样合起来算一条。
    pub data: usize,
    pub names: usize,
    pub patches: usize,
    pub fireworks: usize,
    pub tech: usize,
    pub contents: usize,
}

pub fn live_data() -> Live {
    Live {
        data: Parts::table().live(),
        names: Text::table().live(),
        patches: crate::components::live(),
        fireworks: Firework::table().live(),
        tech: ItemData::table().live(),
        contents: Inside::table().live(),
    }
}

/// 一件物品里最多几格（`ItemContainerContents.MAX_SIZE`）。
pub const MAX_CONTENTS: usize = 256;

/// 物品里装着的东西（潜影盒、木箱、工具箱……），照原版 `ItemContainerContents`：后面空着的格子不留，全空就是没有。
#[derive(Clone, Default, PartialEq, Eq, Hash)]
struct Contents(Option<Shared<Inside>>);

struct Inside(Vec<Slot>);

impl Kind for Inside {
    fn table() -> &'static Table<Self> {
        static T: Table<Inside> = Table::new();
        &T
    }

    // 里面的物品带的数据比指针、散列用记着的数，套多少层都不往下走
    fn same(&self, o: &Self) -> bool {
        self.0 == o.0
    }

    fn feed(&self, h: &mut impl Hasher) {
        self.0.hash(h);
    }
}

/// 一层一层自己丢的话，套得深会用光栈：里面的先排队，由最外面那次挨个丢。
impl Drop for Inside {
    fn drop(&mut self) {
        thread_local!(static QUEUE: RefCell<Option<Vec<Slot>>> = const { RefCell::new(None) });
        let mut items = std::mem::take(&mut self.0);
        let first = QUEUE.try_with(|q| match &mut *q.borrow_mut() {
            Some(l) => {
                l.append(&mut items);
                false
            }
            none => {
                *none = Some(std::mem::take(&mut items));
                true
            }
        });
        // 线程正在退出、队列已经没了的，`items` 照常在这里丢
        if !matches!(first, Ok(true)) {
            return;
        }
        // 丢的时候会再进来往队列里加，不能还借着
        while let Some(s) = QUEUE.with(|q| q.borrow_mut().as_mut().and_then(Vec::pop)) {
            drop(s);
        }
        QUEUE.with(|q| *q.borrow_mut() = None);
    }
}

impl Contents {
    fn new(mut items: Vec<Slot>) -> Self {
        items.truncate(items.iter().rposition(|s| s.is_some()).map_or(0, |i| i + 1));
        // ItemContainerContents 构造时也检查。网络和存档在读入时先处理超限输入。
        assert!(items.len() <= MAX_CONTENTS, "{} 格装不进一件物品", items.len());
        items.shrink_to_fit();
        Self((!items.is_empty()).then(|| Shared::new(Inside(items))))
    }

    fn slots(&self) -> &[Slot] {
        self.0.as_ref().map_or(&[], |i| &i.0)
    }
}

impl std::fmt::Debug for Contents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.slots().fmt(f)
    }
}

/// 铁砧起的名字；默认是没起名。
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Name(Option<Shared<Text>>);

struct Text(Box<str>);

impl Kind for Text {
    fn table() -> &'static Table<Self> {
        static T: Table<Text> = Table::new();
        &T
    }

    fn same(&self, o: &Self) -> bool {
        self.0 == o.0
    }

    fn feed(&self, h: &mut impl Hasher) {
        self.0.hash(h);
    }
}

impl Name {
    /// 空的就是没起名。
    pub fn new(s: &str) -> Self {
        Self((!s.is_empty()).then(|| Shared::new(Text(s.into()))))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_ref().map_or("", |t| &t.0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }
}

impl std::fmt::Debug for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_str().fmt(f)
    }
}

/// 有没有物品（或者别的什么）正拿着这个名字。测试用。
pub fn is_title_registered(s: &str) -> bool {
    Text::table().any(|t| *t.0 == *s)
}

/// 烟花的一次爆炸（FireworkExplosion）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Burst {
    /// 0 小球 1 大球 2 星形 3 苦力怕脸 4 喷发。
    pub shape: u8,
    /// 0xRRGGBB。
    pub colors: Vec<u32>,
    pub fade: Vec<u32>,
    pub trail: bool,
    pub twinkle: bool,
}

/// 烟花火箭（火药几份、装了几颗星）；烟火之星用第一颗。
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Firework {
    pub flight: u8,
    pub bursts: Vec<Burst>,
}

static PLAIN_ROCKET: Firework = Firework { flight: 1, bursts: Vec::new() };

impl Kind for Firework {
    fn table() -> &'static Table<Self> {
        static T: Table<Firework> = Table::new();
        &T
    }

    fn same(&self, o: &Self) -> bool {
        self == o
    }

    fn feed(&self, h: &mut impl Hasher) {
        self.hash(h);
    }
}

/// 共用的一份烟花配方；默认是最普通的（一份火药、没有星）。
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct FireworkRef(Option<Shared<Firework>>);

impl FireworkRef {
    pub fn new(f: &Firework) -> Self {
        Self((*f != PLAIN_ROCKET).then(|| Shared::new(f.clone())))
    }

    pub fn get(&self) -> &Firework {
        self.0.as_deref().unwrap_or(&PLAIN_ROCKET)
    }

    /// 最普通的。
    pub fn is_plain(&self) -> bool {
        self.0.is_none()
    }
}

impl std::fmt::Debug for FireworkRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.get().fmt(f)
    }
}

/// 同 [`is_title_registered`]，查烟花。
pub fn is_firework_registered(f: &Firework) -> bool {
    Firework::table().any(|x| x == f)
}

/// 染料在烟花里的颜色（DyeColor.getFireworkColor）。
pub fn firework_dye(name: &str) -> Option<u32> {
    Some(match name.strip_suffix("_dye")? {
        "white" => 0xF0F0F0,
        "orange" => 0xEB8844,
        "magenta" => 0xC354CD,
        "light_blue" => 0x6689D3,
        "yellow" => 0xDECF2A,
        "lime" => 0x41CD34,
        "pink" => 0xD88198,
        "gray" => 0x434343,
        "light_gray" => 0xABABAB,
        "cyan" => 0x287697,
        "purple" => 0x7B2FBE,
        "blue" => 0x253192,
        "brown" => 0x51301A,
        "green" => 0x3B511A,
        "red" => 0xB3312C,
        "black" => 0x1E1B1B,
        _ => return None,
    })
}

pub type Slot = Option<Stack>;

pub fn max_stack(id: BlockId) -> u8 {
    reg().item_of(id).map_or(64, |i| i.max_stack)
}

/// 农夫琐事2 的水瓶：没装原版扩展模组（没有药水）时代替原版的水瓶。用 [`water_bottle`]、[`is_water_bottle`]，不直接比名字。
pub const WATER_BOTTLE: &str = "farmers_dislikes:water_bottle";

/// 一瓶水：有药水时是原版的水瓶（装着 `minecraft:water` 的 `potion`），没有时是农夫琐事2 的；都没有是空。
pub fn water_bottle() -> Slot {
    use crate::alchemy::Potion;
    match (Potion::parse("minecraft:water"), reg().item("potion")) {
        (Some(water), Some(item)) => Some(water.stack(item, 1)),
        _ => Stack::named(WATER_BOTTLE, 1),
    }
}

/// 这一叠是不是水瓶，两种都认。
pub fn is_water_bottle(s: &Stack) -> bool {
    let vanilla = || crate::alchemy::PotionContents::of(s).is_some_and(|c| c.is("minecraft:water"));
    s.name() == WATER_BOTTLE || s.name() == "potion" && vanilla()
}

pub fn name(id: BlockId) -> &'static str {
    reg().item_of(id).map_or("", |i| i.name)
}

impl Stack {
    pub fn new(id: BlockId, count: u8) -> Self {
        Self { id, count, damage: 0, tag: 0, data: Data::default() }
    }

    /// 改带的数据，几样一起改只去重一次。
    fn edit(&mut self, f: impl FnOnce(&mut Parts)) {
        let mut p = self.data.parts().clone();
        f(&mut p);
        self.data = Data::of(p);
    }

    /// 铁砧起的名字。
    pub fn title(&self) -> &Name {
        &self.data.parts().title
    }

    pub fn set_title(&mut self, t: Name) {
        self.edit(|p| p.title = t);
    }

    pub fn with_title(mut self, t: Name) -> Self {
        self.set_title(t);
        self
    }

    /// 和默认不一样的组件。
    pub fn comps(&self) -> &Comps {
        &self.data.parts().comps
    }

    pub fn set_comps(&mut self, c: Comps) {
        self.edit(|p| p.comps = c);
    }

    pub fn with_comps(mut self, c: Comps) -> Self {
        self.set_comps(c);
        self
    }

    /// 烟花、烟火之星的配方；没写的是最普通的。
    pub fn firework(&self) -> &Firework {
        self.data.parts().firework.get()
    }

    /// 同 [`Self::firework`]，要留着的（飞着的火箭、效果）用这个。
    pub fn firework_ref(&self) -> &FireworkRef {
        &self.data.parts().firework
    }

    /// 换一份配方，别的不变。
    pub fn with_firework(mut self, f: &Firework) -> Self {
        self.edit(|p| p.firework = FireworkRef::new(f));
        self
    }

    /// 科技物品带的数据。
    pub fn tech(&self) -> Option<&ItemData> {
        self.data.parts().tech.get()
    }

    /// 换一份科技数据，别的不变。
    pub fn with_tech(mut self, d: ItemData) -> Self {
        self.edit(|p| p.tech = TechRef::new(d));
        self
    }

    /// 去掉科技数据，别的不变。
    pub fn without_tech(mut self) -> Self {
        self.edit(|p| p.tech = TechRef::default());
        self
    }

    /// 里面装着的东西，后面空着的格子不在里面；没装东西是空的。
    pub fn contents(&self) -> &[Slot] {
        self.data.parts().contents.slots()
    }

    /// 照 ItemContainerContents.copyInto，取前 `n` 格，不够补空格。
    pub fn contents_sized(&self, n: usize) -> Vec<Slot> {
        let mut v = self.contents()[..n.min(self.contents().len())].to_vec();
        v.resize(n, None);
        v
    }

    /// 换掉里面装着的，都是空的就是没装东西。
    pub fn set_contents(&mut self, items: Vec<Slot>) {
        self.edit(|p| p.contents = Contents::new(items));
    }

    pub fn with_contents(mut self, items: Vec<Slot>) -> Self {
        self.set_contents(items);
        self
    }

    /// 换成和 `o` 装着的同一份，不用抄。
    pub fn share_contents(&mut self, o: &Stack) {
        let c = o.data.parts().contents.clone();
        self.edit(|p| p.contents = c);
    }

    /// 同一份内容的标记：同一时刻内容一样的这个数一样。写存档、发消息时一份只写一次用。
    pub fn contents_id(&self) -> usize {
        self.contents().as_ptr() as usize
    }

    /// 按物品名字造一叠；没有这个物品返回 None。
    pub fn named(name: &str, count: u8) -> Slot {
        reg().item(name).map(|id| Self::new(id, count))
    }

    /// 同一种东西，换个数量；0 个就是空格子。
    pub fn with(&self, count: u8) -> Slot {
        (count > 0).then(|| Self { count, ..self.clone() })
    }

    /// 能不能叠在一起。
    pub fn same(&self, o: &Stack) -> bool {
        self.id == o.id && self.damage == o.damage && self.tag == o.tag && self.data == o.data
    }

    /// 数值、烟花配方、科技数据、装着的东西都一样，不看名字和组件（有的过滤只比这几样）。
    pub fn same_content(&self, o: &Stack) -> bool {
        let (a, b) = (self.data.parts(), o.data.parts());
        self.tag == o.tag && a.firework == b.firework && a.tech == b.tech && a.contents == b.contents
    }

    /// 没有数值、烟花配方、科技数据，没装东西；名字和组件不看。
    pub fn no_content(&self) -> bool {
        let p = self.data.parts();
        self.tag == 0 && p.firework.is_plain() && p.tech == TechRef::NONE && p.contents.0.is_none()
    }

    pub fn name(&self) -> &'static str {
        name(self.id)
    }

    pub fn max(&self) -> u8 {
        crate::components::max_stack(self.comps()).unwrap_or_else(|| max_stack(self.id))
    }

    /// 耐久，0 = 用不坏。
    pub fn durability(&self) -> u16 {
        crate::components::durability(self.comps(), reg().item_of(self.id).map_or(0, |i| i.durability))
    }

    /// 掉过耐久（`ItemStack.isDamaged`）：没有耐久的物品不算，有的模组拿 `damage` 记别的东西（酒的等级）。
    pub fn damaged(&self) -> bool {
        self.damage > 0 && self.durability() > 0
    }

    /// 鞘翅坏了：不消失，但飞不起来，要拿皮革修。
    pub fn broken(&self) -> bool {
        self.damage > 0 && self.damage + 1 >= self.durability() && self.name() == "elytra"
    }

    /// 用掉 n 点耐久；用坏了返回 None。没有耐久的物品原样返回。
    pub fn wear(self, n: u16) -> Slot {
        let max = self.durability();
        if max == 0 {
            return Some(self);
        }
        // 组件写的耐久可以到 65535
        let damage = self.damage.saturating_add(n);
        if self.name() == "elytra" {
            return Some(Self { damage: damage.min(max - 1), ..self });
        }
        (damage < max).then_some(Self { damage, ..self })
    }
}

/// 放进一格，返回放不下的数量。
pub fn put(slot: &mut Slot, s: Stack) -> u8 {
    let have = match slot {
        Some(d) if !d.same(&s) => return s.count,
        Some(d) => d.count,
        None => 0,
    };
    let n = s.max().saturating_sub(have).min(s.count);
    if n > 0 {
        *slot = s.with(have + n);
    }
    s.count - n
}

/// 放进一排格子：先叠到同类上，再找空格。返回剩下的数量。
pub fn insert(slots: &mut [Slot], mut s: Stack) -> u8 {
    for empty in [false, true] {
        for d in slots.iter_mut() {
            if s.count > 0 && d.is_none() == empty {
                s.count = put(d, s.clone());
            }
        }
    }
    s.count
}

/// 从一格拿走最多 n 个。
pub fn take(slot: &mut Slot, n: u8) -> Slot {
    let s = slot.clone()?;
    let k = n.min(s.count);
    *slot = s.with(s.count - k);
    s.with(k)
}

/// 模组物品自己带的（`ItemProps::attributes`）。模组的名字都带命名空间，别的不用查。
pub fn own_weapon(name: &str) -> Option<(f32, f32)> {
    if !name.contains(':') {
        return None;
    }
    reg().item(name).and_then(|id| reg().item_of(id)).and_then(|i| i.weapon)
}

/// 打中一个活的掉几点耐久（`Weapon.itemDamagePerAttack`）。没有 `weapon` 组件的不掉。
pub fn damage_per_attack(s: &Stack) -> u16 {
    component_wear(s, "minecraft:weapon", "item_damage_per_attack", |i| match i.name {
        // 沉浸工程的 `IETools`
        "sword_steel" => 1,
        "axe_steel" | "pickaxe_steel" | "shovel_steel" | "hoe_steel" => 2,
        _ => i.damage_per_attack,
    })
}

/// 挖掉方块 `id` 掉几点耐久（`Item.mineBlock`、`Tool.damagePerBlock`）。没有 `tool` 组件的（弓、盔甲、鞘翅……）不掉。
pub fn damage_per_block(s: &Stack, id: BlockId) -> u16 {
    let block = reg().block(id);
    match s.name() {
        // `WirecutterItem.mineBlock`：什么方块都是 1
        "wirecutter" => return 1,
        // `ShearsItem.mineBlock`：不看硬度，只有 `BlockTags.FIRE` 不算
        "shears" if matches!(block.name, "fire" | "soul_fire") => return 0,
        "shears" => {}
        _ if block.hardness == 0.0 => return 0,
        _ => {}
    }
    component_wear(s, "minecraft:tool", "damage_per_block", |i| match i.name {
        "sword_steel" => 2,
        "axe_steel" | "pickaxe_steel" | "shovel_steel" | "hoe_steel" => 1,
        _ => i.damage_per_block,
    })
}

/// 有这个组件就照它，没写数的是 1；补丁里去掉了的是 0。原版物品的默认组件是导出的，别的物品照 `own`。
fn component_wear(s: &Stack, component: &str, field: &str, own: fn(&world::blocks::Item) -> u8) -> u16 {
    let patched = crate::components::patch(s.comps()).get(component);
    match crate::components::get(s, component) {
        Some(v) => v.as_compound().and_then(|c| c.get(field)).map_or(1, |n| n.as_i64().clamp(0, u16::MAX as i64) as u16),
        None if patched.is_some() => 0,
        None => reg().item_of(s.id).map_or(0, |i| own(i) as u16),
    }
}

/// 武器打一下多疼、每秒能打几下（Item 属性；空手 1、4）。
pub fn weapon(name: &str) -> (f32, f32) {
    weapon_of(name).unwrap_or((1.0, 4.0))
}

/// 同 [`weapon`]，不是工具、武器的是 None。钻石锄、下界合金锄的数值和空手一样，但是打了会磨损。
pub fn weapon_of(name: &str) -> Option<(f32, f32)> {
    if let Some(w) = own_weapon(name) {
        return Some(w);
    }
    let (mat, tool) = name.rsplit_once('_')?;
    let k = match mat {
        "wooden" | "golden" => 0,
        "stone" | "copper" => 1,
        "iron" => 2,
        "diamond" => 3,
        "netherite" => 4,
        _ => return None,
    };
    let f = k as f32;
    Some(match tool {
        "sword" => (4.0 + f, 1.6),
        "axe" => ([7.0, 9.0, 9.0, 9.0, 10.0][k], match mat {
            "wooden" | "stone" | "copper" => 0.8,
            "iron" => 0.9,
            _ => 1.0,
        }),
        "pickaxe" => (2.0 + f, 1.2),
        "shovel" => (2.5 + f, 1.0),
        // Items.java：钻石、下界合金都是 4
        "hoe" => (1.0, (1.0 + f).min(4.0)),
        _ => return None,
    })
}

/// DyeColor.getTextureDiffuseColor。
pub fn dye_color(name: &str) -> Option<u32> {
    Some(match name.strip_suffix("_dye")? {
        "white" => 0xF9FFFE,
        "orange" => 0xF9801D,
        "magenta" => 0xC74EBD,
        "light_blue" => 0x3AB3DA,
        "yellow" => 0xFED83D,
        "lime" => 0x80C71F,
        "pink" => 0xF38BAA,
        "gray" => 0x474F52,
        "light_gray" => 0x9D9D97,
        "cyan" => 0x169C9C,
        "purple" => 0x8932B8,
        "blue" => 0x3C44AA,
        "brown" => 0x835432,
        "green" => 0x5E7C16,
        "red" => 0xB02E26,
        "black" => 0x1D1D21,
        _ => return None,
    })
}

/// 物品是哪个模组的（按模组分类、过滤用）：完整 id 的命名空间。
pub fn origin(id: BlockId) -> &'static str {
    world::blocks::reg().item_ident(id).map_or(world::id::MINECRAFT, |i| i.namespace())
}

/// 物品带的标签（rules 里的物品标签）。
pub fn item_tags(id: BlockId) -> Vec<&'static str> {
    crate::rules::rules().tags().filter(|(_, v)| v.contains(&id)).map(|(k, _)| k).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 原版和引擎自己的物品里，有耐久的各掉几点（打一下，挖一块）：`ToolMaterial.applyToolProperties`、
    /// `applySwordProperties`、`ShearsItem.createToolProperties`，沉浸工程的 `IETools`、`WirecutterItem.mineBlock`。
    #[test]
    fn wear_by_item() {
        let mut worn = 0;
        for i in reg().items.iter().filter(|i| i.durability > 0 && !i.name.contains(':')) {
            let s = Stack::new(i.id, 1);
            let want = match i.name {
                n if n.ends_with("_sword") || n == "sword_steel" => (1, 2),
                n if ["_axe", "_pickaxe", "_shovel", "_hoe"].iter().any(|t| n.ends_with(t)) => (2, 1),
                "axe_steel" | "pickaxe_steel" | "shovel_steel" | "hoe_steel" => (2, 1),
                "shears" | "wirecutter" => (0, 1),
                "trident" | "mace" => (1, 2),
                // 打火石、鞘翅、弓、盔甲、锤子、锯片……：没有这两个组件
                _ => (0, 0),
            };
            worn += (want != (0, 0)) as usize;
            assert_eq!((damage_per_attack(&s), damage_per_block(&s, world::STONE)), want, "{}", i.name);
        }
        assert!(worn >= 35, "前提：工具都在，有 {worn} 件");
    }

    /// 挖硬度是 0 的（`Item.mineBlock`）只有剪刀、剪线钳掉；剪刀灭火不掉（`ShearsItem.mineBlock`）。
    #[test]
    fn wear_by_block() {
        for (name, want) in [("iron_sword", [2, 0, 0]), ("iron_pickaxe", [1, 0, 0]), ("shears", [1, 1, 0]), ("wirecutter", [1, 1, 1])] {
            let s = Stack::named(name, 1).unwrap();
            assert_eq!(["stone", "short_grass", "fire"].map(|b| damage_per_block(&s, world::id_of(b).unwrap())), want, "{name}");
        }
    }

    /// 命令写的 `weapon`、`tool` 组件盖过物品自己的。
    #[test]
    fn wear_by_component() {
        let of = |name: &str, comps: &str| {
            let s = Stack::named(name, 1).unwrap().with_comps(crate::components::load(comps));
            (damage_per_attack(&s), damage_per_block(&s, world::STONE))
        };
        assert_eq!(of("iron_sword", ""), (1, 2));
        assert_eq!(of("iron_sword", r#"{"minecraft:weapon":{item_damage_per_attack:7},"minecraft:tool":{rules:[],damage_per_block:0}}"#), (7, 0));
        assert_eq!(of("iron_pickaxe", r#"{"!minecraft:weapon":{},"!minecraft:tool":{}}"#), (0, 0));
        // 没写数的是 1
        assert_eq!(of("elytra", r#"{"minecraft:weapon":{},"minecraft:tool":{rules:[]}}"#), (1, 1));
    }
}

#[cfg(test)]
mod contents_limit_regression {
    use super::Stack;

    #[test]
    fn with_contents_keeps_slot_256_and_trims_empty_tail() {
        let mut expected = vec![None; 256];
        expected[0] = Some(Stack::new(world::STONE, 1));
        expected[255] = Some(Stack::new(world::STONE, 2));

        // 原版 fromItems 按最后一个非空格确定长度，再检查容量。
        for input_len in [256, 300] {
            let mut slots = expected.clone();
            slots.resize(input_len, None);
            let stack = Stack::new(world::STONE, 1).with_contents(slots);
            assert_eq!(stack.contents(), expected.as_slice(), "输入有 {input_len} 格");
        }
    }

    #[test]
    #[should_panic]
    fn with_contents_rejects_occupied_slot_257() {
        // 发布构建也必须守住容量上限，否则发包与存档不能保留这格。
        let mut slots = vec![None; 257];
        slots[256] = Some(Stack::new(world::STONE, 1));
        Stack::new(world::STONE, 1).with_contents(slots);
    }
}
