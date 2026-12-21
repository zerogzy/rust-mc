//! 图案（Pattern）：一串转换器，把一次建造的每个格子复制到别处或换东西。
//! 照 Effortless 的 building/pattern：镜像 MirrorTransformer、阵列 ArrayTransformer、径向 RadialTransformer、
//! 物品随机器 ItemRandomizer（Producer 的顺序 / 随机两种取法）。方块状态跟着转用 RotateContext / MirrorContext 的规则。

use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use world::BlockId;
use world::blocks::reg;
use world::turn::{mirror_state, rotate_state};

/// 一个要做的格子（BlockOperation）：在哪、点击信息（BlockInteraction：点中的面、点在哪——世界坐标）、做什么。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Op {
    pub pos: IVec3,
    /// 点中的面（法向）。
    pub face: IVec3,
    /// 点在哪（世界坐标，原版 BlockInteraction.position）。
    pub at: DVec3,
    pub inside: bool,
    pub what: What,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    /// BlockStateUpdateOperation：变成这个状态（AIR = 拆掉；None = 算不出来，原版 null → 失败）。
    Update(Option<BlockId>),
    /// BlockInteractOperation：拿手里的东西右键。
    Interact,
    /// BlockStateCopyOperation：记下这格。
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Axis {
    X,
    #[default]
    Y,
    Z,
}

impl Axis {
    pub fn i(self) -> usize {
        self as usize
    }
    pub fn next(self) -> Axis {
        [Axis::Y, Axis::Z, Axis::X][self as usize]
    }
    pub fn name(self) -> &'static str {
        ["X", "Y", "Z"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Order {
    #[default]
    Sequence,
    Random,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Target {
    #[default]
    Single,
    Group,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Source {
    Inventory,
    Hotbar,
    Hands,
    #[default]
    Customize,
}

impl Source {
    pub fn name(self) -> &'static str {
        ["inventory", "hotbar", "hands", "customize"][self as usize]
    }
    pub fn next(self) -> Source {
        [Source::Hotbar, Source::Hands, Source::Customize, Source::Inventory][self as usize]
    }
}

/// 转换器。物品存名字（存档换了编号也认得）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Transformer {
    Mirror { name: String, position: [f64; 3], axis: Axis, size: i32 },
    Array { name: String, offset: [i32; 3], count: i32 },
    Radial { name: String, position: [f64; 3], axis: Axis, slices: i32, radius: i32, length: i32 },
    Randomizer { name: String, order: Order, target: Target, source: Source, chances: Vec<(String, u8)> },
}

impl Transformer {
    pub fn mirror(axis: Axis) -> Self {
        Transformer::Mirror { name: String::new(), position: [0.0; 3], axis, size: 16 }
    }
    pub fn array() -> Self {
        Transformer::Array { name: String::new(), offset: [1, 1, 1], count: 4 }
    }
    pub fn radial() -> Self {
        Transformer::Radial { name: String::new(), position: [0.0; 3], axis: Axis::Y, slices: 4, radius: 16, length: 128 }
    }
    pub fn randomizer() -> Self {
        Transformer::Randomizer { name: String::new(), order: Order::Sequence, target: Target::Single, source: Source::Customize, chances: Vec::new() }
    }

    /// 类别（effortless.transformer.<这个>）。
    pub fn kind(&self) -> &'static str {
        match self {
            Transformer::Mirror { .. } => "mirror",
            Transformer::Array { .. } => "array",
            Transformer::Radial { .. } => "radial",
            Transformer::Randomizer { .. } => "randomizer",
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Transformer::Mirror { name, .. } | Transformer::Array { name, .. } | Transformer::Radial { name, .. } | Transformer::Randomizer { name, .. } => name,
        }
    }

    /// 显示的名字：起了名用名字，没起名按种类（getName）。
    pub fn title(&self, tr: &dyn Fn(&str) -> String) -> String {
        if self.name().starts_with("effortless.") {
            return tr(self.name());
        }
        if !self.name().is_empty() {
            return self.name().to_string();
        }
        match self {
            Transformer::Randomizer { order, source, chances, .. } => {
                let o = if *order == Order::Random { "random" } else { "sequence" };
                let s = match source {
                    Source::Customize if chances.is_empty() => return tr("effortless.transformer.randomizer.item.empty"),
                    Source::Customize => "customized",
                    s => s.name(),
                };
                tr(&format!("effortless.transformer.randomizer.item.{o}_{s}"))
            }
            t => tr(&format!("effortless.transformer.{}.no_name", t.kind())),
        }
    }

    /// 说明行（getDescriptions）。
    pub fn lines(&self, item_name: &dyn Fn(&str) -> String) -> Vec<String> {
        let p = |v: &[f64; 3]| format!("Position {} {} {}", v[0], v[1], v[2]);
        match self {
            Transformer::Mirror { position, axis, size, .. } => vec![p(position), format!("Axis {}", axis.name()), format!("Size {size}")],
            Transformer::Array { offset, count, .. } => vec![format!("Offset {} {} {}", offset[0], offset[1], offset[2]), format!("Count {count}")],
            Transformer::Radial { position, slices, radius, length, .. } => vec![p(position), format!("Slices {slices}"), format!("Radius {radius}"), format!("Length {length}")],
            Transformer::Randomizer { chances, .. } => chances.iter().map(|(n, c)| format!("{} x{c}", item_name(n))).collect(),
        }
    }

    /// 能不能用（isValid）。
    pub fn valid(&self) -> bool {
        let pos_ok = |p: &[f64; 3]| p.iter().all(|v| v.abs() <= 30_000_000.0);
        match self {
            Transformer::Mirror { position, size, .. } => pos_ok(position) && (1..=1024).contains(size),
            Transformer::Array { count, .. } => (1..=32767).contains(count),
            Transformer::Radial { position, slices, radius, .. } => pos_ok(position) && (2..=2880).contains(slices) && (1..=1024).contains(radius),
            Transformer::Randomizer { source, chances, .. } => *source != Source::Customize || !chances.is_empty(),
        }
    }

    /// 体积乘几倍（volumeMultiplier）。
    pub fn multiplier(&self) -> f32 {
        match self {
            Transformer::Mirror { .. } => 2.0,
            Transformer::Array { count, .. } => *count as f32,
            Transformer::Radial { slices, .. } => *slices as f32,
            Transformer::Randomizer { .. } => 1.0,
        }
    }
}

/// 图案（Pattern）：开没开、一串转换器。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Pattern {
    pub enabled: bool,
    pub transformers: Vec<Transformer>,
}

impl Pattern {
    /// volumeMultiplier：原版不管开没开、有没有效都乘上。
    pub fn multiplier(&self) -> f32 {
        self.transformers.iter().map(|t| t.multiplier()).product()
    }
}

/// 自带的转换器预设（Transformer.getDefaultTransformers）：阵列、三个镜像、径向、物品随机器。
pub fn default_transformers() -> Vec<Transformer> {
    let mut out = vec![Transformer::array(), Transformer::mirror(Axis::X), Transformer::mirror(Axis::Y), Transformer::mirror(Axis::Z), Transformer::radial()];
    out.extend(randomizer_presets());
    out
}

/// 物品随机器预设（ItemRandomizer.getDefaultItemRandomizers）。
pub fn randomizer_presets() -> Vec<Transformer> {
    let colors = ["white", "light_gray", "gray", "black", "brown", "red", "orange", "yellow", "lime", "green", "cyan", "light_blue", "blue", "purple", "magenta", "pink"];
    let mk = |key: &str, order: Order, items: Vec<String>| Transformer::Randomizer {
        name: format!("effortless.transformer.randomizer.item.example.{key}"),
        order,
        target: Target::Single,
        source: Source::Customize,
        chances: items.into_iter().map(|n| (n, 1)).collect(),
    };
    let src = |key: &str, s| Transformer::Randomizer {
        name: format!("effortless.transformer.randomizer.item.{key}"),
        order: Order::Random,
        target: Target::Single,
        source: s,
        chances: Vec::new(),
    };
    let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let ores = ["coal", "copper", "lapis", "iron", "redstone", "gold", "diamond", "emerald"];
    let mut out = vec![
        Transformer::randomizer(),
        src("random_inventory", Source::Inventory),
        src("random_hotbar", Source::Hotbar),
        src("random_hands", Source::Hands),
        mk("variant_cobblestone", Order::Random, v(&["cobblestone", "mossy_cobblestone"])),
        mk("variant_stone_brick", Order::Random, v(&["stone_bricks", "mossy_stone_bricks", "cracked_stone_bricks"])),
        mk("all_ores", Order::Random, ores.iter().map(|o| format!("{o}_ore")).collect()),
        mk("all_deepslate_ores", Order::Random, ores.iter().map(|o| format!("deepslate_{o}_ore")).collect()),
    ];
    for (key, suffix) in [
        ("colorful_carpet", "carpet"),
        ("colorful_concrete", "concrete"),
        ("colorful_concrete_powder", "concrete_powder"),
        ("colorful_wool", "wool"),
        ("colorful_stained_glass", "stained_glass"),
        ("colorful_stained_glass_pane", "stained_glass_pane"),
        ("colorful_terracotta", "terracotta"),
        ("colorful_glazed_terracotta", "glazed_terracotta"),
        ("colorful_shulker_box", "shulker_box"),
        ("colorful_bed", "bed"),
        ("colorful_banner", "banner"),
    ] {
        let items = colors.iter().map(|c| format!("{c}_{suffix}")).filter(|n| reg().item(n).is_some()).collect();
        out.push(mk(key, Order::Sequence, items));
    }
    out
}


// ---------------- 位置怎么变（MirrorContext / RotateContext / MoveContext） ----------------

fn mirror_vec(v: DVec3, c: DVec3, axis: Axis) -> DVec3 {
    let mut o = v;
    let i = axis.i();
    o[i] = c[i] + (c[i] - v[i]);
    o
}

/// Vector3d.rotX / rotY / rotZ。
pub fn rot(v: DVec3, axis: Axis, a: f64) -> DVec3 {
    let (s, c) = a.sin_cos();
    match axis {
        Axis::X => DVec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c),
        Axis::Y => DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s),
        Axis::Z => DVec3::new(v.x * c - v.y * s, v.y * c + v.x * s, v.z),
    }
}

/// RotateContext.rotateBlockState 的四段：方块状态顺时针转几下（-1 = 逆时针一下）。
fn quarter_of(angle: f64) -> i32 {
    let a = angle - std::f64::consts::PI;
    if !(-2.3593360828459344..=2.3530528975387552).contains(&a) {
        0
    } else if a < -0.7885397560510381 {
        -1
    } else if a > 0.7822565707438585 {
        1
    } else {
        2
    }
}

/// getClockWise(Axis.Y) 转 n 下；上下不动。
fn cw_face(f: IVec3, n: i32) -> IVec3 {
    if f.y != 0 {
        return f;
    }
    let mut d = f;
    for _ in 0..n.rem_euclid(4) {
        d = IVec3::new(-d.z, 0, d.x);
    }
    d
}

fn center(p: IVec3) -> DVec3 {
    p.as_dvec3() + 0.5
}

/// 一次变换（只对一格）。
#[derive(Clone, Copy)]
enum Geo {
    Move(IVec3),
    Mirror { c: DVec3, size: f64, axis: Axis },
    Rotate { c: DVec3, axis: Axis, angle: f64, radius: f64, length: f64 },
}

impl Geo {
    /// None = EmptyOperation（出了范围）。
    fn apply(self, o: Op) -> Option<Op> {
        match self {
            Geo::Move(d) => Some(Op { pos: o.pos + d, at: o.at + d.as_dvec3(), ..o }),
            Geo::Mirror { c, size, axis } => {
                let m = center(o.pos);
                let (lo, hi) = (c - size, c + size);
                if !(m.cmpge(lo).all() && m.cmplt(hi).all()) {
                    return None;
                }
                let mut face = o.face;
                face[axis.i()] = -face[axis.i()];
                let what = match o.what {
                    What::Update(Some(s)) => What::Update(Some(mirror_state(s, axis.i()))),
                    w => w,
                };
                Some(Op { pos: mirror_vec(m, c, axis).floor().as_ivec3(), face, at: mirror_vec(o.at, c, axis), what, ..o })
            }
            Geo::Rotate { c, axis, angle, radius, length } => {
                let m = center(o.pos);
                let d = m - c;
                let i = axis.i();
                let mut flat = d;
                flat[i] = 0.0;
                if flat.length() > radius || d[i].abs() > length {
                    return None;
                }
                let q = quarter_of(angle);
                let what = match o.what {
                    What::Update(Some(s)) => What::Update(Some(rotate_state(s, q))),
                    w => w,
                };
                Some(Op {
                    pos: (c + rot(d, axis, angle)).floor().as_ivec3(),
                    face: cw_face(o.face, -q),
                    at: c + rot(o.at - c, axis, angle),
                    what,
                    ..o
                })
            }
        }
    }
}

// ---------------- 物品随机器 ----------------

/// java.util.Random（Producer.Unordered 继承它）。
struct JavaRandom(i64);

impl JavaRandom {
    const MUL: i64 = 0x5DEECE66D;
    const MASK: i64 = (1 << 48) - 1;
    fn new(seed: i64) -> Self {
        Self((seed ^ Self::MUL) & Self::MASK)
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(Self::MUL).wrapping_add(0xB)) & Self::MASK;
        (self.0 >> (48 - bits)) as i32
    }
    fn next_int(&mut self, bound: i32) -> i32 {
        if bound & -bound == bound {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }
}

/// Producer.Sequence / Unordered。
pub struct Producer {
    items: Vec<BlockId>,
    consume: bool,
    rng: Option<JavaRandom>,
    index: usize,
}

impl Producer {
    pub fn new(chances: &[(BlockId, u32)], order: Order, seed: i64, consume: bool) -> Self {
        let items = chances.iter().flat_map(|&(id, n)| std::iter::repeat_n(id, n as usize)).collect();
        Self { items, consume, rng: (order == Order::Random).then(|| JavaRandom::new(seed)), index: 0 }
    }
    pub fn next(&mut self) -> Option<BlockId> {
        if self.items.is_empty() {
            return None;
        }
        let n = self.items.len();
        Some(match (&mut self.rng, self.consume) {
            (Some(r), true) => {
                let i = r.next_int(n as i32) as usize;
                self.items.remove(i)
            }
            (Some(r), false) => self.items[r.next_int(n as i32) as usize],
            (None, true) => self.items.remove(0),
            (None, false) => {
                let v = self.items[self.index % n];
                self.index += 1;
                v
            }
        })
    }
}

/// 随机器从哪拿东西：(物品, 几个)。只要方块物品（ItemRandomizer.finalize）。
pub fn chances(source: Source, custom: &[(String, u8)], inv: &crate::inventory::Inventory) -> Vec<(BlockId, u32)> {
    let block = |id: BlockId| reg().as_block(id).is_some();
    let from = |slots: &mut dyn Iterator<Item = &sim::item::Slot>| slots.flatten().filter(|s| block(s.id)).map(|s| (s.id, s.count as u32)).collect();
    match source {
        Source::Inventory => from(&mut inv.items.iter().chain(std::iter::once(&inv.offhand))),
        Source::Hotbar => from(&mut inv.items[..9].iter()),
        Source::Hands => {
            let main = inv.items[inv.selected];
            from(&mut [main, inv.offhand].iter())
        }
        Source::Customize => custom.iter().filter_map(|(n, c)| Some((reg().item(n).filter(|&i| block(i))?, *c as u32))).collect(),
    }
}

// ---------------- 把图案套上去（BatchBuildSession.create） ----------------

/// 一层结果的样子：Deferred（随机器按“组”时每个子项一组）或 Group（镜像出来的，随机器整个只取一次）。
struct Node {
    group: bool,
    children: Vec<Vec<Option<Op>>>,
}

impl Node {
    fn flat(self) -> Vec<Option<Op>> {
        self.children.into_iter().flatten().collect()
    }
}

/// 一层要做什么：手里物品（第 0 层）或者图案里的一个转换器。
enum Layer {
    Geo(Vec<(Geo, Option<Geo>)>, bool),
    Pick { prod: Producer, group: bool },
}

pub struct Build<'a> {
    pub base: &'a [Op],
    /// 放方块（PLACE_BLOCK）：随机器才管事。
    pub placing: bool,
    /// 主手物品（ItemRandomizer.single）。
    pub hand: Option<BlockId>,
    pub seed: i64,
    pub survival: bool,
}

/// 照原版的懒求值：镜像、阵列、径向每复制一份都把里面重新算一遍（里面的随机器接着往下取）。
/// `refactor(物品, 格子)` = BlockItem.getPlacementState（用玩家自己的视线和这一格的点击）。
pub fn apply(p: &Pattern, b: &Build, inv: &crate::inventory::Inventory, refactor: &mut dyn FnMut(BlockId, &Op) -> Option<BlockId>) -> Vec<Op> {
    let mut layers: Vec<Layer> = Vec::new();
    if b.placing {
        layers.push(Layer::Pick { prod: Producer::new(&b.hand.map(|h| vec![(h, 1)]).unwrap_or_default(), Order::Sequence, 0, false), group: false });
    }
    if p.enabled {
        for t in p.transformers.iter().filter(|t| t.valid()) {
            layers.push(match t {
                Transformer::Mirror { position, axis, size, .. } => {
                    let g = Geo::Mirror { c: DVec3::from(*position), size: *size as f64, axis: *axis };
                    Layer::Geo(vec![(g, Some(g)), (g, None)], true)
                }
                Transformer::Array { offset, count, .. } => Layer::Geo((0..*count).map(|i| (Geo::Move(IVec3::from(*offset) * i), None)).collect(), false),
                Transformer::Radial { position, axis, slices, radius, length, .. } => Layer::Geo(
                    (1..=*slices)
                        .map(|i| {
                            let angle = std::f64::consts::TAU / *slices as f64 * (i % *slices) as f64;
                            (Geo::Rotate { c: DVec3::from(*position), axis: *axis, angle, radius: *radius as f64, length: *length as f64 }, None)
                        })
                        .collect(),
                    false,
                ),
                Transformer::Randomizer { order, target, source, chances: custom, .. } => {
                    if !b.placing {
                        continue;
                    }
                    let list = chances(*source, custom, inv);
                    let consume = b.survival && *source != Source::Customize;
                    Layer::Pick { prod: Producer::new(&list, *order, b.seed, consume), group: *target == Target::Group }
                }
            });
        }
    }
    let n = layers.len();
    let top = eval(&mut layers, n, b, refactor);
    let mut seen = world::fast::Set::default();
    top.flat().into_iter().flatten().filter(|o| seen.insert(o.pos)).collect()
}

fn eval(layers: &mut [Layer], k: usize, b: &Build, refactor: &mut dyn FnMut(BlockId, &Op) -> Option<BlockId>) -> Node {
    if k == 0 {
        return Node { group: false, children: b.base.iter().map(|o| vec![Some(*o)]).collect() };
    }
    let (inner, rest) = layers.split_at_mut(k - 1);
    match &mut rest[0] {
        Layer::Geo(copies, group) => {
            let copies = copies.clone();
            let group = *group;
            let children = copies
                .iter()
                .map(|&(g1, g2)| {
                    eval(inner, k - 1, b, refactor)
                        .flat()
                        .into_iter()
                        .map(|o| {
                            let o = g1.apply(o?)?;
                            match g2 {
                                Some(g) => g.apply(o),
                                None => Some(o),
                            }
                        })
                        .collect()
                })
                .collect();
            Node { group, children }
        }
        Layer::Pick { .. } => {
            let node = eval(inner, k - 1, b, refactor);
            let Layer::Pick { prod, group } = &mut layers[k - 1] else { unreachable!() };
            let mut set = |o: &mut Option<Op>, item: Option<BlockId>| {
                if let Some(op) = o {
                    op.what = What::Update(item.and_then(|i| refactor(i, op)));
                }
            };
            if node.group {
                // 镜像出来的 GroupOperation 不是 Deferred：整个只取一次
                let item = prod.next();
                let mut all = node.flat();
                for o in &mut all {
                    set(o, item);
                }
                return Node { group: false, children: vec![all] };
            }
            let mut children = node.children;
            for c in &mut children {
                if *group {
                    let item = prod.next();
                    for o in c.iter_mut() {
                        set(o, item);
                    }
                } else {
                    for o in c.iter_mut() {
                        let item = prod.next();
                        set(o, item);
                    }
                }
            }
            Node { group: false, children }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(p: IVec3) -> Op {
        Op { pos: p, face: IVec3::Y, at: p.as_dvec3() + 0.5, inside: false, what: What::Update(Some(world::AIR)) }
    }

    fn run(p: &Pattern, base: &[Op]) -> Vec<Op> {
        let inv = crate::inventory::Inventory::default();
        let b = Build { base, placing: false, hand: None, seed: 1, survival: false };
        apply(p, &b, &inv, &mut |_, _| None)
    }

    #[test]
    fn mirror_array_radial() {
        let one = |t| Pattern { enabled: true, transformers: vec![t] };
        let out = run(&one(Transformer::Mirror { name: String::new(), position: [0.0, 0.0, 0.0], axis: Axis::X, size: 16 }), &[op(IVec3::new(2, 0, 0))]);
        assert_eq!(out.iter().map(|o| o.pos).collect::<Vec<_>>(), vec![IVec3::new(2, 0, 0), IVec3::new(-3, 0, 0)]);
        assert_eq!(run(&one(Transformer::Array { name: String::new(), offset: [0, 2, 0], count: 3 }), &[op(IVec3::ZERO)]).len(), 3);
        let out = run(&one(Transformer::radial()), &[op(IVec3::new(3, 0, 0))]);
        assert_eq!(out.len(), 4);
        assert!(out.iter().any(|o| o.pos == IVec3::new(-4, 0, -1)));
        // 出了镜像范围的：原来那格也不要
        let out = run(&one(Transformer::Mirror { name: String::new(), position: [0.0, 0.0, 0.0], axis: Axis::X, size: 1 }), &[op(IVec3::new(2, 0, 0))]);
        assert!(out.is_empty());
    }

    #[test]
    fn java_random_matches() {
        // new Random(42).nextInt(10) 连着三次 = 0, 3, 8
        let mut r = JavaRandom::new(42);
        assert_eq!([r.next_int(10), r.next_int(10), r.next_int(10)], [0, 3, 8]);
    }
}
