//! 模组注册实体类型（openspec 变更 mod-entities，design.md D2、D3、D6、D11）。
//!
//! | 方法 | 照的原件 |
//! |---|---|
//! | [`Registrar::entity_type`] | `DeferredRegister.Entities#registerEntityType` / `EntityType.Builder.build(key)` |
//! | [`Registrar::entity_attributes`] | NeoForge `EntityAttributeCreationEvent.put` |
//! | [`Registrar::spawn_egg_item`] | `ITEMS.registerItem(name, p -> new SpawnEggItem(p.spawnEgg(type)))` |
//! | [`Registrar::creative_tab_accept`] | NeoForge `BuildCreativeModeTabContentsEvent.accept`（只接了 `minecraft:spawn_eggs`） |
//! | [`Registrar::biome_modifier_serializer`] | NeoForge `NeoForgeRegistries.Keys.BIOME_MODIFIER_SERIALIZERS` |
//! | [`Registrar::spawn_placement`] | NeoForge `RegisterSpawnPlacementsEvent.register` |

use super::{ItemKey, Registrar};
use crate::mob::Kind;
use crate::mob::kind::{BASE, BUILTIN, Spec, Tame, Voice, Wild};
use crate::mob::types::{self, Attribute, AttributeSupplier, Band, BiomeLookup, BiomeModifierFn, DropLoot, EntityKey, EntityType, EntityTypeBuilder, Goal, Heightmap, Operation, SpawnPlacementType, SpawnRule, SpawnTable, SpawnerData};
use std::collections::HashMap;
use world::Identifier;
use world::blocks::{Builder, ItemProps};

/// 引擎的刷怪蛋物品页（`world::blocks` 建页时把 `_spawn_egg` 结尾的放进第 9 页）。
const SPAWN_EGG_TAB: usize = 9;

/// 这次初始化里注册的实体类型和相关登记，`build` 结束时检查、换算（`Registrar` 的字段）。
#[derive(Default)]
pub(super) struct Pending {
    pub(super) types: Vec<PendingType>,
    /// 加到刷怪蛋物品页末尾的物品，按登记顺序。
    pub(super) tab_eggs: Vec<ItemKey>,
    /// 群系修改器类型：(全名, 解析函数)。
    pub(super) modifiers: Vec<(Identifier, BiomeModifierFn)>,
    /// `finish` 换算好的类型表，`build_all` 交给 `Built`。
    pub(super) done: Vec<EntityType>,
}

pub(super) struct PendingType {
    pub(super) id: Identifier,
    pub(super) mod_id: &'static str,
    pub(super) builder: EntityTypeBuilder,
    /// 登记过几次属性、最后一次的值。
    pub(super) attributes: (u32, Option<AttributeSupplier>),
    pub(super) eggs: Vec<Identifier>,
    pub(super) placement: Option<SpawnRule>,
    pub(super) placed: Option<(SpawnPlacementType, Heightmap)>,
}

impl Registrar<'_> {
    /// 注册实体类型 `<模组 id>:<path>`。编号接在原有 11 种后面（design.md D2）；路径不合法、重名由 `build` 报错，
    /// 这时返回 [`EntityKey::NONE`]。
    pub fn entity_type(&mut self, path: &str, builder: EntityTypeBuilder) -> EntityKey {
        let Some(id) = self.own_id("实体类型", path) else { return EntityKey::NONE };
        if self.entities.types.iter().any(|t| t.id == id) {
            self.errors.push(format!("模组 {}：实体类型 {id} 注册了两次", self.mod_id));
            return EntityKey::NONE;
        }
        // 指明 `minecraft` 时会撞上引擎原有的那几种（vanilla-extra-mobs design.md D2）
        if id.namespace() == "minecraft" && Kind::named(id.path()).is_some_and(|k| k.is_builtin()) {
            self.errors.push(format!("模组 {}：实体类型 {id} 引擎已经有了", self.mod_id));
            return EntityKey::NONE;
        }
        let n = self.entities.types.len();
        let kind = if types::is_installed() {
            // 全局表已经装过（测试里再建一份事件总线）：按全名找回编号；找不到的给不能用来生成的临时编号（design.md D2）
            types::all().iter().find(|t| t.id == id).map_or(Kind::from_index(u16::MAX as usize - 1 - n), |t| t.kind)
        } else {
            Kind::from_index(BUILTIN + n)
        };
        self.entities.types.push(PendingType { id, mod_id: self.mod_id, builder, attributes: (0, None), eggs: Vec::new(), placement: None, placed: None });
        EntityKey { id, kind }
    }

    /// 登记类型的默认属性（`EntityAttributeCreationEvent.put`）。没登记、登记两次由 `build` 报错。
    pub fn entity_attributes(&mut self, ty: EntityKey, attributes: AttributeSupplier) {
        if let Some(t) = self.pending_type(ty) {
            t.attributes.0 += 1;
            t.attributes.1 = Some(attributes);
        }
    }

    /// 这次初始化注册的类型；`EntityKey::NONE`（注册失败的，错误已经记了）、别的模组列表里的键是 None。
    fn pending_type(&mut self, ty: EntityKey) -> Option<&mut PendingType> {
        if ty == EntityKey::NONE {
            return None;
        }
        let found = self.entities.types.iter().position(|t| t.id == ty.id);
        if found.is_none() {
            self.errors.push(format!("模组 {}：实体类型 {} 不是这次启动注册的", self.mod_id, ty.id));
        }
        found.map(|i| &mut self.entities.types[i])
    }

    /// 注册刷怪蛋物品 `<模组 id>:<path>`，对应类型 `ty`（`new SpawnEggItem(props.spawnEgg(ty))`）。
    pub fn spawn_egg_item(&mut self, path: &str, props: ItemProps, ty: EntityKey) -> ItemKey {
        let key = self.item(path, props);
        if key.item != world::AIR
            && let Some(t) = self.pending_type(ty)
        {
            t.eggs.push(key.id);
        }
        key
    }

    /// 把物品加到原版物品页 `tab` 的末尾（`BuildCreativeModeTabContentsEvent.accept`）。只认 `minecraft:spawn_eggs`，
    /// 别的页名由 `build` 报错，报错里有页名。
    pub fn creative_tab_accept(&mut self, tab: &str, item: ItemKey) {
        if tab != "minecraft:spawn_eggs" {
            // 原版其余几页的名字和引擎页号的对应没有核实过，这次不接（design.md D6）
            self.errors.push(format!("模组 {}：物品页 {tab} 不认识，现在只能加到 minecraft:spawn_eggs", self.mod_id));
            return;
        }
        if item.item == world::AIR {
            return; // 物品没注册成，错误已经记了
        }
        if let Err(e) = self.content.get_or_insert_with(Builder::vanilla).append_to_tab(SPAWN_EGG_TAB, item.item) {
            self.errors.push(format!("模组 {}：{e}", self.mod_id));
        }
        self.entities.tab_eggs.push(item);
    }

    /// 把原版的物品加到"战斗用品"页的末尾（`CreativeModeTabs.COMBAT`；补原版缺的内容用，vanilla-extra-mobs design.md D2）。
    /// 模组自己的物品用 [`Self::creative_tab`]。
    pub fn combat_tab_accept(&mut self, item: ItemKey) {
        self.vanilla_tab_accept("combat", item);
    }

    /// 同上，`tab` 是原版的页名（`CreativeModeTabs`）：`building_blocks`、`natural_blocks`、`functional_blocks`、`redstone_blocks`、`tools_and_utilities`、`combat`、`food_and_drinks`、`ingredients`。
    pub fn vanilla_tab_accept(&mut self, tab: &str, item: ItemKey) {
        self.tab_insert(tab, None, item);
    }

    /// 同上，插在页里已有的 `before`（完整 id）前面（NeoForge `BuildCreativeModeTabContentsEvent.insertBefore`）。
    pub fn vanilla_tab_insert_before(&mut self, tab: &str, before: &str, item: ItemKey) {
        self.tab_insert(tab, Some(before), item);
    }

    fn tab_insert(&mut self, tab: &str, before: Option<&str>, item: ItemKey) {
        if item == ItemKey::NONE {
            return; // 物品没注册成，错误已经记了
        }
        // 引擎的页号，和客户端 `Tab::Items` 的标题同一个次序
        let index = match tab {
            "building_blocks" => 0,
            "natural_blocks" => 2,
            "functional_blocks" => 3,
            "redstone_blocks" => 4,
            "tools_and_utilities" => 5,
            "combat" => 6,
            "food_and_drinks" => 7,
            "ingredients" => 8,
            _ => return self.errors.push(format!("模组 {}：原版物品页 {tab} 不认识", self.mod_id)),
        };
        if let Err(e) = self.content.get_or_insert_with(Builder::vanilla).insert_in_tab(index, item.item, before) {
            self.errors.push(format!("模组 {}：{e}", self.mod_id));
        }
    }

    /// 登记群系修改器类型 `<模组 id>:<path>`：修改器文件的 `type` 是它的，交给 `f`（design.md D11）。
    pub fn biome_modifier_serializer(&mut self, path: &str, f: BiomeModifierFn) {
        let Some(id) = self.own_id("群系修改器类型", path) else { return };
        if self.entities.modifiers.iter().any(|m| m.0 == id) {
            self.errors.push(format!("模组 {}：群系修改器类型 {id} 登记了两次", self.mod_id));
            return;
        }
        self.entities.modifiers.push((id, f));
    }

    /// 登记类型的生成位置规则（`RegisterSpawnPlacementsEvent.register`）。放置类型、高度图只有有群系的世界用；
    /// 模组类型没有原版的默认规则，`And` 和别的几种效果一样，都是只看这一条。
    pub fn spawn_placement(&mut self, ty: EntityKey, placement: SpawnPlacementType, heightmap: Heightmap, rule: SpawnRule, op: Operation) {
        let _ = op;
        if let Some(t) = self.pending_type(ty) {
            t.placed = Some((placement, heightmap));
            t.placement = Some(rule);
        }
    }
}

/// 一个气候带回答群系修改器的问题（design.md D11）。
pub(super) struct BandLookup<'a> {
    pub(super) band: Band,
    /// 群系标签文件：标签全名 → 里面的值（`#标签` 或群系名）。
    pub(super) tags: &'a Tags,
    pub(super) types: &'a [EntityType],
}

/// 标签文件：标签全名 → 里面的值（`#标签` 或名字），没有展开。
pub(super) type Tags = HashMap<String, Vec<String>>;

impl BandLookup<'_> {
    /// `also`：这个带另外算在里面的标签（NeoForge 自带的修改器用，见 `worldgen.rs`）。
    pub(super) fn is_in_with(&self, tag: &str, also: &[&str]) -> bool {
        self.is_in_at(tag, also, 0)
    }

    fn is_in_at(&self, tag: &str, also: &[&str], depth: u32) -> bool {
        // 群系名（不带 #）：引擎没有群系，哪个带都不是
        let Some(t) = tag.strip_prefix('#') else { return false };
        let t = if t.contains(':') { t.to_string() } else { format!("minecraft:{t}") };
        if self.band.tags().contains(&t.as_str()) || also.contains(&t.as_str()) {
            return true;
        }
        // 标签文件里引用自己的，到 16 层就当不在
        depth < 16 && self.tags.get(&t).is_some_and(|vs| vs.iter().any(|v| self.is_in_at(v, also, depth + 1)))
    }
}

impl BiomeLookup for BandLookup<'_> {
    fn is_in(&self, tag: &str) -> bool {
        self.is_in_at(tag, &[], 0)
    }

    fn band(&self) -> Band {
        self.band
    }

    fn entity(&self, id: &str) -> Option<EntityKey> {
        crate::mob::biome_spawns::find_entity(self.types, id)
    }
}

/// 读 jar 的 `data/*/tags/<registry>/`。
pub(super) fn read_tags(jars: &modjar::Jars, registry: &str) -> Tags {
    let mut tags = Tags::new();
    for f in jars.data_files(&format!("tags/{registry}")) {
        let id = format!("{}:{}", f.namespace, f.path);
        let json: serde_json::Value = match serde_json::from_slice(modjar::strip_bom(&f.bytes)) {
            Ok(j) => j,
            Err(e) => {
                world::log::warn(format!("标签 data/{}/tags/{registry}/{}.json（{}）读不了：{e}", f.namespace, f.path, f.jar));
                continue;
            }
        };
        let values = json.get("values").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str().or_else(|| v.get("id").and_then(|i| i.as_str())));
        let list = tags.entry(id).or_default();
        if json.get("replace").and_then(|r| r.as_bool()) == Some(true) {
            list.clear();
        }
        list.extend(values.map(str::to_string));
    }
    tags
}

/// 读 jar 里的群系修改器，留给有群系的世界逐个群系问（vanilla-biome-spawns design.md D1）。读不了的、没人登记的由
/// [`spawn_table`] 写警告，这里不再写一遍。
pub(super) fn spawn_modifiers(modifiers: &[(Identifier, BiomeModifierFn)], jars: &modjar::Jars) -> crate::mob::biome_spawns::SpawnModifiers {
    let mut list = Vec::new();
    for f in jars.data_files("neoforge/biome_modifier") {
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(modjar::strip_bom(&f.bytes)) else { continue };
        let ty = json.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let parse = modifiers.iter().find(|m| m.0.as_str() == ty).map(|m| m.1);
        if parse.is_some() || matches!(ty, "neoforge:add_spawns" | "neoforge:remove_spawns") {
            list.push((format!("data/{}/neoforge/biome_modifier/{}.json（{}）", f.namespace, f.path, f.jar), json, parse));
        }
    }
    crate::mob::biome_spawns::SpawnModifiers { list, entity_tags: read_tags(jars, "entity_type") }
}

/// 读 jar 里的群系修改器和群系标签，建自然生成名单（`build_all` 调）。没有模组加、删生成项时是 None。
pub(super) fn spawn_table(modifiers: &[(Identifier, BiomeModifierFn)], types: &[EntityType], jars: &modjar::Jars) -> Option<SpawnTable> {
    let files = jars.data_files("neoforge/biome_modifier");
    if files.is_empty() {
        return None;
    }
    let tags = read_tags(jars, "worldgen/biome");
    let entity_tags = read_tags(jars, "entity_type");
    // `neoforge:remove_spawns` 要删的，全部加完再删
    let mut gone: [Vec<Kind>; 5] = Default::default();
    let mut table = SpawnTable::default();
    for f in files {
        let where_ = format!("data/{}/neoforge/biome_modifier/{}.json（{}）", f.namespace, f.path, f.jar);
        let json: serde_json::Value = match serde_json::from_slice(modjar::strip_bom(&f.bytes)) {
            Ok(j) => j,
            Err(e) => {
                world::log::warn(format!("群系修改器 {where_} 读不了：{e}"));
                continue;
            }
        };
        let ty = json.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let result = if super::worldgen::is_builtin(ty) {
            super::worldgen::spawns(ty, &json, &where_, &tags, &entity_tags, types, &mut gone)
        } else if let Some(&(_, parse)) = modifiers.iter().find(|m| m.0.as_str() == ty) {
            let mut added: [Vec<SpawnerData>; 5] = Default::default();
            let mut failed = None;
            for b in Band::ALL {
                match parse(&json, &BandLookup { band: b, tags: &tags, types }) {
                    Ok(v) => added[b.index()] = v,
                    Err(e) => failed = Some(e),
                }
            }
            failed.map_or(Ok(added), Err)
        } else {
            world::log::warn(format!("群系修改器 {where_} 的类型 {ty} 没有模组登记，跳过"));
            continue;
        };
        match result {
            Err(e) => world::log::warn(format!("群系修改器 {where_} 解析不了，跳过：{e}")),
            Ok(added) => {
                for (to, v) in table.added.iter_mut().zip(added) {
                    to.extend(v);
                }
            }
        }
    }
    if table.added.iter().all(|a| a.is_empty()) && gone.iter().all(|g| g.is_empty()) {
        return None;
    }
    for b in Band::ALL {
        let i = b.index();
        table.lists[i] = crate::mob::kind::builtin_locals(b).to_vec();
        table.lists[i].extend(table.added[i].iter().map(|s| (s.ty.kind, s.weight)));
    }
    super::worldgen::remove(&mut table, &gone);
    Some(table)
}

/// 模组 jar 里有没有这种实体的战利品表（mod-recipes-loot design.md D7）。
fn has_loot_table(id: &Identifier) -> bool {
    let name = format!("data/{}/loot_table/entities/{}.json", id.namespace(), id.path());
    modjar::get().jars.iter().any(|j| j.read(&name).is_some())
}

/// 所有模组初始化完以后（还在 `during_init` 里）：检查登记、换算成类型表的项放进 `r.entities.done`（design.md D2、D4）。
/// 出错的写进 `r.errors`。
pub(super) fn finish(r: &mut Registrar) {
    if r.entities.types.is_empty() && r.entities.tab_eggs.is_empty() && r.entities.modifiers.is_empty() {
        return;
    }
    let pending = std::mem::take(&mut r.entities.types);
    // 类型表这时还没装，这次注册的自己认
    let ids: Vec<Identifier> = pending.iter().map(|t| t.id).collect();
    let known = |e: &str, ids: &[Identifier]| e == "minecraft:player" || Identifier::parse(e).is_ok_and(|id| ids.contains(&id) || crate::mob::kind_of(id).is_some());
    let mut done = Vec::with_capacity(pending.len());
    for (n, t) in pending.into_iter().enumerate() {
        let attributes = match &t.attributes {
            (1, Some(a)) => a.clone(),
            (0, _) => {
                r.errors.push(format!("模组 {}：实体类型 {} 没有登记属性（EntityAttributeCreationEvent.put）", t.mod_id, t.id));
                continue;
            }
            _ => {
                r.errors.push(format!("模组 {}：实体类型 {} 的属性登记了两次", t.mod_id, t.id));
                continue;
            }
        };
        let kind = if types::is_installed() {
            types::all().iter().find(|x| x.id == t.id).map_or(Kind::from_index(u16::MAX as usize - 1 - n), |x| x.kind)
        } else {
            Kind::from_index(BUILTIN + n)
        };
        // 猎物可以是这次一起注册的，编号照上面同样的算法
        let find = |id: &str| {
            let id = Identifier::parse(id).ok()?;
            let own = ids.iter().position(|x| *x == id).filter(|_| !types::is_installed()).map(|i| Kind::from_index(BUILTIN + i));
            own.or_else(|| crate::mob::kind_of(id))
        };
        let Some(spec) = convert(r, &t, &attributes, &find) else { continue };
        for (_, g) in t.builder.class.goals.iter().chain(&t.builder.class.target_goals) {
            if let Goal::Other(n) = g {
                world::log::warn(format!("模组 {}：实体类型 {} 的 {n} 引擎没有，不起作用", t.mod_id, t.id));
            }
            for e in g.entities().iter().filter(|e| !known(e, &ids)) {
                world::log::warn(format!("模组 {}：实体类型 {} 的 {} 要找的 {e} 引擎没有，找不到这种实体", t.mod_id, t.id, g.name()));
            }
        }
        done.push(EntityType { id: t.id, kind, spec: Box::leak(Box::new(spec)), builder: t.builder, attributes, eggs: t.eggs, placement: t.placement, placed: t.placed });
    }
    r.entities.done = done;
}

/// 原版物品写全名（`minecraft:cod`），引擎里原版物品的名字是短名：换成物品注册表里的名字。查不到的记错误。
fn item_name(r: &mut Registrar, mod_id: &str, ty: Identifier, item: &str) -> Option<&'static str> {
    let reg = r.content.get_or_insert_with(Builder::vanilla).registry();
    match reg.item(item).and_then(|id| reg.item_of(id)) {
        Some(i) => Some(i.name),
        None => {
            r.errors.push(format!("模组 {mod_id}：实体类型 {ty} 用到的 {item} 不是已经注册的物品"));
            None
        }
    }
}

/// 照 f32 的十进制写法换成 f64（0.95f32 换成 0.95，不是 0.949999988…）。
fn f64_of(x: f32) -> f64 {
    x.to_string().parse().unwrap_or(x as f64)
}

/// 用引擎自带行为的类型：[`Wild`] 里的物品、猎物换成引擎里的名字和种类。
fn wild(r: &mut Registrar, t: &PendingType, w: Wild, a: &AttributeSupplier, find: &dyn Fn(&str) -> Option<Kind>) -> Option<Spec> {
    let mut one = |item: &str| item_name(r, t.mod_id, t.id, item);
    let egg = match w.spec.egg {
        Some(e) => Some(one(e)?),
        None => None,
    };
    let tame = match w.spec.tame {
        Some(k) => Some(Tame { bait: leak(k.bait.iter().map(|i| one(i)).collect::<Option<Vec<_>>>()?), ..k }),
        None => None,
    };
    let fodder = leak(w.spec.fodder.iter().map(|f| Some((one(f.0)?, f.1, f.2))).collect::<Option<Vec<_>>>()?);
    let prey = leak(w.prey.iter().filter_map(|p| find(p)).collect());
    Some(Spec { damage: a.get(Attribute::AttackDamage).unwrap_or(0.0) as f32, egg, tame, fodder, prey, wild: true, ..w.spec })
}

/// 类型表一个进程只装一次，里面的数组活到最后。
fn leak<T>(v: Vec<T>) -> &'static [T] {
    Box::leak(v.into_boxed_slice())
}

/// 类型、属性和几条 Goal 的速度换算成引擎的数值表（design.md D4；行为由 `mob/ai` 按登记的 Goal 跑）。要掉落的类型写警告；
/// 出错的记错误、返回 None。
fn convert(r: &mut Registrar, t: &PendingType, a: &AttributeSupplier, find: &dyn Fn(&str) -> Option<Kind>) -> Option<Spec> {
    let class = &t.builder.class;
    // 引擎自带的行为（better-animals-plus-mod design.md D1）：类型没登记的那几项用它填的数值
    let base = match class.wild {
        Some(w) => wild(r, t, w, a, find)?,
        None => BASE,
    };
    let mut spec = Spec {
        // 一个进程只装一次，名字跟着类型表活到最后
        name: Box::leak(t.id.to_string().into_boxed_str()),
        size: t.builder.size.map(f64_of),
        hp: a.get(Attribute::MaxHealth).unwrap_or(20.0) as f32,
        speed: a.get(Attribute::MovementSpeed).unwrap_or(0.7) as f32,
        herd: if class.wild.is_some() { base.herd } else { [1, 1] },
        step: a.get(crate::attribute::STEP_HEIGHT).unwrap_or(base.step),
        // 叫声（design.md D12）：音量 1.0（`getSoundVolume` 的默认），没有脚步声；用引擎自带行为的照它填的
        voice: {
            let s = t.builder.class.sounds;
            let v = if class.wild.is_some() { base.voice } else { Voice { step: class.step_sound, volume: 1.0, ..base.voice } };
            Voice { idle: s.ambient, hurt: s.hurt, death: s.death, baby_idle: s.baby_ambient, ..v }
        },
        ..base
    };
    let mut food = Vec::new();
    for item in &class.food {
        food.push(item_name(r, t.mod_id, t.id, item)?);
    }
    for &(_, g) in &class.goals {
        match g {
            Goal::Panic { speed, when: None } => spec.panic = speed,
            Goal::Breed { speed } => spec.mate = speed,
            Goal::Tempt { speed, items, .. } => {
                let mut tempt = Vec::new();
                for item in items {
                    tempt.push(item_name(r, t.mod_id, t.id, item)?);
                }
                let (mut x, mut y) = (tempt.clone(), food.clone());
                x.sort_unstable();
                y.sort_unstable();
                if x != y {
                    // 引擎只有一份 Spec.food（design.md Non-Goals 6）
                    r.errors.push(format!("模组 {}：实体类型 {} 的 TemptGoal 物品 {items:?} 和 isFood {:?} 不一样，引擎表达不了", t.mod_id, t.id, class.food));
                    return None;
                }
                spec.tempt = speed;
            }
            Goal::FollowParent { speed } => spec.parent = speed,
            Goal::RandomStroll { speed } => spec.stroll = speed,
            _ => {}
        }
    }
    // 按花色挑表的，表名跟着这一只变，这里看不出缺不缺
    // 注册到 `minecraft` 的从官方 jar 读，缺不缺由 `loot::official` 说
    if t.id.namespace() != "minecraft" && class.wild.is_none_or(|w| w.loot.is_none()) && !has_loot_table(&t.id) {
        let warn = format!("模组 {}：实体类型 {} 登记了要掉落，但模组 jar 里没有它的战利品表 data/{}/loot_table/entities/{}.json，什么都不掉", t.mod_id, t.id, t.id.namespace(), t.id.path());
        match &class.drop_loot {
            DropLoot::Always(true) => world::log::warn(warn),
            DropLoot::Always(false) => {}
            // 读配置的：这时配置还没加载，加载完再看（mod-config-commands design.md D4）
            DropLoot::By(f) => {
                let f = f.clone();
                r.on_config_dir(move |_| {
                    if f() {
                        world::log::warn(&*warn);
                    }
                });
            }
        }
    }
    spec.food = Box::leak(food.into_boxed_slice());
    Some(spec)
}
