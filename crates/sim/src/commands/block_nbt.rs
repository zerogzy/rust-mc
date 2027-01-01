//! 方块状态和方块实体的 NBT，照原版 26.3 `BlockState.CODEC`、`BlockEntity.saveWithFullMetadata`、`ContainerHelper`、
//! `SignText`、`AbstractFurnaceBlockEntity`、`HopperBlockEntity`（openspec 变更 commands-entity-data design.md D5）。

use super::entities::flat;
use super::ids::{Registry, vanilla};
use super::nbt::{Compound, Tag};
use crate::item::Name;
use crate::level::{BlockEntity, Kind, Sign, has_entity_at, kind};
use crate::place::Edits;
use glam::IVec3;
use world::BlockId;
use world::blocks::reg;

/// `DyeColor` 的次序。
pub(crate) const DYES: [&str; 16] =
    ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

/// 方块状态写的是哪种方块（完整 id）：`"stone"` 或者 `{id, properties}`（`BlockState.CODEC`）。
pub(crate) fn state_id(t: &Tag) -> Option<String> {
    let id = match t {
        Tag::Compound(c) => c.get("id")?.as_str()?,
        t => t.as_str()?,
    };
    Some(super::full_id(id))
}

/// 方块状态；引擎没有这种方块是 None。不认识的属性、不合适的值忽略。
pub(crate) fn state(t: &Tag) -> Option<BlockId> {
    let r = reg();
    let b = r.find(&state_id(t)?)?;
    let mut s = b.base;
    if let Some(Tag::Compound(props)) = t.as_compound().and_then(|c| c.get("properties")) {
        for (k, v) in props {
            if let Some(v) = v.as_str().filter(|v| b.props.iter().any(|p| p.name == k && p.values.contains(v))) {
                s = r.with(s, k, v);
            }
        }
    }
    Some(s)
}

/// `BlockState.CODEC` 写出来的样子：默认状态只写名字，别的带上全部属性。
fn state_tag(id: BlockId) -> Tag {
    let r = reg();
    let name = Tag::String(r.block_ident(id).as_str().to_string());
    if r.block(id).base == id {
        return name;
    }
    let props: Compound = r.block(id).props.iter().filter_map(|p| Some((p.name.to_string(), Tag::String(r.get(id, p.name)?.to_string())))).collect();
    Tag::Compound(Compound::from([("id".to_string(), name), ("properties".to_string(), Tag::Compound(props))]))
}

/// 读进来再写出去；没有这种方块是 None。原版有、引擎没有的照样留着。
pub(crate) fn tidy_state(t: &Tag) -> Option<Tag> {
    if let Some(id) = state(t) {
        return Some(state_tag(id));
    }
    vanilla(Registry::Block, &state_id(t)?).then(|| t.clone())
}

/// 方块实体的类型 id（`BlockEntityType` 的名字）。引擎自己的方块用方块的 id。
fn type_id(id: BlockId) -> String {
    let block = reg().block_ident(id);
    let name = block.as_str().strip_prefix("minecraft:");
    let vanilla = match kind(id) {
        Kind::Chest => "chest",
        Kind::TrappedChest => "trapped_chest",
        Kind::Barrel => "barrel",
        Kind::Shulker => "shulker_box",
        Kind::Dispenser => "dispenser",
        Kind::Dropper => "dropper",
        Kind::Crafter => "crafter",
        Kind::Hopper => "hopper",
        Kind::Furnace => name.unwrap_or("furnace"),
        Kind::Campfire => "campfire",
        Kind::Books => "chiseled_bookshelf",
        Kind::Sign if name.is_some_and(|n| n.contains("hanging")) => "hanging_sign",
        Kind::Sign => "sign",
        Kind::Comparator => "comparator",
        Kind::Daylight => "daylight_detector",
        Kind::Shelf => "shelf",
        Kind::Pot => "decorated_pot",
        // 模组给原版方块挂的（旗帜）：类型的 id
        Kind::Plain => return crate::block_entity::of_state(id).map_or(block.as_str(), |t| t.id.as_str()).to_string(),
        _ => return block.as_str().to_string(),
    };
    format!("minecraft:{vanilla}")
}

fn sign_text(s: &Sign, side: usize) -> Tag {
    Tag::Compound(Compound::from([
        ("messages".to_string(), Tag::List(s.text[side].iter().map(|l| Tag::String(l.clone())).collect())),
        ("color".to_string(), Tag::String(DYES[s.color[side].min(15) as usize].to_string())),
        ("has_glowing_text".to_string(), Tag::Byte(s.glow[side] as i8)),
    ]))
}

fn load_sign_text(s: &mut Sign, side: usize, c: &Compound) {
    // 四行都要有（`listOf(4, 4)`），不然这一面不读
    let Some(Tag::List(lines)) = c.get("messages") else { return };
    if lines.len() != 4 {
        return;
    }
    for (i, l) in lines.iter().enumerate() {
        let mut out = (String::new(), None);
        flat(l, &mut out);
        s.text[side][i] = out.0;
    }
    s.color[side] = c.get("color").and_then(Tag::as_str).and_then(|n| DYES.iter().position(|d| *d == n)).unwrap_or(15) as u8;
    s.glow[side] = c.get("has_glowing_text").and_then(Tag::as_f64).is_some_and(|v| v != 0.0);
}

/// 这一格方块实体的 NBT（`saveWithFullMetadata`）；没有方块实体是 None。
pub(crate) fn save(e: &mut Edits, p: IVec3) -> Option<Compound> {
    let id = e.get(p);
    if !has_entity_at(id) {
        return None;
    }
    let k = kind(id);
    let be: &BlockEntity = e.entity(p);
    let mut c = Compound::from([
        ("id".to_string(), Tag::String(type_id(id))),
        ("x".to_string(), Tag::Int(p.x)),
        ("y".to_string(), Tag::Int(p.y)),
        ("z".to_string(), Tag::Int(p.z)),
    ]);
    if let Some((table, seed)) = &be.loot {
        // `trySaveLootTable`：有表时不写东西
        c.insert("LootTable".into(), Tag::String(table.clone()));
        if *seed != 0 {
            c.insert("LootTableSeed".into(), Tag::Long(*seed));
        }
    } else if !be.items.is_empty() {
        let items = be.items.iter().enumerate().filter_map(|(i, s)| {
            let mut t = super::item_nbt::write(s.as_ref()?);
            t.insert("Slot".into(), Tag::Byte(i as i8));
            Some(Tag::Compound(t))
        });
        c.insert("Items".into(), Tag::List(items.collect()));
    }
    if !be.title.is_empty() {
        c.insert("CustomName".into(), Tag::String(be.title.as_str().to_string()));
    }
    match k {
        Kind::Sign => {
            let s = be.sign.as_deref().cloned().unwrap_or_default();
            c.insert("front_text".into(), sign_text(&s, 0));
            c.insert("back_text".into(), sign_text(&s, 1));
            c.insert("is_waxed".into(), Tag::Byte(s.waxed as i8));
        }
        Kind::Furnace => {
            for (key, v) in [("lit_time_remaining", be.data[0]), ("lit_total_time", be.data[1]), ("cooking_time_spent", be.data[2]), ("cooking_total_time", be.data[3])] {
                c.insert(key.into(), Tag::Int(v as i32));
            }
            c.insert("RecipesUsed".into(), Tag::Compound(be.used.iter().map(|(id, n)| (id.as_str().to_string(), Tag::Int(*n))).collect()));
        }
        Kind::Hopper => {
            c.insert("TransferCooldown".into(), Tag::Int(be.data[0] as i32));
        }
        Kind::Shelf => {
            c.insert("align_items_to_bottom".into(), Tag::Byte((be.data[0] != 0) as i8));
        }
        _ => {
            if let Some((save, _)) = own_nbt(id) {
                save(be, &mut c);
            }
        }
    }
    Some(c)
}

/// 能记战利品表的（`RandomizableContainer`）。
fn holds_loot(k: Kind) -> bool {
    matches!(k, Kind::Chest | Kind::TrappedChest | Kind::Barrel | Kind::Shulker | Kind::Dispenser | Kind::Dropper | Kind::Crafter | Kind::Hopper | Kind::Pot)
}

/// 结构模板带的方块实体数据载入它那一格（`StructureTemplate.placeInWorld`；openspec 变更 vanilla-extra-villages，design.md D3）。
pub fn load_structure_data(e: &mut Edits, d: &world::generator::BlockData) {
    let mut c: Compound = d.nbt.iter().map(|(k, t)| (k.clone(), from_template(t))).collect();
    if let Some(seed) = d.loot_seed {
        c.insert("LootTableSeed".into(), Tag::Long(seed));
    }
    load(e, IVec3::from_array(d.pos), &c);
}

pub(super) fn from_template(t: &world::generator::NbtTag) -> Tag {
    use world::generator::NbtTag as T;
    match t {
        T::Byte(v) => Tag::Byte(*v),
        T::Short(v) => Tag::Short(*v),
        T::Int(v) => Tag::Int(*v),
        T::Long(v) => Tag::Long(*v),
        T::Float(v) => Tag::Float(*v),
        T::Double(v) => Tag::Double(*v),
        T::ByteArray(v) => Tag::ByteArray(v.clone()),
        T::String(v) => Tag::String(v.clone()),
        T::List(v) => Tag::List(v.iter().map(from_template).collect()),
        T::Compound(v) => Tag::Compound(v.iter().map(|(k, t)| (k.clone(), from_template(t))).collect()),
        T::IntArray(v) => Tag::IntArray(v.clone()),
        T::LongArray(v) => Tag::LongArray(v.clone()),
    }
}

/// 把 NBT 载入这一格的方块实体（`loadWithComponents`）；没有方块实体时什么也不做。没写的键回到默认值。
pub(crate) fn load(e: &mut Edits, p: IVec3, c: &Compound) {
    let id = e.get(p);
    if !has_entity_at(id) {
        return;
    }
    let k = kind(id);
    let be = e.entity(p);
    let n = be.items.len();
    be.items.iter_mut().for_each(|s| *s = None);
    // `tryLoadLootTable`：写了表就不读东西
    let table = c.get("LootTable").and_then(Tag::as_str).filter(|_| holds_loot(k)).and_then(world::Identifier::try_parse);
    be.loot = table.map(|t| (t.as_str().to_string(), c.get("LootTableSeed").filter(|t| t.as_f64().is_some()).map_or(0, Tag::as_i64)));
    if let Some(Tag::List(items)) = c.get("Items").filter(|_| be.loot.is_none()) {
        for t in items.iter().filter_map(Tag::as_compound) {
            // ItemStackWithSlot：Slot 是 0..=255，放得进才算
            let slot = t.get("Slot").and_then(Tag::as_f64).map(|v| v as i64 & 255).unwrap_or(0) as usize;
            if slot < n {
                be.items[slot] = super::item_nbt::read(t);
            }
        }
    }
    be.title = c.get("CustomName").map_or(Name::default(), |t| {
        let mut out = (String::new(), None);
        flat(t, &mut out);
        Name::new(&out.0)
    });
    let int = |key: &str| c.get(key).and_then(Tag::as_f64).map_or(0, |v| v.clamp(0.0, u16::MAX as f64) as u16);
    match k {
        Kind::Sign => {
            let mut s = Sign::default();
            for (side, key) in ["front_text", "back_text"].into_iter().enumerate() {
                if let Some(Tag::Compound(t)) = c.get(key) {
                    load_sign_text(&mut s, side, t);
                }
            }
            s.waxed = c.get("is_waxed").and_then(Tag::as_bool).unwrap_or(false);
            be.sign = Some(Box::new(s));
        }
        Kind::Furnace => {
            be.data = [int("lit_time_remaining"), int("lit_total_time"), int("cooking_time_spent"), int("cooking_total_time")];
            be.used = match c.get("RecipesUsed") {
                Some(Tag::Compound(t)) => {
                    // 同一配方的短名与完整名只算一次，和存读经过映射表的结果一致。
                    let used: std::collections::BTreeMap<_, _> = t.iter().filter_map(|(id, n)| Some((super::full_id(id), n.as_f64()? as i32))).collect();
                    used.into_iter().map(|(id, n)| (Name::new(&id), n)).collect()
                }
                _ => Vec::new(),
            };
        }
        Kind::Hopper => be.data[0] = int("TransferCooldown"),
        Kind::Shelf => be.data[0] = c.get("align_items_to_bottom").and_then(Tag::as_bool).unwrap_or(false) as u16,
        _ => {
            if let Some((_, load)) = own_nbt(id) {
                load(be, c);
            }
        }
    }
}

/// 模组登记的类型自己的读写。
fn own_nbt(id: BlockId) -> Option<(crate::block_entity::SaveNbtFn, crate::block_entity::LoadNbtFn)> {
    crate::block_entity::of_state(id)?.ty.nbt
}
