//! 酿造台（openspec 变更 vanilla-extra-brewing，design.md D1、D2、D4、D5）。
//!
//! 照抄原版 26.3 net/minecraft/world/level/block/entity/BrewingStandBlockEntity.java、
//! world/inventory/BrewingStandMenu.java、world/item/crafting/{BrewingRecipe,PotionIngredient}.java
//! 改动：配方按材料分好组再查；燃料组件 `brewing_fuel` 只认烈焰粉（debt.md）。

use modapi::components::{Compound, Tag as Nbt};
use modapi::dir::{DOWN, UP};
use modapi::serde_json::Value;
use modapi::{
    BlockCtx, BlockEntity, BlockEntityData, BlockEntityType, BlockId, BlockKey, HandlerView, IVec3, ItemHandler, MenuKey, MenuSlot, MenuType, MoveTo, Potion, PotionContents, Recipe, RecipeCx, RecipeType,
    Registrar, Slot, Stack, Tag, UPDATE_CLIENTS, item_tag, reg, rules,
};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// 材料格、燃料格；0 到 2 是瓶子。
pub const INGREDIENT: usize = 3;
pub const FUEL: usize = 4;
/// `BrewingFuel` 的次数（`ContextIntProviders.BREWING_DEFAULT_USES`）和一次的刻数。
const FUEL_USES: i32 = 20;
const BREW_TICKS: f32 = 400.0;

// ---------------- 配方 ----------------

/// `BrewingRecipe`。
pub struct Brewing {
    inputs: Vec<BlockId>,
    /// 空的 = 不看药水。
    potions: Vec<Potion>,
    reagents: Vec<BlockId>,
    output: Stack,
}

/// 瓶子里是哪种药水。要查表，一个瓶子只查一次。
fn potion_in(bottle: &Stack) -> Option<Potion> {
    PotionContents::of(bottle)?.potion
}

impl Brewing {
    fn takes(&self, bottle: &Stack, potion: Option<Potion>) -> bool {
        self.inputs.contains(&bottle.id) && (self.potions.is_empty() || potion.is_some_and(|p| self.potions.contains(&p)))
    }
}

impl Recipe for Brewing {
    /// 两格：瓶子、材料。
    fn matches(&self, input: &[Slot]) -> bool {
        matches!(input, [Some(bottle), Some(reagent)] if self.takes(bottle, potion_in(bottle)) && self.reagents.contains(&reagent.id))
    }

    fn assemble(&self, _: &[Slot]) -> Slot {
        Some(self.output.clone())
    }
}

static BREWING: OnceLock<RecipeType<Brewing>> = OnceLock::new();

fn potion(v: &Value) -> Result<Potion, String> {
    let id = v.as_str().ok_or_else(|| format!("药水写成了 {v}"))?;
    let full = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
    Potion::parse(&full).ok_or_else(|| format!("没有药水 {id}"))
}

/// `PotionIngredient`：物品，另外可以限定是哪几种药水。
fn ingredient(v: &Value, cx: &RecipeCx) -> Result<(Vec<BlockId>, Vec<Potion>), String> {
    let items = cx.ingredient(&v["item"])?.iter().copied().collect();
    if v.get("potion_contents").is_some_and(|c| c.get("effects").is_some()) {
        return Err("材料限定了药水的效果，还不支持".into());
    }
    let potions = match v.get("potion_contents").and_then(|c| c.get("potions")) {
        None => Vec::new(),
        Some(Value::Array(l)) => l.iter().map(potion).collect::<Result<_, _>>()?,
        Some(p) => vec![potion(p)?],
    };
    Ok((items, potions))
}

fn parse(v: &Value, cx: &RecipeCx) -> Result<Brewing, String> {
    let (inputs, potions) = ingredient(&v["input"], cx)?;
    let (reagents, limited) = ingredient(&v["reagent"], cx)?;
    if !limited.is_empty() {
        return Err("材料限定了药水，还不支持".into());
    }
    let out = &v["output"];
    let mut plain = out.clone();
    let comps = plain.as_object_mut().and_then(|o| o.remove("components"));
    let mut output = cx.result(&plain)?;
    if let Some(Value::Object(c)) = comps {
        for (key, value) in &c {
            if key != "minecraft:potion_contents" {
                return Err(format!("产出带组件 {key}，还不支持"));
            }
            if let Some(k) = value.as_object().and_then(|o| o.keys().find(|k| *k != "potion")) {
                return Err(format!("产出的药水写了 {k}，还不支持"));
            }
            let id = value.get("potion").unwrap_or(value);
            PotionContents::from(potion(id)?).put(&mut output);
        }
    }
    Ok(Brewing { inputs, potions, reagents, output })
}

/// 配方按材料分的组，和两个集合（`RecipePropertySet.BREWING_REAGENTS`、`BREWING_INPUTS`）。
#[derive(Default)]
struct Index {
    by_reagent: HashMap<BlockId, Vec<&'static Brewing>>,
    inputs: HashSet<BlockId>,
}

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut x = Index::default();
        let Some(&ty) = BREWING.get() else { return x };
        for h in rules().recipes(ty) {
            x.inputs.extend(&h.value.inputs);
            for &r in &h.value.reagents {
                x.by_reagent.entry(r).or_default().push(&h.value);
            }
        }
        x
    })
}

/// `RecipeManager.CachedCheck.getRecipeFor`。
fn brewed(bottle: &Stack, reagent: &Stack) -> Option<Stack> {
    let list = index().by_reagent.get(&reagent.id)?;
    let potion = potion_in(bottle);
    list.iter().find(|r| r.takes(bottle, potion)).map(|r| r.output.clone())
}

pub fn is_reagent(s: &Stack) -> bool {
    index().by_reagent.contains_key(&s.id)
}

/// `PotionIngredient.isPotionInput`。
pub fn is_potion_input(s: &Stack) -> bool {
    index().inputs.contains(&s.id) || item_tag(s, "minecraft:brewing_potion_inputs") || matches!(s.name(), "potion" | "splash_potion" | "lingering_potion" | "glass_bottle")
}

/// 带 `brewing_fuel` 组件的。
pub fn is_fuel(s: &Stack) -> bool {
    s.name() == "blaze_powder"
}

// ---------------- 方块实体 ----------------

/// `BrewingStandBlockEntity` 的字段。
#[derive(Clone, Debug, PartialEq)]
pub struct Stand {
    pub brew_time: i32,
    pub total_brew_time: i32,
    pub fuel: i32,
    pub total_fuel: i32,
    pub speed_multiplier: f32,
    /// 正在酿的是哪种材料；读档以后是 None，头一刻照材料格补上。
    ingredient: Option<BlockId>,
}

impl Default for Stand {
    fn default() -> Self {
        Self { brew_time: 0, total_brew_time: 0, fuel: 0, total_fuel: 0, speed_multiplier: 1.0, ingredient: None }
    }
}

impl Stand {
    /// `loadAdditional`；`get` 按键取一个数。
    fn read(&mut self, get: impl Fn(&str) -> Option<f64>) {
        let int = |k: &str, d: i32| get(k).map_or(d, |v| v as i32);
        *self = Self {
            brew_time: int("BrewTime", 0),
            total_brew_time: int("total_brew_time", 400),
            fuel: int("Fuel", 0),
            total_fuel: int("total_fuel", FUEL_USES),
            speed_multiplier: get("speed_multiplier").unwrap_or(1.0) as f32,
            ingredient: None,
        };
    }
}

fn save_nbt(e: &BlockEntity, out: &mut Compound) {
    let Some(s) = e.extra.get::<Stand>() else { return };
    for (k, v) in [("BrewTime", s.brew_time), ("total_brew_time", s.total_brew_time), ("Fuel", s.fuel), ("total_fuel", s.total_fuel)] {
        out.insert(k.into(), Nbt::Int(v));
    }
    out.insert("speed_multiplier".into(), Nbt::Float(s.speed_multiplier));
}

fn load_nbt(e: &mut BlockEntity, c: &Compound) {
    if let Some(s) = e.extra.get_mut::<Stand>() {
        s.read(|k| c.get(k).and_then(Nbt::as_f64));
    }
}

impl BlockEntityData for Stand {
    fn load_additional(&mut self, input: &Tag) {
        self.read(|k| input.get(k).and_then(Value::as_f64));
    }

    fn save_additional(&self, output: &mut Tag) {
        output.insert("BrewTime".into(), self.brew_time.into());
        output.insert("total_brew_time".into(), self.total_brew_time.into());
        output.insert("Fuel".into(), self.fuel.into());
        output.insert("total_fuel".into(), self.total_fuel.into());
        output.insert("speed_multiplier".into(), f64::from(self.speed_multiplier).into());
    }

    /// 原版没有 `getUpdateTag`：没人开着界面时什么数也不发。
    fn prepare_update(&mut self) {
        *self = Self::default();
    }
}

/// 用掉一个；有剩下的（龙息剩玻璃瓶）、格子空了就放进格子，没空就掉在旁边。
fn use_one(c: &mut BlockCtx, p: IVec3, s: Stack) -> Slot {
    let left = s.with(s.count - 1);
    let rest = rules().remainder(s.id);
    match (left, rest) {
        (None, rest) => rest,
        (left, None) => left,
        (left, Some(rest)) => {
            c.drop(p, rest);
            left
        }
    }
}

/// `serverTick`。
fn tick(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    c.edits().entity(p);
    let mut items: [Slot; 5] = std::array::from_fn(|i| c.items(p).get(i).cloned().flatten());
    let Some(mut stand) = c.data::<Stand>(p).cloned() else { return };
    let was = stand.clone();
    if stand.brew_time > 0 && stand.ingredient.is_none() {
        stand.ingredient = items[INGREDIENT].clone().map(|s| s.id);
    }
    if stand.fuel <= 0
        && let Some(fuel) = items[FUEL].clone().filter(is_fuel)
    {
        (stand.fuel, stand.total_fuel, stand.speed_multiplier) = (FUEL_USES, FUEL_USES, 1.0);
        items[FUEL] = use_one(c, p, fuel);
        c.set_item(p, FUEL, items[FUEL].clone());
    }
    let reagent = items[INGREDIENT].clone();
    let brewable = reagent.clone().is_some_and(|r| items[..3].iter().flatten().any(|b| brewed(b, &r).is_some()));
    if stand.brew_time > 0 {
        stand.brew_time -= 1;
        if stand.brew_time == 0 && brewable {
            finish(c, p, &mut items);
        } else if !brewable || reagent.map(|r| r.id) != stand.ingredient {
            stand.brew_time = 0;
        }
    } else if brewable && stand.fuel > 0 {
        let speed = if stand.speed_multiplier > 0.0 { stand.speed_multiplier } else { 1.0 };
        stand.fuel -= 1;
        stand.brew_time = (BREW_TICKS / speed).ceil() as i32;
        stand.total_brew_time = stand.brew_time;
        stand.ingredient = reagent.map(|r| r.id);
    }
    if stand != was
        && let Some(d) = c.data::<Stand>(p)
    {
        *d = stand;
    }
    let look = ["has_bottle_0", "has_bottle_1", "has_bottle_2"].iter().zip(&items).fold(id, |s, (k, b)| reg().with(s, k, if b.is_some() { "true" } else { "false" }));
    if look != id {
        c.set_block(p, look, UPDATE_CLIENTS);
    }
}

/// `doBrew`。
fn finish(c: &mut BlockCtx, p: IVec3, items: &mut [Slot; 5]) {
    let Some(reagent) = items[INGREDIENT].clone() else { return };
    for i in 0..3 {
        if let Some(out) = items[i].clone().and_then(|b| brewed(&b, &reagent)) {
            items[i] = Some(out);
            c.set_item(p, i, items[i].clone());
        }
    }
    items[INGREDIENT] = use_one(c, p, reagent);
    c.set_item(p, INGREDIENT, items[INGREDIENT].clone());
    c.edits().lv.level_event(1035, p, 0);
}

// ---------------- 漏斗 ----------------

/// 一个面看得到的格子（`getSlotsForFace`）。
struct Side(&'static [usize]);

impl Side {
    fn slot(&self, i: usize) -> Option<usize> {
        self.0.get(i).copied()
    }
}

impl ItemHandler for Side {
    fn size(&self, _: &HandlerView) -> usize {
        self.0.len()
    }

    fn get(&self, c: &HandlerView, i: usize) -> Slot {
        c.items().get(self.slot(i)?).cloned().flatten()
    }

    /// `canPlaceItem`。
    fn is_valid(&self, c: &HandlerView, i: usize, s: &Stack) -> bool {
        match self.slot(i) {
            Some(FUEL) => is_fuel(s),
            Some(INGREDIENT) => is_reagent(s),
            Some(_) => is_potion_input(s) && self.get(c, i).is_none(),
            None => false,
        }
    }

    fn insert(&self, c: &mut modapi::HandlerCtx, i: usize, s: &Stack, amount: u32) -> u32 {
        let v = c.view();
        let Some(slot) = self.slot(i).filter(|_| self.is_valid(&v, i, s)) else { return 0 };
        let cur = self.get(&v, i);
        if cur.clone().is_some_and(|h| !h.same(s)) {
            return 0;
        }
        // 漏斗不看菜单里瓶子格一个的上限（`Container.getMaxStackSize`），反正一次只放一个、有东西就不放
        let have = cur.map_or(0, |h| u32::from(h.count));
        let n = amount.min(u32::from(s.max()).saturating_sub(have));
        let pos = c.pos;
        if n == 0 || !c.level().set_item(pos, slot, s.with((have + n) as u8)) { 0 } else { n }
    }

    /// `canTakeItemThroughFace`：材料格只能拿走玻璃瓶。
    fn extract(&self, c: &mut modapi::HandlerCtx, i: usize, s: &Stack, amount: u32) -> u32 {
        let Some(slot) = self.slot(i).filter(|&k| k != INGREDIENT || s.name() == "glass_bottle") else { return 0 };
        let Some(cur) = self.get(&c.view(), i).filter(|h| h.same(s)) else { return 0 };
        let n = amount.min(u32::from(cur.count));
        let pos = c.pos;
        if n == 0 || !c.level().set_item(pos, slot, cur.with(cur.count - n as u8)) { 0 } else { n }
    }
}

fn side(_: BlockId, side: Option<usize>) -> Option<&'static dyn ItemHandler> {
    Some(match side {
        Some(UP) => &Side(&[INGREDIENT]),
        Some(DOWN) => &Side(&[0, 1, 2, INGREDIENT]),
        Some(_) => &Side(&[0, 1, 2, FUEL]),
        None => &Side(&[0, 1, 2, INGREDIENT, FUEL]),
    })
}

// ---------------- 菜单 ----------------

/// `quickMoveStack`；自己的五格后面是背包 27 格、快捷栏 9 格。
fn quick_move(i: usize, s: &Stack) -> Vec<MoveTo> {
    if i < 5 {
        return vec![MoveTo::new(5, 41, true)];
    }
    let ingredient = MoveTo::new(INGREDIENT, INGREDIENT + 1, false);
    if is_fuel(s) {
        // 搬进燃料格以后就停，剩下的不接着往材料格放
        let mut v = vec![MoveTo::new(FUEL, FUEL + 1, false).then_stop()];
        v.extend(is_reagent(s).then_some(ingredient));
        return v;
    }
    if is_reagent(s) {
        return vec![ingredient];
    }
    if is_potion_input(s) {
        return vec![MoveTo::new(0, 3, false)];
    }
    vec![if i < 32 { MoveTo::new(32, 41, false) } else { MoveTo::new(5, 32, false) }]
}

/// 登记配方类型和菜单；方块实体要等方块登记了（[`register_entity`]）。
pub fn register(r: &mut Registrar) -> MenuKey {
    let ty = r.recipe_type::<Brewing>("brewing");
    let _ = BREWING.set(ty);
    r.recipe_serializer("brewing", ty, parse);
    r.official_recipes("brewing");
    let bottle = |i, x, y| MenuSlot::container(i, x, y).may_place(is_potion_input).max_stack_size(1).no_item_icon("minecraft:container/slot/potion").on_take(|lv, s| lv.brewed_potion(s));
    let slots = vec![
        bottle(0, 56, 51),
        bottle(1, 79, 58),
        bottle(2, 102, 51),
        MenuSlot::container(INGREDIENT as u8, 79, 17).may_place(is_reagent),
        MenuSlot::container(FUEL as u8, 17, 17).may_place(is_fuel).no_item_icon("minecraft:container/slot/brewing_fuel"),
    ];
    r.menu_type("brewing_stand", MenuType::new(slots, quick_move).standard_inventory_slots(8, 84))
}

pub fn register_entity(r: &mut Registrar, block: BlockKey) {
    r.block_entity("brewing_stand", BlockEntityType::with_menu(vec![block], 5, "container.brewing").not_container().copies_name().synced_data().data::<Stand>().nbt(save_nbt, load_nbt).ticker(tick));
    r.item_handler_block_entity("minecraft:brewing_stand", side);
}
