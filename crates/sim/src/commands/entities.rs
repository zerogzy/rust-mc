//! 命令实体（`marker`、展示实体、`interaction`）、掉落物的样子、UUID、引擎没有对应东西的 NBT 键
//! （openspec 变更 commands-entity-data design.md D1、D2、D3）。照原版 26.3 `world/entity/{Display,Interaction,Marker}`、
//! `util/Mth.createInsecureUUID`、`core/UUIDUtil.createOfflinePlayerUUID`。

use super::entity::EntityId;
use super::nbt::{Compound, Tag};
use super::{Commands, Host};
use crate::item::Stack;
use glam::{DVec3, Mat4, Quat, Vec3};
use std::collections::HashSet;
use world::BlockId;

/// 一个掉落物（`ItemEntity`）在命令眼里的样子。宿主负责和真的掉落物互相换。
#[derive(Clone, Debug, PartialEq)]
pub struct ItemView {
    pub id: u32,
    pub pos: DVec3,
    pub vel: DVec3,
    pub stack: Stack,
    pub age: u32,
    pub pickup_delay: u32,
    pub on_ground: bool,
}

/// 命令实体的种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThingKind {
    Marker,
    ItemDisplay,
    BlockDisplay,
    TextDisplay,
    Interaction,
}

impl ThingKind {
    pub const ALL: [ThingKind; 5] = [ThingKind::Marker, ThingKind::ItemDisplay, ThingKind::BlockDisplay, ThingKind::TextDisplay, ThingKind::Interaction];

    pub fn id(self) -> &'static str {
        match self {
            ThingKind::Marker => "minecraft:marker",
            ThingKind::ItemDisplay => "minecraft:item_display",
            ThingKind::BlockDisplay => "minecraft:block_display",
            ThingKind::TextDisplay => "minecraft:text_display",
            ThingKind::Interaction => "minecraft:interaction",
        }
    }

    fn display(self) -> bool {
        matches!(self, ThingKind::ItemDisplay | ThingKind::BlockDisplay | ThingKind::TextDisplay)
    }
}

/// 一个键该是什么值。
#[derive(Clone, Copy)]
enum Val {
    Int,
    Float,
    Byte,
    Bool,
    Enum(&'static [&'static str]),
    /// 文字组件：字符串、列表、复合都行。
    Text,
    Compound,
    /// 方块状态。
    Block,
    Transformation,
    /// `Interaction.PlayerAction`
    Action,
}

const BILLBOARD: &[&str] = &["fixed", "vertical", "horizontal", "center"];
const ITEM_DISPLAY: &[&str] =
    &["none", "thirdperson_lefthand", "thirdperson_righthand", "firstperson_lefthand", "firstperson_righthand", "head", "gui", "ground", "fixed", "on_shelf"];
const ALIGN: &[&str] = &["center", "left", "right"];

fn floats(v: &[f32]) -> Tag {
    Tag::List(v.iter().map(|x| Tag::Float(*x)).collect())
}

/// `Transformation.IDENTITY` 的写法。
fn identity() -> Tag {
    Tag::Compound(Compound::from([
        ("translation".to_string(), floats(&[0.0; 3])),
        ("left_rotation".to_string(), floats(&[0.0, 0.0, 0.0, 1.0])),
        ("scale".to_string(), floats(&[1.0; 3])),
        ("right_rotation".to_string(), floats(&[0.0, 0.0, 0.0, 1.0])),
    ]))
}

/// 这种实体自己的键、该是什么值、不写时是什么（None = 不写就没有这个键）。
fn keys(kind: ThingKind) -> Vec<(&'static str, Val, Option<Tag>)> {
    let mut v: Vec<(&'static str, Val, Option<Tag>)> = Vec::new();
    if kind.display() {
        v.extend([
            ("transformation", Val::Transformation, Some(identity())),
            ("billboard", Val::Enum(BILLBOARD), Some(Tag::String("fixed".into()))),
            ("interpolation_duration", Val::Int, Some(Tag::Int(0))),
            ("teleport_duration", Val::Int, Some(Tag::Int(0))),
            ("view_range", Val::Float, Some(Tag::Float(1.0))),
            ("shadow_radius", Val::Float, Some(Tag::Float(0.0))),
            ("shadow_strength", Val::Float, Some(Tag::Float(1.0))),
            ("width", Val::Float, Some(Tag::Float(0.0))),
            ("height", Val::Float, Some(Tag::Float(0.0))),
            ("glow_color_override", Val::Int, Some(Tag::Int(-1))),
            ("brightness", Val::Compound, None),
        ]);
    }
    match kind {
        ThingKind::Marker => {}
        ThingKind::BlockDisplay => {
            v.push(("block_state", Val::Block, Some(Tag::String("minecraft:air".into()))));
        }
        ThingKind::ItemDisplay => {
            v.push(("item", Val::Compound, None));
            v.push(("item_display", Val::Enum(ITEM_DISPLAY), Some(Tag::String("none".into()))));
        }
        ThingKind::TextDisplay => v.extend([
            ("text", Val::Text, Some(Tag::String(String::new()))),
            ("line_width", Val::Int, Some(Tag::Int(200))),
            ("background", Val::Int, Some(Tag::Int(0x4000_0000))),
            ("text_opacity", Val::Byte, Some(Tag::Byte(-1))),
            ("shadow", Val::Bool, Some(Tag::Byte(0))),
            ("see_through", Val::Bool, Some(Tag::Byte(0))),
            ("default_background", Val::Bool, Some(Tag::Byte(0))),
            ("alignment", Val::Enum(ALIGN), Some(Tag::String("center".into()))),
        ]),
        ThingKind::Interaction => v.extend([
            ("width", Val::Float, Some(Tag::Float(1.0))),
            ("height", Val::Float, Some(Tag::Float(1.0))),
            ("attack", Val::Action, None),
            ("interaction", Val::Action, None),
            ("response", Val::Bool, Some(Tag::Byte(0))),
        ]),
    }
    v
}

fn numbers(t: &Tag, n: usize) -> Option<Vec<f32>> {
    let len = t.collection_len()?;
    (len == n).then(|| (0..n).filter_map(|i| t.element(i)?.as_f64().map(|v| v as f32)).collect::<Vec<_>>()).filter(|v| v.len() == n)
}

/// 旋转：四元数 `[x,y,z,w]`，或者 `{angle, axis}`（`ExtraCodecs.QUATERNIONF`）。
fn rotation(t: &Tag) -> Option<[f32; 4]> {
    if let Some(v) = numbers(t, 4) {
        return Some([v[0], v[1], v[2], v[3]]);
    }
    let c = t.as_compound()?;
    let angle = c.get("angle")?.as_f64()? as f32;
    let axis = numbers(c.get("axis")?, 3)?;
    Some(Quat::from_axis_angle(Vec3::new(axis[0], axis[1], axis[2]).normalize_or_zero(), angle).to_array())
}

/// `Transformation.EXTENDED_CODEC`：拆开的四项，或者 16 个数的矩阵（按行）。写成拆开的。
fn transformation(t: &Tag) -> Option<Tag> {
    let parts = |tr: [f32; 3], l: [f32; 4], s: [f32; 3], r: [f32; 4]| {
        Tag::Compound(Compound::from([
            ("translation".to_string(), floats(&tr)),
            ("left_rotation".to_string(), floats(&l)),
            ("scale".to_string(), floats(&s)),
            ("right_rotation".to_string(), floats(&r)),
        ]))
    };
    if let Some(m) = numbers(t, 16) {
        // 文件里按行写，glam 按列存
        let m = Mat4::from_cols_array(&[m[0], m[4], m[8], m[12], m[1], m[5], m[9], m[13], m[2], m[6], m[10], m[14], m[3], m[7], m[11], m[15]]);
        let (s, q, tr) = m.to_scale_rotation_translation();
        return Some(parts(tr.to_array(), q.to_array(), s.to_array(), [0.0, 0.0, 0.0, 1.0]));
    }
    let c = t.as_compound()?;
    let three = |k: &str| numbers(c.get(k)?, 3).map(|v| [v[0], v[1], v[2]]);
    Some(parts(three("translation")?, rotation(c.get("left_rotation")?)?, three("scale")?, rotation(c.get("right_rotation")?)?))
}

impl Val {
    /// 值合适时变成存的写法；不合适是 None（照原版忽略）。
    fn accept(self, t: &Tag) -> Option<Tag> {
        let num = t.as_f64();
        match self {
            Val::Int => num.map(|v| Tag::Int(v as i32)),
            Val::Float => num.map(|v| Tag::Float(v as f32)),
            Val::Byte => num.map(|v| Tag::Byte(v as i32 as i8)),
            Val::Bool => t.as_bool().map(|v| Tag::Byte(v as i8)),
            Val::Enum(all) => t.as_str().filter(|s| all.contains(s)).map(|s| Tag::String(s.to_string())),
            Val::Text => matches!(t, Tag::String(_) | Tag::List(_) | Tag::Compound(_)).then(|| t.clone()),
            Val::Compound => t.as_compound().map(|_| t.clone()),
            Val::Block => super::block_nbt::tidy_state(t),
            Val::Transformation => transformation(t),
            Val::Action => {
                let c = t.as_compound()?;
                let player = match c.get("player")? {
                    Tag::IntArray(v) if v.len() == 4 => Tag::IntArray(v.clone()),
                    _ => return None,
                };
                let time = Tag::Long(c.get("timestamp")?.as_f64()? as i64);
                Some(Tag::Compound(Compound::from([("player".to_string(), player), ("timestamp".to_string(), time)])))
            }
        }
    }
}

/// 一个命令实体。不动、不碰撞，只有数据。
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub id: u32,
    pub kind: ThingKind,
    pub pos: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    /// 这种实体自己的键（[`keys`]），值的类型已经对好。
    pub data: Compound,
    /// 骑着东西时这一刻挪了多少，画面在两刻之间照它补；没骑着是 0。不存档。
    pub slide: DVec3,
}

impl Thing {
    fn new(id: u32, kind: ThingKind, pos: DVec3) -> Self {
        let mut t = Thing { id, kind, pos, yaw: 0.0, pitch: 0.0, data: Compound::new(), slide: DVec3::ZERO };
        t.load(&Compound::new());
        t
    }

    /// 客户端照收到的做一个，`rot` 是偏航、俯仰。
    pub fn replica(id: u32, kind: ThingKind, pos: DVec3, rot: (f32, f32), data: &Compound) -> Self {
        let mut t = Thing { yaw: rot.0, pitch: rot.1, ..Thing::new(id, kind, pos) };
        t.load(data);
        t
    }

    /// 照种类和 SNBT 做一个命令实体，不放进世界（给画面的测试和预览用）。SNBT 读不懂时全用默认值。
    pub fn from_nbt(kind: ThingKind, pos: DVec3, nbt: &str) -> Self {
        let mut t = Thing::new(0, kind, pos);
        if let Ok(Tag::Compound(c)) = super::snbt::parse(nbt) {
            t.load(&c);
        }
        t
    }

    /// 照 `readAdditionalSaveData`：没写的键回到默认值，类型不对的忽略。返回不认识的键。
    pub(crate) fn load(&mut self, from: &Compound) -> Compound {
        let keys = keys(self.kind);
        self.data.clear();
        for (k, val, default) in &keys {
            let v = from.get(*k).and_then(|t| val.accept(t)).or_else(|| default.clone());
            if let Some(v) = v {
                self.data.insert((*k).to_string(), v);
            }
        }
        // 展示的时长夹在 0..=59（`Display.setPosRotInterpolationDuration`）
        if let Some(Tag::Int(v)) = self.data.get_mut("teleport_duration") {
            *v = (*v).clamp(0, 59);
        }
        if self.data.get("item").is_some_and(|t| t.as_compound().and_then(super::item_nbt::read).is_none()) {
            self.data.remove("item");
        }
        from.iter().filter(|(k, _)| *k != "start_interpolation" && !keys.iter().any(|x| x.0 == *k)).map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    /// 碰撞箱的宽、高：只有 `interaction` 有。
    pub fn size(&self) -> (f64, f64) {
        match self.kind {
            ThingKind::Interaction => (self.float("width") as f64, self.float("height") as f64),
            _ => (0.0, 0.0),
        }
    }

    pub fn float(&self, key: &str) -> f32 {
        self.data.get(key).and_then(Tag::as_f64).unwrap_or(0.0) as f32
    }

    pub fn int(&self, key: &str) -> i32 {
        self.data.get(key).and_then(Tag::as_f64).unwrap_or(0.0) as i32
    }

    pub fn str(&self, key: &str) -> &str {
        self.data.get(key).and_then(Tag::as_str).unwrap_or("")
    }

    /// 变换：先右旋转、再缩放、再左旋转、最后平移（`Transformation.compose`）。
    pub fn matrix(&self) -> Mat4 {
        let Some(c) = self.data.get("transformation").and_then(Tag::as_compound) else { return Mat4::IDENTITY };
        let v3 = |k: &str| c.get(k).and_then(|t| numbers(t, 3)).map_or(Vec3::ZERO, |v| Vec3::new(v[0], v[1], v[2]));
        let q = |k: &str| c.get(k).and_then(|t| numbers(t, 4)).map_or(Quat::IDENTITY, |v| Quat::from_xyzw(v[0], v[1], v[2], v[3]));
        Mat4::from_translation(v3("translation")) * Mat4::from_quat(q("left_rotation")) * Mat4::from_scale(v3("scale")) * Mat4::from_quat(q("right_rotation"))
    }

    /// `block_display` 的方块；引擎没有这种方块是 None。
    pub fn block(&self) -> Option<BlockId> {
        super::block_nbt::state(self.data.get("block_state")?)
    }

    /// `item_display` 的物品。
    pub fn item(&self) -> Option<Stack> {
        super::item_nbt::read(self.data.get("item")?.as_compound()?)
    }

    /// `text_display` 的字和颜色（一种）。
    pub fn text(&self) -> (String, Option<u32>) {
        let mut out = (String::new(), None);
        if let Some(t) = self.data.get("text") {
            flat(t, &mut out);
        }
        out
    }
}

/// 文字组件里写死的字（不解析选择器、分数这些要执行者的内容）和第一个颜色。
pub(crate) fn flat(t: &Tag, out: &mut (String, Option<u32>)) {
    match t {
        Tag::String(s) => out.0.push_str(s),
        Tag::List(l) => l.iter().for_each(|t| flat(t, out)),
        Tag::Compound(c) => {
            if out.1.is_none() {
                out.1 = c.get("color").and_then(Tag::as_str).and_then(super::component::color);
            }
            if let Some(Tag::String(s)) = c.get("text") {
                out.0.push_str(s);
            }
            if let Some(e) = c.get("extra") {
                flat(e, out);
            }
        }
        t => out.0.push_str(&t.as_f64().map_or(String::new(), |v| v.to_string())),
    }
}

// ---------------- UUID ----------------

/// `UUID.toString`
pub fn uuid_text(u: [i32; 4]) -> String {
    let [a, b, c, d] = u.map(|v| v as u32);
    format!("{a:08x}-{:04x}-{:04x}-{:04x}-{:04x}{d:08x}", b >> 16, b & 0xFFFF, c >> 16, c & 0xFFFF)
}

/// UUID 的文字读成四个数；不是 UUID 是 None。
pub fn parse_uuid(s: &str) -> Option<[i32; 4]> {
    super::snbt::uuid(s)?.try_into().ok()
}

/// 128 位的数写成四个（`UUIDUtil.uuidToIntArray`）。
pub(crate) fn split(id: u128) -> [i32; 4] {
    [96, 64, 32, 0].map(|s| (id >> s) as u32 as i32)
}

/// 四个数拼回来。
pub(crate) fn join(u: [i32; 4]) -> u128 {
    u.iter().fold(0, |v, p| v << 32 | *p as u32 as u128)
}

/// `UUIDUtil.createOfflinePlayerUUID`：`UUID.nameUUIDFromBytes("OfflinePlayer:" + 名字)`。
pub fn offline_uuid(name: &str) -> [i32; 4] {
    let mut d = md5(format!("OfflinePlayer:{name}").as_bytes());
    d[6] = d[6] & 0x0F | 0x30;
    d[8] = d[8] & 0x3F | 0x80;
    [0, 4, 8, 12].map(|i| i32::from_be_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]))
}

/// RFC 1321。
fn md5(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11,
        16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32).collect();
    let mut msg = input.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend((input.len() as u64 * 8).to_le_bytes());
    let mut h: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    for chunk in msg.chunks(64) {
        let m: Vec<u32> = chunk.chunks(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        h = [h[0].wrapping_add(a), h[1].wrapping_add(b), h[2].wrapping_add(c), h[3].wrapping_add(d)];
    }
    let mut out = [0; 16];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

impl Commands {
    // ---------------- 命令实体 ----------------

    pub fn things(&self) -> &[Thing] {
        &self.things
    }

    /// 只换命令实体。编号、标签和计分板全服共享。
    pub fn turn_things(&mut self, from: world::Identifier, to: world::Identifier) {
        self.things_dimension = Some(to);
        // 保留空槽，反复换世界时复用名字和树节点。
        if self.things.capacity() != 0 {
            self.index_things();
            let list = std::mem::take(&mut self.things);
            if let Some(slot) = self.parked_things.get_mut(from.as_str()) {
                *slot = list;
            } else {
                self.parked_things.insert(from.to_string(), list);
            }
        }
        if let Some(slot) = self.parked_things.get_mut(to.as_str()) {
            self.things = std::mem::take(slot);
        }
    }

    /// 联机的影子：整份换成收到的，按编号排好的。
    pub fn show_things(&mut self, things: Vec<Thing>) {
        if let Some(ids) = &mut self.thing_ids {
            for thing in &self.things {
                ids.remove(&thing.id);
            }
            ids.extend(things.iter().map(|thing| thing.id));
        }
        self.things = things;
    }

    fn index_things(&mut self) -> &mut HashSet<u32> {
        self.thing_ids.get_or_insert_with(|| self.things.iter().map(|thing| thing.id).collect())
    }

    pub(super) fn has_thing(&self, id: u32) -> bool {
        self.thing_ids.as_ref().map_or_else(|| self.thing(id).is_some(), |ids| ids.contains(&id))
    }

    pub fn thing(&self, id: u32) -> Option<&Thing> {
        // 编号只增不减，按放进来的次序就是从小到大
        self.things.binary_search_by_key(&id, |t| t.id).ok().map(|i| &self.things[i])
    }

    pub(crate) fn thing_mut(&mut self, id: u32) -> Option<&mut Thing> {
        self.things.binary_search_by_key(&id, |t| t.id).ok().map(|i| &mut self.things[i])
    }

    /// 放一个命令实体，得到编号。
    pub(crate) fn add_thing(&mut self, kind: ThingKind, pos: DVec3) -> u32 {
        self.next_thing += 1;
        let id = self.next_thing;
        self.index_things().insert(id);
        self.things.push(Thing::new(id, kind, pos));
        id
    }

    /// 去掉一个实体在引擎里记的东西；命令实体连它自己一起去掉。分数照 `Scoreboard.entityRemoved` 清掉。
    pub(crate) fn forget(&mut self, id: EntityId) {
        if id.is_player() {
            return;
        }
        if let EntityId::Thing(n) = id
            && let Ok(i) = self.things.binary_search_by_key(&n, |t| t.id)
        {
            self.things.remove(i);
            if let Some(ids) = &mut self.thing_ids {
                ids.remove(&n);
            }
        }
        self.unlink(id);
        if let Some(u) = self.uuids.remove(&id) {
            self.uuid_index.remove(&(u, id));
            // 共用这个 UUID 的实体还在时，分数和队伍也还属于它。
            if self.indexed_uuid(u).is_none() {
                let name = uuid_text(u);
                self.scoreboard.reset(&name, None);
                self.teams_changed |= self.scoreboard.leave(&name);
            }
        }
        self.tags.remove(&id);
        self.extra.remove(&id);
    }

    /// 生物 `from` 变成了 `to`（`ConversionType.convertCommon`）：名字、自定义数据、标签、队伍和几样标记带过去，UUID 是新的。
    pub fn converted(&mut self, host: &mut dyn Host, from: u32, to: u32) {
        let (from, to) = (EntityId::Mob(from), EntityId::Mob(to));
        if let Some(t) = self.tags.get(&from).cloned() {
            self.tags.insert(to, t);
        }
        if let Some(u) = self.uuid_of(from)
            && let Some(team) = self.scoreboard.team_of(&uuid_text(u)).map(|t| t.0.clone())
        {
            let new = uuid_text(self.uuid(host, to));
            self.teams_changed |= self.scoreboard.join(&new, &team);
        }
        let Some(old) = self.extra.get(&from) else { return };
        let mut kept = super::nbt::Compound::default();
        for k in ["CustomName", "CustomNameVisible", "data", "Invulnerable", "NoGravity", "PortalCooldown", "Silent"] {
            if let Some(t) = old.get(k) {
                kept.insert(k.into(), t.clone());
            }
        }
        if !kept.is_empty() {
            self.extra.insert(to, kept);
        }
    }

    /// 不在了的生物、掉落物，把记着的东西清掉。
    pub(crate) fn sweep(&mut self, host: &dyn Host) {
        let mut tracked: HashSet<EntityId> = self.uuids.keys().chain(self.tags.keys()).chain(self.extra.keys()).copied().collect();
        if !tracked.iter().any(|id| matches!(id, EntityId::Mob(_) | EntityId::Item(_))) {
            return;
        }
        let mobs: HashSet<u32> = host.mobs().list.iter().map(|m| m.id).collect();
        let items: HashSet<u32> = host.items().iter().map(|i| i.id).collect();
        host.visit_parked_entities(&mut |id| { tracked.remove(&id); });
        for id in tracked {
            let gone = match id {
                EntityId::Mob(n) => !mobs.contains(&n),
                EntityId::Item(n) => !items.contains(&n),
                _ => false,
            };
            if gone {
                self.forget(id);
            }
        }
    }

    // ---------------- UUID ----------------

    /// 实体的 UUID；还没给过的非玩家实体是 None。
    pub fn uuid_of(&self, id: EntityId) -> Option<[i32; 4]> {
        match id {
            EntityId::Player(n) => self.person(n).map(|m| m.uuid),
            id => self.uuids.get(&id).copied(),
        }
    }

    /// 实体的 UUID，没有就给一个（`Mth.createInsecureUUID`）。
    pub fn uuid(&mut self, host: &mut dyn Host, id: EntityId) -> [i32; 4] {
        if let Some(u) = self.uuid_of(id) {
            return u;
        }
        let lv = host.level_mut();
        let u = loop {
            let mut u = [lv.random(), lv.random(), lv.random(), lv.random()];
            u[1] = u[1] & 0xFFFF_0FFF | 0x4000;
            u[2] = u[2] & 0x3FFF_FFFF | 0x8000_0000;
            let u = u.map(|v| v as i32);
            if self.by_uuid(u).is_none() {
                break u;
            }
        };
        self.set_uuid(id, u);
        u
    }

    pub(super) fn set_uuid(&mut self, id: EntityId, u: [i32; 4]) {
        if let Some(old) = self.uuids.insert(id, u) {
            self.uuid_index.remove(&(old, id));
        }
        self.uuid_index.insert((u, id));
    }

    fn indexed_uuid(&self, u: [i32; 4]) -> Option<EntityId> {
        let &(found, id) = self.uuid_index.range((u, EntityId::DOER)..).next()?;
        (found == u).then_some(id)
    }

    /// 这个 UUID 是谁的。
    pub fn by_uuid(&self, u: [i32; 4]) -> Option<EntityId> {
        if let Some(p) = self.known().find(|p| p.1.uuid == u) {
            return Some(p.0);
        }
        self.indexed_uuid(u)
    }

    /// 记分板里的名字（`getScoreboardName`）：玩家是名字，别的是 UUID。
    pub fn scoreboard_name(&mut self, host: &mut dyn Host, id: EntityId) -> String {
        match id {
            EntityId::Player(n) => self.person(n).map_or_else(String::new, |m| m.name.clone()),
            id => uuid_text(self.uuid(host, id)),
        }
    }

    /// 同 [`Self::scoreboard_name`]，但不给新的 UUID：还没有 UUID 的实体不会有分数。
    pub(crate) fn known_name(&self, id: EntityId) -> Option<String> {
        match id {
            EntityId::Player(n) => self.person(n).map(|m| m.name.clone()),
            id => self.uuids.get(&id).map(|u| uuid_text(*u)),
        }
    }

    // ---------------- 多出来的 NBT ----------------

    /// 起的名字（`CustomName`）。
    pub fn named_as(&self, id: EntityId) -> Option<crate::text::Text> {
        Some(crate::text::Text::of_tag(self.extra.get(&id)?.get("CustomName")?))
    }

    /// 起的名字（`CustomName`）写成字。
    pub fn custom_name(&self, id: EntityId) -> Option<String> {
        let mut out = (String::new(), None);
        flat(self.extra.get(&id)?.get("CustomName")?, &mut out);
        Some(out.0)
    }

    // ---------------- interaction ----------------

    /// 从 `from` 朝 `dir` 看，`range` 以内最近的 `interaction` 和到它的距离。
    pub fn pick_interaction(&self, from: DVec3, dir: DVec3, range: f64) -> Option<(u32, f64)> {
        let mut best: Option<(f64, u32)> = None;
        for t in self.things.iter().filter(|t| t.kind == ThingKind::Interaction) {
            let (w, h) = t.size();
            let (min, max) = (t.pos - DVec3::new(w / 2.0, 0.0, w / 2.0), t.pos + DVec3::new(w / 2.0, h, w / 2.0));
            let (mut near, mut far) = (0.0f64, range);
            for i in 0..3 {
                if dir[i].abs() < 1e-12 {
                    if from[i] < min[i] || from[i] > max[i] {
                        near = f64::INFINITY;
                    }
                    continue;
                }
                let (a, b) = ((min[i] - from[i]) / dir[i], (max[i] - from[i]) / dir[i]);
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
            if near <= far && best.is_none_or(|b| near < b.0) {
                best = Some((near, t.id));
            }
        }
        best.map(|b| (b.1, b.0))
    }

    /// 玩家点了一个 `interaction`：`attack` 为真是左键。返回它的 `response`（要不要挥手）。
    pub fn interact(&mut self, id: u32, attack: bool, now: u64) -> bool {
        let player = Tag::IntArray(self.me.uuid.to_vec());
        let Some(t) = self.thing_mut(id).filter(|t| t.kind == ThingKind::Interaction) else { return false };
        let action = Compound::from([("player".to_string(), player), ("timestamp".to_string(), Tag::Long(now as i64))]);
        t.data.insert(if attack { "attack" } else { "interaction" }.to_string(), Tag::Compound(action));
        t.int("response") != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_and_offline_uuid() {
        let hex = |d: [u8; 16]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(md5(b"The quick brown fox jumps over the lazy dog")), "9e107d9d372bb6826bd81d3542a419d6");
        // 长过一块（64 字节）
        assert_eq!(hex(md5(&[b'a'; 100])), "36a92cc94a9e0fa21f625f8bfb007adf");
        let u = offline_uuid("Player");
        assert_eq!(u, [-1608632253, -450807400, -1786055591, -2146546415]);
        assert_eq!(uuid_text(u), "a01e3843-e521-3998-958a-f459800e4d11");
        assert_eq!(parse_uuid(&uuid_text(u)), Some(u));
    }

    #[test]
    fn old_markers_belong_to_overworld() {
        let mut engine = Commands::default();
        let id = engine.add_thing(ThingKind::Marker, DVec3::ZERO);
        let saved = engine.save(&[], &[], 0);
        assert!(saved["things"][0].get("dimension").is_none());
        engine.restore(&saved, &[], &[], 0);
        assert_eq!(engine.things()[0].id, id);
        let cave = world::Identifier::parse("rmc_test:cave").unwrap();
        engine.turn_things(world::dimension::overworld(), cave);
        assert!(engine.things().is_empty());
        engine.turn_things(cave, world::dimension::overworld());
        assert_eq!(engine.things()[0].id, id);
    }

    #[test]
    fn display_defaults_and_bad_values() {
        let mut t = Thing::new(1, ThingKind::TextDisplay, DVec3::ZERO);
        assert_eq!(t.str("billboard"), "fixed");
        assert_eq!(t.int("line_width"), 200);
        let from = super::super::snbt::parse(r#"{billboard:"nosuch",line_width:"x",text:"hi",teleport_duration:99,foo:1b,transformation:[2f,0f,0f,1f,0f,2f,0f,0f,0f,0f,2f,0f,0f,0f,0f,1f]}"#).unwrap();
        let rest = t.load(from.as_compound().unwrap());
        assert_eq!(rest.keys().collect::<Vec<_>>(), ["foo"]);
        assert_eq!((t.str("billboard"), t.int("line_width"), t.int("teleport_duration")), ("fixed", 200, 59));
        assert_eq!(t.text().0, "hi");
        let m = t.matrix();
        assert!((m.transform_point3(Vec3::ONE) - Vec3::new(3.0, 2.0, 2.0)).length() < 1e-5, "{m:?}");
    }
}
