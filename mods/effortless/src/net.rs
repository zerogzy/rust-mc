//! 轻松建造的动作在网络上怎么走（openspec 变更 effortless-net）：客户端点够了发一批（`effortless:build`），服务端照单人的
//! 规则做；撤销、重做的结果由服务端说（`effortless:reverted`），因为记历史的是它。和枪一样登记成可选的，见 [`crate::payloads`]。

use crate::play;
use game::access::EditWorld;
use game::effortless::pattern::{Axis, Order, Pattern, Source, Target, Transformer};
use game::effortless::shape::{Feature, Features, Hit, MODES};
use game::effortless::{Build, MAX_VOLUME, Reverted, Snapshot, State, Strategy, Summary};
use game::{Action, Game};
use glam::{DVec3, IVec3};
use protocol::{ByteReader, CodecError, CustomPacketPayload, FriendlyByteBuf};
use world::blocks::reg;

/// 图案里最多几个转换器、一个随机器最多几种物品、一条名字最多几个字符。
const MAX_PARTS: usize = 256;
const MAX_NAME: usize = 256;
/// 剪贴板的格子离第一下最多多远；阵列一步最多多远（再远也不会是加载着的，截到这里，免得乘起来溢出）。
const MAX_SPAN: i32 = 100_000;

const STATES: [State; 6] = [State::Idle, State::Break, State::Place, State::Interact, State::Copy, State::Paste];
const STRATEGIES: [Strategy; 4] = [Strategy::Disabled, Strategy::BlocksAndAir, Strategy::BlocksOnly, Strategy::OffhandOnly];
const AXES: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];
const SOURCES: [Source; 4] = [Source::Inventory, Source::Hotbar, Source::Hands, Source::Customize];
const FEATURES: [Feature; 7] =
    [Feature::CircleStart, Feature::CubeFilling, Feature::PlaneFacing, Feature::PlaneFilling, Feature::PlaneLength, Feature::LineDirection, Feature::RaisedEdge];

#[derive(Clone, Debug)]
pub enum BuildAct {
    Build(Box<Build>),
    History { redo: bool, strategy: Strategy, reserved: u16, shift: bool },
}

/// 客户端发的一批，带着他这时的朝向：放出来的方块朝哪看它，和右键一样不能等移动包。
#[derive(Clone, Debug)]
pub struct BuildPayload {
    pub y_rot: f32,
    pub x_rot: f32,
    pub act: BuildAct,
}

impl CustomPacketPayload for BuildPayload {
    const ID: &'static str = "effortless:build";
}

/// 撤销、重做的结果。
#[derive(Clone, Debug)]
pub struct RevertedPayload(pub Reverted);

impl CustomPacketPayload for RevertedPayload {
    const ID: &'static str = "effortless:reverted";
}

/// 替他做。返回要回给他的。
pub(crate) fn run(g: &mut Game, w: &mut impl EditWorld, p: BuildPayload) -> Option<Reverted> {
    play::look(&mut g.player, p.y_rot, p.x_rot);
    let (action, redo) = match p.act {
        BuildAct::Build(b) => (Action::Build(b), None),
        BuildAct::History { redo, strategy, reserved, shift } => (Action::BuildHistory { redo, strategy, reserved, shift }, Some(redo)),
    };
    // 死了、睡着的不做
    g.act(play::accept(g, action, 0.0, &*w)?, w);
    let built = g.built.take();
    redo.map(|redo| Reverted { redo, what: built.map(|b| Summary::of(&b, &g.player)) })
}

pub(crate) fn write(o: &mut FriendlyByteBuf, p: &BuildPayload) -> Result<(), CodecError> {
    o.write_float(p.y_rot);
    o.write_float(p.x_rot);
    match &p.act {
        BuildAct::History { redo, strategy, reserved, shift } => {
            o.write_bool(true);
            o.write_bool(*redo);
            write_how(o, *strategy, *reserved, *shift);
        }
        BuildAct::Build(b) => {
            o.write_bool(false);
            write_how(o, b.strategy, b.reserved, b.shift);
            o.write_byte(index(&STATES, b.state));
            o.write_byte(b.mode.index() as u8);
            FEATURES.iter().for_each(|&f| o.write_byte(b.features.get(f)));
            o.write_long(b.seed);
            o.write_count(b.hits.len())?;
            for h in &b.hits {
                write_cell(o, h.pos);
                write_cell(o, h.face);
                h.point.to_array().into_iter().for_each(|x| o.write_double(x));
                o.write_bool(h.inside);
            }
            o.write_bool(b.pattern.enabled);
            // 没开的图案不起作用，只有体积照原版乘上它（见 `Plan::volume`），所以照样带着
            o.write_count(b.pattern.transformers.len())?;
            b.pattern.transformers.iter().try_for_each(|t| write_transformer(o, t))?;
            write_snapshot(o, &b.snapshot)?;
        }
    }
    Ok(())
}

pub(crate) fn read(i: &mut ByteReader) -> Result<BuildPayload, CodecError> {
    let (y_rot, x_rot) = (i.read_float()?, i.read_float()?);
    if !(y_rot.is_finite() && x_rot.is_finite()) {
        return Err(CodecError::new("朝向不是有限数"));
    }
    let act = if i.read_bool()? {
        let redo = i.read_bool()?;
        let (strategy, reserved, shift) = read_how(i)?;
        BuildAct::History { redo, strategy, reserved, shift }
    } else {
        let (strategy, reserved, shift) = read_how(i)?;
        let (state, mode) = (pick(&STATES, i)?, pick(&MODES, i)?);
        let mut features = Features::default();
        for f in FEATURES {
            features.set(f, i.read_byte()?);
        }
        let seed = i.read_long()?;
        let hits = (0..i.read_count_max(mode.clicks())?).map(|_| read_hit(i)).collect::<Result<_, _>>()?;
        let enabled = i.read_bool()?;
        let transformers = (0..i.read_count_max(MAX_PARTS)?).map(|_| read_transformer(i)).collect::<Result<_, _>>()?;
        BuildAct::Build(Box::new(Build { state, mode, features, hits, pattern: Pattern { enabled, transformers }, snapshot: read_snapshot(i)?, seed, strategy, reserved, shift }))
    };
    Ok(BuildPayload { y_rot, x_rot, act })
}

pub(crate) fn write_reverted(o: &mut FriendlyByteBuf, p: &RevertedPayload) -> Result<(), CodecError> {
    o.write_bool(p.0.redo);
    o.write_bool(p.0.what.is_some());
    if let Some(s) = &p.0.what {
        o.write_byte(index(&STATES, s.state));
        o.write_var_int(s.affected as i32);
        o.write_bool(s.broke);
        o.write_double(s.distance);
        o.write_count(s.sounds.len())?;
        for &(kind, id, n) in &s.sounds {
            o.write_byte(kind as u8);
            o.write_utf(&world::name_of(id))?;
            o.write_var_int(n as i32);
        }
    }
    Ok(())
}

pub(crate) fn read_reverted(i: &mut ByteReader) -> Result<RevertedPayload, CodecError> {
    let redo = i.read_bool()?;
    if !i.read_bool()? {
        return Ok(RevertedPayload(Reverted { redo, what: None }));
    }
    let (state, affected, broke, distance) = (pick(&STATES, i)?, i.read_var_int()?.max(0) as usize, i.read_bool()?, i.read_double()?);
    let mut sounds = Vec::new();
    for _ in 0..i.read_count_max(MAX_PARTS)? {
        let (kind, name, n) = (i.read_byte()? as usize, i.read_utf_max(MAX_NAME)?, i.read_var_int()?.max(0) as u32);
        // 这边没有的方块不响
        if let Some(id) = reg().parse(&name).filter(|_| kind <= 4) {
            sounds.push((kind, id, n));
        }
    }
    Ok(RevertedPayload(Reverted { redo, what: Some(Summary { state, affected, broke, distance, sounds }) }))
}

fn index<T: PartialEq>(all: &[T], v: T) -> u8 {
    all.iter().position(|x| *x == v).unwrap_or(0) as u8
}

fn pick<T: Copy>(all: &[T], i: &mut ByteReader) -> Result<T, CodecError> {
    let n = i.read_byte()?;
    all.get(n as usize).copied().ok_or_else(|| CodecError(format!("没有第 {n} 种")))
}

fn write_how(o: &mut FriendlyByteBuf, strategy: Strategy, reserved: u16, shift: bool) {
    o.write_byte(index(&STRATEGIES, strategy));
    o.write_var_int(reserved as i32);
    o.write_bool(shift);
}

fn read_how(i: &mut ByteReader) -> Result<(Strategy, u16, bool), CodecError> {
    Ok((pick(&STRATEGIES, i)?, i.read_var_int()?.clamp(0, u16::MAX as i32) as u16, i.read_bool()?))
}

fn write_cell(o: &mut FriendlyByteBuf, p: IVec3) {
    p.to_array().into_iter().for_each(|x| o.write_int(x));
}

fn read_cell(i: &mut ByteReader) -> Result<IVec3, CodecError> {
    Ok(IVec3::new(i.read_int()?, i.read_int()?, i.read_int()?))
}

fn within(p: IVec3, max: u32) -> bool {
    p.to_array().iter().all(|x| x.unsigned_abs() <= max)
}

fn number(i: &mut ByteReader) -> Result<f64, CodecError> {
    let x = i.read_double()?;
    if x.is_finite() { Ok(x) } else { Err(CodecError::new("不是有限数")) }
}

fn read_hit(i: &mut ByteReader) -> Result<Hit, CodecError> {
    let (pos, face) = (read_cell(i)?, read_cell(i)?);
    if !within(pos, 30_000_000) || face.to_array().iter().map(|x| x.unsigned_abs() as u64).sum::<u64>() != 1 {
        return Err(CodecError::new("点中的格子不对"));
    }
    Ok(Hit { pos, face, point: DVec3::new(number(i)?, number(i)?, number(i)?), inside: i.read_bool()? })
}

fn write_transformer(o: &mut FriendlyByteBuf, t: &Transformer) -> Result<(), CodecError> {
    // 名字只给自己看，不发
    match t {
        Transformer::Mirror { position, axis, size, .. } => {
            o.write_byte(0);
            position.iter().for_each(|x| o.write_double(*x));
            o.write_byte(index(&AXES, *axis));
            o.write_int(*size);
        }
        Transformer::Array { offset, count, .. } => {
            o.write_byte(1);
            offset.iter().for_each(|x| o.write_int(*x));
            o.write_int(*count);
        }
        Transformer::Radial { position, axis, slices, radius, length, .. } => {
            o.write_byte(2);
            position.iter().for_each(|x| o.write_double(*x));
            o.write_byte(index(&AXES, *axis));
            [slices, radius, length].into_iter().for_each(|x| o.write_int(*x));
        }
        Transformer::Randomizer { order, target, source, chances, .. } => {
            o.write_byte(3);
            o.write_bool(*order == Order::Random);
            o.write_bool(*target == Target::Group);
            o.write_byte(index(&SOURCES, *source));
            o.write_count(chances.len())?;
            for (item, n) in chances {
                o.write_utf_max(item, MAX_NAME)?;
                o.write_byte(*n);
            }
        }
    }
    Ok(())
}

fn read_transformer(i: &mut ByteReader) -> Result<Transformer, CodecError> {
    let name = String::new();
    Ok(match i.read_byte()? {
        0 => Transformer::Mirror { name, position: [number(i)?, number(i)?, number(i)?], axis: pick(&AXES, i)?, size: i.read_int()? },
        1 => {
            let offset = read_cell(i)?.clamp(IVec3::splat(-MAX_SPAN), IVec3::splat(MAX_SPAN)).to_array();
            Transformer::Array { name, offset, count: i.read_int()? }
        }
        2 => Transformer::Radial { name, position: [number(i)?, number(i)?, number(i)?], axis: pick(&AXES, i)?, slices: i.read_int()?, radius: i.read_int()?, length: i.read_int()? },
        3 => {
            let order = if i.read_bool()? { Order::Random } else { Order::Sequence };
            let target = if i.read_bool()? { Target::Group } else { Target::Single };
            let source = pick(&SOURCES, i)?;
            let chances = (0..i.read_count_max(MAX_PARTS)?).map(|_| Ok((i.read_utf_max(MAX_NAME)?, i.read_byte()?))).collect::<Result<_, CodecError>>()?;
            Transformer::Randomizer { name, order, target, source, chances }
        }
        n => return Err(CodecError(format!("没有编号是 {n} 的转换器"))),
    })
}

/// 方块按名字发：先列用到的几种，每格写位置和第几种。次序照原来的，放的先后就一样。
fn write_snapshot(o: &mut FriendlyByteBuf, s: &Snapshot) -> Result<(), CodecError> {
    let mut kinds: Vec<world::BlockId> = s.ids.iter().map(|c| c.1).collect();
    kinds.sort_unstable();
    kinds.dedup();
    o.write_count(kinds.len())?;
    kinds.iter().try_for_each(|&id| o.write_utf_max(&world::name_of(id), MAX_NAME * 4))?;
    o.write_count(s.ids.len())?;
    for (pos, id) in &s.ids {
        write_cell(o, *pos);
        o.write_var_int(kinds.binary_search(id).unwrap_or(0) as i32);
    }
    Ok(())
}

fn read_snapshot(i: &mut ByteReader) -> Result<Snapshot, CodecError> {
    // 服务端没有的、只是物品的：那几格不放
    let block = |name: &str| reg().parse(name).filter(|&id| reg().as_block(id).is_some());
    let kinds: Vec<_> = (0..i.read_count_max(MAX_VOLUME as usize)?).map(|_| Ok(block(&i.read_utf_max(MAX_NAME * 4)?))).collect::<Result<_, CodecError>>()?;
    let mut ids = Vec::new();
    for _ in 0..i.read_count_max(MAX_VOLUME as usize)? {
        let (pos, kind) = (read_cell(i)?, i.read_var_int()?);
        if !within(pos, MAX_SPAN as u32) {
            return Err(CodecError::new("剪贴板里的格子太远"));
        }
        let id = usize::try_from(kind).ok().and_then(|k| kinds.get(k)).ok_or_else(|| CodecError::new("剪贴板里没有这一种方块"))?;
        ids.extend(id.map(|id| (pos, id)));
    }
    Ok(Snapshot { ids, ..Snapshot::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use game::effortless::pattern::default_transformers;
    use game::effortless::shape::Mode;

    fn one() -> Build {
        let id = |n: &str| reg().parse(n).unwrap();
        let mut features = Features::default();
        FEATURES.iter().for_each(|&f| features.set(f, 1));
        Build {
            state: State::Paste,
            mode: Mode::Cuboid,
            features,
            hits: vec![Hit { pos: IVec3::new(-5, 70, 30_000_000), face: IVec3::NEG_Y, point: DVec3::new(-4.5, 70.0, 3e7), inside: true }],
            pattern: Pattern { enabled: true, transformers: default_transformers() },
            snapshot: Snapshot { ids: vec![(IVec3::new(3, -2, 1), id("oak_stairs[facing=west]")), (IVec3::ZERO, id("stone")), (IVec3::X, id("stone"))], ..Snapshot::default() },
            seed: i64::MIN,
            strategy: Strategy::OffhandOnly,
            reserved: 32,
            shift: true,
        }
    }

    fn there_and_back(b: Build) -> Result<BuildPayload, CodecError> {
        let mut out = FriendlyByteBuf::new();
        write(&mut out, &BuildPayload { y_rot: -90.0, x_rot: 45.0, act: BuildAct::Build(Box::new(b)) })?;
        let bytes = out.into_vec();
        let mut input = ByteReader::new(&bytes);
        let back = read(&mut input)?;
        assert_eq!(input.remaining(), 0, "读完了");
        Ok(back)
    }

    // mod-payloads / 轻松建造的动作走消息（来回一样；转换器的名字不发）
    #[test]
    fn 一批来回一样() {
        let mut want = one();
        for t in &mut want.pattern.transformers {
            let (Transformer::Mirror { name, .. } | Transformer::Array { name, .. } | Transformer::Radial { name, .. } | Transformer::Randomizer { name, .. }) = t;
            name.clear();
        }
        let back = there_and_back(one()).unwrap_or_else(|e| panic!("{}", e.0));
        assert_eq!(format!("{back:?}"), format!("{:?}", BuildPayload { y_rot: -90.0, x_rot: 45.0, act: BuildAct::Build(Box::new(want)) }));
    }

    // mod-payloads / 轻松建造的动作走消息（不对的断开）
    #[test]
    fn 不对的一批读不出来() {
        let bad = |f: &dyn Fn(&mut Build)| {
            let mut b = one();
            f(&mut b);
            assert!(there_and_back(b).is_err());
        };
        bad(&|b| b.hits[0].point.x = f64::NAN);
        bad(&|b| b.hits[0].pos.x = i32::MIN);
        bad(&|b| b.hits[0].face = IVec3::ZERO);
        bad(&|b| b.hits = vec![b.hits[0]; Mode::Cuboid.clicks() + 1]);
        bad(&|b| b.snapshot.ids[0].0.y = i32::MIN);
        bad(&|b| b.snapshot.ids = vec![b.snapshot.ids[0]; MAX_VOLUME as usize + 1]);
        bad(&|b| b.pattern.transformers = vec![Transformer::array(); MAX_PARTS + 1]);
    }

    // mod-payloads / 轻松建造的动作走消息 / 联机撤销和重做（结果来回一样）
    #[test]
    fn 结果来回一样() {
        let some = Summary { state: State::Break, affected: 9, broke: true, distance: 2.5, sounds: vec![(2, reg().parse("stone").unwrap(), 7)] };
        for r in [Reverted { redo: true, what: Some(some) }, Reverted { redo: false, what: None }] {
            let mut out = FriendlyByteBuf::new();
            write_reverted(&mut out, &RevertedPayload(r.clone())).unwrap_or_else(|e| panic!("{}", e.0));
            let bytes = out.into_vec();
            assert_eq!(read_reverted(&mut ByteReader::new(&bytes)).unwrap_or_else(|e| panic!("{}", e.0)).0, r);
        }
    }
}
