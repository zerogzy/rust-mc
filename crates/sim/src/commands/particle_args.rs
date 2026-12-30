//! 粒子的参数（`particle dust{color:[1,0,0],scale:2}` 花括号里的），照原版 26.3 `core/particles/ParticleTypes` 里各种
//! `ParticleOptions` 的编解码（openspec 变更 commands-items design.md D12）。

use super::function::TagBook;
use super::ids::{Registry, vanilla};
use super::loot::read::{R, float, int, list, map, need, opt};
use super::nbt::{Compound, Tag};
use super::{block_nbt, full_id};
use crate::components;
use world::blocks::reg;
use world::{BlockId, Identifier};

/// `particle` 的第一个参数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ParticleArg {
    pub id: Identifier,
    /// 下面三个见 `ParticleCmd`。
    pub color: Option<u32>,
    pub scale: f32,
    pub thing: Option<BlockId>,
}

/// 照这种粒子的写法读参数；没写花括号就是空的。不合适时返回原因。
pub(super) fn read(id: &str, c: &Compound, tags: &TagBook) -> R<ParticleArg> {
    let mut look = ParticleArg { id: Identifier::try_parse(id).unwrap_or(Identifier::AIR), color: None, scale: 1.0, thing: None };
    match id.strip_prefix("minecraft:").unwrap_or(id) {
        "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble" => {
            let t = need(c, "block_state")?;
            look.thing = block_nbt::state(t);
            let name = block_nbt::state_id(t).ok_or_else(|| format!("Not a string: {t}"))?;
            known(Registry::Block, "block", look.thing.is_some(), &name)?;
        }
        "item" => look.thing = item(need(c, "item")?, tags)?,
        "dust" => {
            look.color = Some(color(need(c, "color")?, 3)?);
            look.scale = scale(c)?;
        }
        "dust_color_transition" => {
            look.color = Some(color(need(c, "from_color")?, 3)?);
            color(need(c, "to_color")?, 3)?;
            look.scale = scale(c)?;
        }
        "effect" | "instant_effect" => {
            look.color = opt(c, "color", |t| color(t, 3))?;
            opt(c, "power", float)?;
        }
        "dragon_breath" => {
            opt(c, "power", float)?;
        }
        "entity_effect" | "tinted_leaves" | "flash" => look.color = Some(color(need(c, "color")?, 4)?),
        "geyser" | "geyser_plume" => positive(need(c, "water_blocks")?)?,
        "geyser_base" | "geyser_poof" => {
            positive(need(c, "water_blocks")?)?;
            float(need(c, "burst_impulse_base")?)?;
        }
        "sculk_charge" => {
            float(need(c, "roll")?)?;
        }
        "shriek" => {
            int(need(c, "delay")?)?;
        }
        "vibration" => {
            let to = map(need(c, "destination")?)?;
            match need(to, "type")?.as_str().map(full_id).as_deref() {
                Some("minecraft:block") => numbers(need(to, "pos")?, 3)?,
                Some("minecraft:entity") => return Err("Entity position sources are not allowed".into()),
                _ => return Err(format!("Unknown registry key in minecraft:position_source_type: {}", need(to, "type")?)),
            };
            int(need(c, "arrival_in_ticks")?)?;
        }
        "trail" => {
            numbers(need(c, "target")?, 3)?;
            look.color = Some(color(need(c, "color")?, 3)?);
            positive(need(c, "duration")?)?;
        }
        // 没有参数的，花括号里写什么都不管
        _ => {}
    }
    Ok(look)
}

fn known(kind: Registry, registry: &str, ours: bool, id: &str) -> R<()> {
    if ours || vanilla(kind, id) { Ok(()) } else { Err(format!("Unknown registry key in minecraft:{registry}: {id}")) }
}

/// `ItemStackTemplate.CODEC`：名字，或者 `{id, count, components}`。
fn item(t: &Tag, tags: &TagBook) -> R<Option<BlockId>> {
    let id = match t {
        Tag::Compound(c) => {
            if let Some(n) = opt(c, "count", int)?.filter(|n| !(1..=99).contains(n)) {
                return Err(format!("Value must be within range [1;99]: {n}"));
            }
            for (k, v) in opt(c, "components", |t| Ok(map(t)?.clone()))?.unwrap_or_default() {
                // 前面带 `!` 的是去掉这个组件
                let gone = k.strip_prefix('!');
                let key = full_id(gone.unwrap_or(&k));
                if !components::is_component(&key) {
                    return Err(format!("Unknown registry key in minecraft:data_component_type: {key}"));
                }
                if gone.is_none() {
                    tags.check(&key, v)?;
                }
            }
            need(c, "id")?
        }
        t => t,
    };
    let id = id.as_str().map(full_id).ok_or_else(|| format!("Not a string: {id}"))?;
    let ours = reg().item(&id);
    known(Registry::Item, "item", ours.is_some(), &id)?;
    if id == "minecraft:air" {
        return Err("Item must not be minecraft:air".into());
    }
    Ok(ours)
}

/// `ExtraCodecs.RGB_COLOR_CODEC`（`n` = 3）、`ARGB_COLOR_CODEC`（`n` = 4）：一个整数，或者 `n` 个 0..1 的数。返回 `0xRRGGBB`。
fn color(t: &Tag, n: usize) -> R<u32> {
    if t.as_f64().is_some() {
        return Ok(int(t)? as u32 & 0xFF_FF_FF);
    }
    let v = numbers(t, n)?;
    // ARGB.as8BitChannel
    Ok(v[..3].iter().fold(0, |c, x| c << 8 | ((x * 255.0).floor() as i32 & 255) as u32))
}

fn numbers(t: &Tag, n: usize) -> R<Vec<f32>> {
    // `[I; …]` 也算一列数
    let v: Vec<f32> = match t.collection_len() {
        Some(len) => (0..len).filter_map(|i| t.element(i)).map(|t| float(&t)).collect::<R<_>>()?,
        None => return list(t).map(|_| Vec::new()),
    };
    if v.len() == n { Ok(v) } else { Err(format!("Input is not a list of {n} elements")) }
}

fn positive(t: &Tag) -> R<()> {
    let v = int(t)?;
    if v > 0 { Ok(()) } else { Err(format!("Value must be positive: {v}")) }
}

/// `ScalableParticleOptionsBase.SCALE`
fn scale(c: &Compound) -> R<f32> {
    let v = float(need(c, "scale")?)?;
    if (0.01..=4.0).contains(&v) { Ok(v) } else { Err(format!("Value must be within range [0.01;4.0]: {v}")) }
}
