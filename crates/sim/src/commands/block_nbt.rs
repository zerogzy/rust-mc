//! 方块状态和方块实体的 NBT，照原版 26.3 `NbtUtils.readBlockState`、`BlockEntity.saveWithFullMetadata`、`ContainerHelper`、
//! `SignText`、`AbstractFurnaceBlockEntity`、`HopperBlockEntity`（openspec 变更 commands-entity-data design.md D5）。

use super::entities::flat;
use super::nbt::{Compound, Tag};
use crate::item::{title_id, title_text};
use crate::level::{BlockEntity, Kind, Sign, has_entity_at, kind};
use crate::place::Edits;
use glam::IVec3;
use world::BlockId;
use world::blocks::reg;

/// `DyeColor` 的次序。
const DYES: [&str; 16] =
    ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

/// `{Name, Properties}` → 方块状态；引擎没有这种方块是 None。不认识的属性、不合适的值忽略。
pub(crate) fn state(c: &Compound) -> Option<BlockId> {
    let r = reg();
    let b = r.find(&super::full_id(c.get("Name")?.as_str()?))?;
    let mut s = b.base;
    if let Some(Tag::Compound(props)) = c.get("Properties") {
        for (k, v) in props {
            if let Some(v) = v.as_str().filter(|v| b.props.iter().any(|p| p.name == k && p.values.contains(v))) {
                s = r.with(s, k, v);
            }
        }
    }
    Some(s)
}

/// `NbtUtils.writeBlockState`
#[allow(dead_code)]
pub(crate) fn state_tag(id: BlockId) -> Compound {
    let r = reg();
    let mut c = Compound::from([("Name".to_string(), Tag::String(r.block_ident(id).as_str().to_string()))]);
    let props: Compound = r.block(id).props.iter().filter_map(|p| Some((p.name.to_string(), Tag::String(r.get(id, p.name)?.to_string())))).collect();
    if !props.is_empty() {
        c.insert("Properties".into(), Tag::Compound(props));
    }
    c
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
    if !be.items.is_empty() {
        let items = be.items.iter().enumerate().filter_map(|(i, s)| {
            let mut t = super::item_nbt::write(s.as_ref()?);
            t.insert("Slot".into(), Tag::Byte(i as i8));
            Some(Tag::Compound(t))
        });
        c.insert("Items".into(), Tag::List(items.collect()));
    }
    if be.title != 0 {
        c.insert("CustomName".into(), Tag::String(title_text(be.title).to_string()));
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
        }
        Kind::Hopper => {
            c.insert("TransferCooldown".into(), Tag::Int(be.data[0] as i32));
        }
        _ => {}
    }
    Some(c)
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
    if let Some(Tag::List(items)) = c.get("Items") {
        for t in items.iter().filter_map(Tag::as_compound) {
            // ItemStackWithSlot：Slot 是 0..=255，放得进才算
            let slot = t.get("Slot").and_then(Tag::as_f64).map(|v| v as i64 & 255).unwrap_or(0) as usize;
            if slot < n {
                be.items[slot] = super::item_nbt::read(t);
            }
        }
    }
    be.title = c.get("CustomName").map_or(0, |t| {
        let mut out = (String::new(), None);
        flat(t, &mut out);
        title_id(&out.0)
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
            s.waxed = c.get("is_waxed").and_then(Tag::as_f64).is_some_and(|v| v != 0.0);
            be.sign = Some(Box::new(s));
        }
        Kind::Furnace => be.data = [int("lit_time_remaining"), int("lit_total_time"), int("cooking_time_spent"), int("cooking_total_time")],
        Kind::Hopper => be.data[0] = int("TransferCooldown"),
        _ => {}
    }
}
