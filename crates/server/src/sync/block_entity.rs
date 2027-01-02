//! 方块实体里客户端要看的那些：告示牌的字、家具和机器的样子、架子上摆的东西（openspec 变更 block-entity-sync）。
//! 客户端的那一半在 `client/src/replica/block_entity.rs`，编解也在这里，两端用同一份。
//!
//! 照 `ClientboundLevelChunkPacketData` 和 `ClientboundBlockEntityDataPacket`：列到了跟着给这一列的，之后变了再发。
//! 世界里没有“改过”的记号，所以记着上次给的是什么，每刻比一遍；一列里变了的合成一个包，所有人共用。
//!
//! 网络上，之后变了的只写和上次的差（[`patch`]，openspec 变更 net-compact D1）：在跑的机器每刻只有一两个数在变。手里有
//! 这一列的人每次变化都收到了，这条通道不丢、不乱序，所以他手里的就是上次那一份。

use super::patch;
use crate::{ServerPlayer, stack};
use net::Bytes;
use protocol::game::chunk::{ChunkBody, ClientboundBlockEntities};
use protocol::game::types::{BLOCK_POS, DATA, ITEM_STACK};
use protocol::{ByteReader, CodecError, FriendlyByteBuf, StreamCodec};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sim::block_entity::{Tag, fresh_extra, fresh_extra_of, of_state};
use sim::item::{Name, Slot};
use sim::level::{BlockEntity, Kind, Level, Sign, kind};
use sim::tech::{Tech, Tk, tk};
use std::sync::{Arc, OnceLock};
use world::BlockId;
use world::blocks::reg;
use world::chunks::ChunkStore;
use world::fast::Map;

type Col = (i32, i32);
/// 一列里变了的：在哪、是哪种方块的、现在是什么（None = 没了）。方块的改动走另一条通道，先后不定，所以要说是哪种
/// 方块的：客户端手里那格还不是它（或者已经不是它）的时候先不给画面看。只看是哪种方块，不看状态。
pub type List = Vec<([i32; 3], Option<(BlockId, Arc<BlockEntity>)>)>;

/// 一个方块实体最多几格。
const MAX_SLOTS: usize = 1024;
const MAX_LIST: usize = 1 << 16;

/// 客户端看得到多少。
#[derive(Clone, Copy, PartialEq)]
enum Show {
    /// 关着的容器，外面什么也看不出来：不发。
    Nothing,
    /// 别的看得到，里面的东西看不到：只发有几格。模组自己的数据也不发。
    Outside,
    /// 模组自己的数据照发，格子里有什么不发。
    Data,
    All,
}

fn show(id: BlockId) -> Show {
    match kind(id) {
        Kind::Chest | Kind::TrappedChest | Kind::Barrel | Kind::Shulker | Kind::Dispenser | Kind::Dropper | Kind::Crafter | Kind::Hopper | Kind::Furnace => Show::Nothing,
        Kind::Tech if matches!(tk(id), Tk::Crate { .. }) => Show::Outside,
        Kind::Mod | Kind::Plain if !of_state(id).is_some_and(|t| t.ty.synced) => Show::Outside,
        Kind::Mod | Kind::Plain if of_state(id).is_some_and(|t| t.ty.hide_items) => Show::Data,
        _ => Show::All,
    }
}

/// 给客户端的那一份：战利品表、附件、熔炉烧过的配方、几个人开着都不给。
fn shown(show: Show, b: &BlockEntity) -> BlockEntity {
    let watched = b.viewers > 0;
    let mut b = BlockEntity { viewers: 0, serial: 0, attachments: Default::default(), loot: None, used: Vec::new(), ..b.clone() };
    if matches!(show, Show::Outside | Show::Data) {
        b.items.fill(None);
    }
    match show {
        Show::Outside => b.extra = Default::default(),
        _ if watched => {}
        _ => b.extra.prepare_update(),
    }
    b
}

/// `b` 现在给出去是不是还和 `sent` 一样。自己的数据里有每刻变、又不发的才复制一份比。
fn same(show: Show, b: &BlockEntity, sent: &BlockEntity) -> bool {
    let items = if matches!(show, Show::Outside | Show::Data) { b.items.len() == sent.items.len() } else { b.items == sent.items };
    let extra = || {
        let mut now = b.extra.clone();
        now.prepare_update();
        b.viewers == 0 && now == sent.extra
    };
    let inside = items && (show == Show::Outside || b.extra == sent.extra || extra());
    inside && b.data == sent.data && b.total == sent.total && b.title == sent.title && b.sign == sent.sign && b.tech == sent.tech
}

struct Shown {
    state: BlockId,
    data: Arc<BlockEntity>,
    /// 网络上的样子，编的时候才做。写不出来的是 None：那些人手里没有这一个。
    wire: OnceLock<Option<Arc<Wire>>>,
    /// 上一次给的在网络上的样子。上一次没编过就是 None，这一次写整份。
    before: Option<Arc<Wire>>,
}

/// 一个方块实体在网络上的样子，两端手里各有一份。
#[derive(Clone)]
struct Wire {
    /// [`Plain`]。
    plain: Value,
    /// 编好的物品格。
    items: Bytes,
}

/// 一个方块实体怎么写。
const GONE: u8 = 0;
const WHOLE: u8 = 1;
/// 后面跟着哪些变了：[`PLAIN`]、[`ITEMS`]。
const CHANGED: u8 = 2;
const PLAIN: u8 = 1;
const ITEMS: u8 = 2;

impl Shown {
    fn wire(&self, at: &[i32; 3]) -> Option<&Arc<Wire>> {
        let wire = self.wire.get_or_init(|| {
            // 都是自己的数据，写不出来只会是超过长度上限；那一个当没有
            Wire::of(self).map(Arc::new).map_err(|e| world::log::warn(format!("{at:?} 的方块实体发不出去：{}", e.0))).ok()
        });
        wire.as_ref()
    }
}

/// 现在给客户端看的是什么，所有玩家共用。谁手里有哪些列记在 `chunk::Seen::entities`。
#[derive(Default)]
pub struct BlockEntities {
    cols: Map<Col, Map<[i32; 3], Shown>>,
    /// `cols` 里一共几个。
    total: usize,
    /// 编过几个包。
    pub encoded: u64,
    /// 编出来一共多少字节，压缩以前。
    pub bytes: u64,
}

/// 一列的包：单人的和网络上的各一份，用到了才做。
#[derive(Default)]
struct Packets {
    local: Option<ClientboundBlockEntities>,
    wire: Option<ClientboundBlockEntities>,
}

impl BlockEntities {
    /// 在 `Chunks::send` 之后调，这样方块先到。
    pub fn send(&mut self, lv: &Level, store: &ChunkStore, players: &mut [ServerPlayer]) {
        profile::zone!("send_block_entities");
        let changed = self.compare(lv, store);
        let mut changes: Map<Col, Packets> = Default::default();
        let mut whole: Map<Col, Packets> = Default::default();
        for p in players {
            let (seen, local) = (&mut p.seen.chunk, p.connection.is_memory_connection());
            for &c in self.cols.keys().chain(changed.keys().filter(|c| !self.cols.contains_key(*c))) {
                if !(if local { seen.local(c) } else { seen.sender.sent(c) }) {
                    continue;
                }
                let packet = if seen.entities.insert(c) {
                    let list = || self.cols.get(&c).into_iter().flatten().map(|(p, s)| (*p, Some(s))).collect();
                    whole.entry(c).or_default().get(c, local, true, list)
                } else if let Some(list) = changed.get(&c) {
                    let at = |p: &[i32; 3]| self.cols.get(&c).and_then(|m| m.get(p));
                    changes.entry(c).or_default().get(c, local, false, || list.iter().map(|p| (*p, at(p))).collect())
                } else {
                    continue;
                };
                let _ = p.connection.send(packet);
            }
        }
        for p in changes.values().chain(whole.values()).filter_map(|p| p.wire.as_ref()) {
            self.encoded += 1;
            self.bytes += p.body.bytes().len() as u64;
        }
    }

    /// 照世界改好 `cols`，返回哪些格子和上次不一样。
    fn compare(&mut self, lv: &Level, store: &ChunkStore) -> Map<Col, Vec<[i32; 3]>> {
        let mut changed: Map<Col, Vec<[i32; 3]>> = Default::default();
        let mut found = 0;
        for (p, b) in &lv.entities {
            let c = (p.x >> 4, p.z >> 4);
            let Some(col) = store.column(c.0, c.1) else { continue };
            let state = col.get((p.x & 15) as usize, p.y, (p.z & 15) as usize);
            let show = show(state);
            if show == Show::Nothing {
                continue;
            }
            found += 1;
            let of = self.cols.entry(c).or_default();
            let old = of.get(&p.to_array());
            if old.is_some_and(|o| o.state == state && same(show, b, &o.data)) {
                continue;
            }
            self.total += old.is_none() as usize;
            let before = old.and_then(|o| o.wire.get().cloned().flatten());
            of.insert(p.to_array(), Shown { state, data: Arc::new(shown(show, b)), wire: OnceLock::new(), before });
            changed.entry(c).or_default().push(p.to_array());
        }
        // 上面每一个都在表里，个数一样就没有该去掉的
        if self.total != found {
            self.cols.retain(|&c, of| {
                let Some(col) = store.column(c.0, c.1) else { return false };
                of.retain(|p, _| {
                    let there = lv.entities.contains_key(&(*p).into()) && show(col.get((p[0] & 15) as usize, p[1], (p[2] & 15) as usize)) != Show::Nothing;
                    if !there {
                        changed.entry(c).or_default().push(*p);
                    }
                    there
                });
                !of.is_empty()
            });
            self.total = found;
        }
        changed
    }
}

impl Packets {
    /// `whole` = 收的人手里还没有这一列的。
    fn get<'a>(&mut self, (x, z): Col, local: bool, whole: bool, list: impl FnOnce() -> Vec<([i32; 3], Option<&'a Shown>)>) -> ClientboundBlockEntities {
        let slot = if local { &mut self.local } else { &mut self.wire };
        slot.get_or_insert_with(|| {
            let list = list();
            let body = if local {
                let list: List = list.into_iter().map(|(p, s)| (p, s.map(|s| (s.state, s.data.clone())))).collect();
                ChunkBody::local(Arc::new(list), |_| Vec::new())
            } else {
                ChunkBody::received(encode(&list, whole).into())
            };
            ClientboundBlockEntities { x, z, body }
        })
        .clone()
    }
}

/// 除了物品以外的，写成 JSON：和存档用同一套字段名。
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Plain {
    /// 方块的名字。
    block: String,
    #[serde(skip_serializing_if = "zero")]
    data: [u16; 4],
    #[serde(skip_serializing_if = "zero")]
    total: [u16; 4],
    #[serde(skip_serializing_if = "String::is_empty")]
    title: String,
    /// 字、颜色、发光、打过蜡。
    #[serde(skip_serializing_if = "Option::is_none")]
    sign: Option<([[String; 4]; 2], [u8; 2], [bool; 2], bool)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tech: Option<Box<Tech>>,
    /// `tech` 里不存档、画面要看的：最近几刻的读数，通用机械这一刻收到的电和显示用的比例。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hist: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mek: Option<(i64, f32)>,
    /// 模组的：哪一种方块实体，和它的数据。
    #[serde(skip_serializing_if = "Option::is_none")]
    extra: Option<(String, Tag)>,
}

fn zero(v: &[u16; 4]) -> bool {
    *v == [0; 4]
}

fn encode(list: &[([i32; 3], Option<&Shown>)], whole: bool) -> Vec<u8> {
    let mut o = FriendlyByteBuf::new();
    o.write_var_int(list.len() as i32);
    for (p, s) in list {
        BLOCK_POS.encode(&mut o, p).expect("加载着的列里的坐标都写得下");
        match s.and_then(|s| Some((s.wire(p)?, &s.before))) {
            None => o.write_byte(GONE),
            Some((now, Some(before))) if !whole => now.since(before, &mut o),
            Some((now, _)) => now.whole(&mut o),
        }
    }
    o.into_vec()
}

fn json(v: &impl Serialize) -> Result<Vec<u8>, CodecError> {
    serde_json::to_vec(v).map_err(|e| CodecError(e.to_string()))
}

fn parse(json: &[u8]) -> Result<Value, CodecError> {
    serde_json::from_slice(json).map_err(|e| CodecError(format!("方块实体：{e}")))
}

const FITS: &str = "做出来的时候看过长度";

impl Wire {
    fn of(s: &Shown) -> Result<Wire, CodecError> {
        let b = &s.data;
        let plain = Plain {
            block: reg().block(s.state).name.into(),
            data: b.data,
            total: b.total,
            title: b.title.as_str().into(),
            sign: b.sign.as_ref().map(|s| (s.text.clone(), s.color, s.glow, s.waxed)),
            hist: b.tech.as_ref().map_or_else(Vec::new, |t| t.hist.clone()),
            mek: b.tech.as_ref().and_then(|t| t.mek.as_ref()).map(|m| (m.received, m.scale)),
            tech: b.tech.clone(),
            extra: b.extra.save().zip(of_state(s.state)).map(|(tag, ty)| (ty.id.as_str().to_string(), tag)),
        };
        let mut items = FriendlyByteBuf::new();
        items.write_var_int(b.items.len() as i32);
        let recipe = recipe_display(s.state);
        for (index, slot) in b.items.iter().enumerate() {
            put_slot(&mut items, slot, recipe && index == 0);
        }
        // 写成字再读回来，小数和收的那边手里的一样（直接转的话 f32 会带一长串尾数）
        let wire = Wire { plain: parse(&json(&plain)?)?, items: items.into_vec().into() };
        for part in [&json(&wire.plain)?.into(), &wire.items] {
            DATA.encode(&mut FriendlyByteBuf::new(), part)?;
        }
        Ok(wire)
    }

    fn whole(&self, o: &mut FriendlyByteBuf) {
        o.write_byte(WHOLE);
        DATA.encode(o, &json(&self.plain).expect(FITS).into()).expect(FITS);
        DATA.encode(o, &self.items).expect(FITS);
    }

    fn since(&self, before: &Wire, o: &mut FriendlyByteBuf) {
        // 差里的每个值都是整份的一部分，不会比它长
        let plain = patch::diff(&before.plain, &self.plain).expect(FITS);
        let items = before.items != self.items;
        o.write_byte(CHANGED);
        o.write_byte(plain.is_some() as u8 * PLAIN | items as u8 * ITEMS);
        plain.iter().for_each(|p| o.write_bytes(p));
        if items {
            DATA.encode(o, &self.items).expect(FITS);
        }
    }
}

/// 网络上收方块实体的那一端：记着手里每一个在网络上的样子，差加在它上面。
#[derive(Default)]
pub struct Reader(Map<[i32; 3], Wire>);

impl Reader {
    /// 收到的一列。出错以后手里的不能再用，要断开。
    pub fn read(&mut self, bytes: &[u8]) -> Result<List, CodecError> {
        let mut i = ByteReader::new(bytes);
        let n = i.read_count_max(MAX_LIST)?;
        let mut out = Vec::new();
        for _ in 0..n {
            let p = BLOCK_POS.decode(&mut i)?;
            let wire = match i.read_byte()? {
                GONE => {
                    self.0.remove(&p);
                    out.push((p, None));
                    continue;
                }
                WHOLE => Wire { plain: parse(&DATA.decode(&mut i)?)?, items: DATA.decode(&mut i)? },
                CHANGED => {
                    let mut wire = self.0.remove(&p).ok_or_else(|| CodecError(format!("{p:?} 的方块实体只来了差，手里没有它")))?;
                    let parts = i.read_byte()?;
                    if parts & PLAIN != 0 {
                        patch::apply(&mut wire.plain, &mut i)?;
                    }
                    if parts & ITEMS != 0 {
                        wire.items = DATA.decode(&mut i)?;
                    }
                    wire
                }
                n => return Err(CodecError(format!("方块实体没有第 {n} 种写法"))),
            };
            out.push((p, Some(entity(&wire)?)));
            self.0.insert(p, wire);
        }
        if i.remaining() > 0 {
            return Err(CodecError(format!("方块实体后面还多 {} 字节", i.remaining())));
        }
        Ok(out)
    }

    /// 这些列撤掉了。
    pub fn forget(&mut self, gone: impl Fn((i32, i32)) -> bool) {
        self.0.retain(|p, _| !gone((p[0] >> 4, p[2] >> 4)));
    }
}

fn entity(wire: &Wire) -> Result<(BlockId, Arc<BlockEntity>), CodecError> {
    let mut p = Plain::deserialize(&wire.plain).map_err(|e| CodecError(format!("方块实体：{e}")))?;
    let block = reg().default_of(&p.block).ok_or_else(|| CodecError(format!("方块实体：没有方块 {}", p.block)))?;
    if let Some(t) = &mut p.tech {
        t.hist = p.hist;
        if let (Some(m), Some(shown)) = (&mut t.mek, p.mek) {
            (m.received, m.scale) = shown;
        }
    }
    // 数据全是默认的没有写（`Extra::save` 是 None）：和原版客户端一样自己建一份默认的。不发给客户端的那些照旧空着
    let mut extra = if of_state(block).is_some_and(|t| t.ty.synced) { fresh_extra(block) } else { Default::default() };
    if let Some((ty, tag)) = &p.extra {
        extra = fresh_extra_of(ty);
        extra.load(tag);
    }
    let mut i = ByteReader::new(&wire.items);
    let n = i.read_count_max(MAX_SLOTS)?;
    let recipe = recipe_display(block);
    let items = (0..n).map(|index| read_slot(&mut i, recipe && index == 0)).collect::<Result<_, _>>()?;
    if i.remaining() > 0 {
        return Err(CodecError(format!("方块实体的物品格后面还多 {} 字节", i.remaining())));
    }
    let entity = BlockEntity {
        items,
        data: p.data,
        total: p.total,
        sign: p.sign.map(|(text, color, glow, waxed)| Box::new(Sign { text, color, glow, waxed })),
        title: Name::new(&p.title),
        tech: p.tech,
        extra,
        ..Default::default()
    };
    Ok((block, Arc::new(entity)))
}

/// 森罗厨房 RecipeBlockEntityRender 画的是第零格菜谱里记的成品。
/// 其他展示格只画物品本身，不把容器里的东西发给旁观者。
fn recipe_display(state: BlockId) -> bool {
    of_state(state).is_some_and(|t| t.id.as_str() == "kaleidoscope_cookery:recipe_block")
}

fn put_slot(o: &mut FriendlyByteBuf, s: &Slot, contents: bool) {
    o.write_bool(s.is_some());
    if let Some(s) = s {
        let item = if contents { stack::write(s) } else { stack::plain(s) };
        o.write_bytes(&stack::encode(&item));
    }
}

fn read_slot(i: &mut ByteReader, contents: bool) -> Result<Slot, CodecError> {
    if !i.read_bool()? {
        return Ok(None);
    }
    if contents {
        let item = stack::read(&ITEM_STACK.decode(i)?)?;
        return item.map(Some).ok_or_else(|| CodecError("菜谱格不应为空".into()));
    }
    stack::read_plain(i).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::block_entity::{BlockEntityData, Extra};

    #[derive(Clone, Default, PartialEq)]
    struct Fuel(u32);

    impl BlockEntityData for Fuel {
        fn load_additional(&mut self, _: &Tag) {}
        fn save_additional(&self, _: &mut Tag) {}
        fn prepare_update(&mut self) {
            self.0 = 0;
        }
    }

    /// 每刻变的数：没人开着它的界面时不给、变了也不重发；有人开着时照给。
    #[test]
    fn numbers_only_when_watched() {
        let with = |n: u32, viewers: u8| BlockEntity { extra: Extra::new(Fuel(n)), viewers, ..Default::default() };
        let fuel = |b: &BlockEntity| b.extra.get::<Fuel>().unwrap().0;
        for show in [Show::Data, Show::All] {
            let closed = shown(show, &with(7, 0));
            assert_eq!(fuel(&closed), 0);
            assert!(same(show, &with(6, 0), &closed), "没人看，变了也不重发");
            assert!(!same(show, &with(7, 1), &closed), "有人打开了");
            let open = shown(show, &with(7, 1));
            assert_eq!(fuel(&open), 7);
            assert!(!same(show, &with(6, 1), &open), "开着时变了要发");
        }
    }
}
