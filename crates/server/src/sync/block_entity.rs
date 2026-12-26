//! 方块实体里客户端要看的那些：告示牌的字、家具和机器的样子、架子上摆的东西（openspec 变更 block-entity-sync）。
//! 客户端的那一半在 `client/src/replica/block_entity.rs`，编解也在这里，两端用同一份。
//!
//! 照 `ClientboundLevelChunkPacketData` 和 `ClientboundBlockEntityDataPacket`：列到了跟着给这一列的，之后变了再发。
//! 世界里没有“改过”的记号，所以记着上次给的是什么，每刻比一遍；一列里变了的合成一个包，所有人共用。

use crate::ServerPlayer;
use protocol::game::chunk::{ChunkBody, ClientboundBlockEntities};
use protocol::game::types::{BLOCK_POS, DATA};
use protocol::{ByteReader, CodecError, FriendlyByteBuf, StreamCodec};
use serde::{Deserialize, Serialize};
use sim::block_entity::{Tag, fresh_extra_of, of_state};
use sim::furniture::Home;
use sim::item::{Slot, Stack, title_id, title_text};
use sim::level::{BlockEntity, Kind, Level, Sign, kind};
use sim::tech::{Tech, Tk, tk};
use std::sync::Arc;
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
    /// 别的看得到，里面的东西看不到：只发有几格。
    Outside,
    All,
}

fn show(id: BlockId) -> Show {
    match kind(id) {
        Kind::Chest | Kind::TrappedChest | Kind::Barrel | Kind::Shulker | Kind::Dispenser | Kind::Dropper | Kind::Crafter | Kind::Hopper | Kind::Furnace => Show::Nothing,
        Kind::Drawer | Kind::Cupboard | Kind::MailBox | Kind::PostBox | Kind::Recycle | Kind::Freezer => Show::Outside,
        Kind::Tech if matches!(tk(id), Tk::Crate { .. }) => Show::Outside,
        _ => Show::All,
    }
}

/// 给客户端的那一份：战利品表、附件、几个人开着、没塞进邮箱的包裹都不给。
fn shown(show: Show, b: &BlockEntity) -> BlockEntity {
    let mut b = BlockEntity { viewers: 0, attachments: Default::default(), loot: None, ..b.clone() };
    if let Some(h) = &mut b.home {
        h.queue.clear();
    }
    if show == Show::Outside {
        b.items.fill(None);
    }
    b
}

/// `b` 现在给出去是不是还和 `sent` 一样。不复制。
fn same(show: Show, b: &BlockEntity, sent: &BlockEntity) -> bool {
    let home = match (&b.home, &sent.home) {
        (Some(a), Some(b)) if a.queue.is_empty() => a == b,
        (Some(a), Some(b)) => Home { queue: Vec::new(), ..(**a).clone() } == **b,
        (a, b) => a.is_none() && b.is_none(),
    };
    let items = if show == Show::Outside { b.items.len() == sent.items.len() } else { b.items == sent.items };
    home && items && b.data == sent.data && b.total == sent.total && b.title == sent.title && b.sign == sent.sign && b.tech == sent.tech && b.extra == sent.extra
}

struct Shown {
    state: BlockId,
    data: Arc<BlockEntity>,
}

/// 现在给客户端看的是什么，所有玩家共用。谁手里有哪些列记在 `chunk::Seen::entities`。
#[derive(Default)]
pub struct BlockEntities {
    cols: Map<Col, Map<[i32; 3], Shown>>,
    /// `cols` 里一共几个。
    total: usize,
    /// 编过几个包。
    pub encoded: u64,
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
                if !(if local { seen.local() } else { seen.sender.sent(c) }) {
                    continue;
                }
                let packet = if seen.entities.insert(c) {
                    let list = || self.cols.get(&c).into_iter().flatten().map(|(p, s)| (*p, Some(s))).collect();
                    whole.entry(c).or_default().get(c, local, list)
                } else if let Some(list) = changed.get(&c) {
                    let at = |p: &[i32; 3]| self.cols.get(&c).and_then(|m| m.get(p));
                    changes.entry(c).or_default().get(c, local, || list.iter().map(|p| (*p, at(p))).collect())
                } else {
                    continue;
                };
                let _ = p.connection.send(packet);
            }
        }
        self.encoded += changes.values().chain(whole.values()).filter(|p| p.wire.is_some()).count() as u64;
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
            of.insert(p.to_array(), Shown { state, data: Arc::new(shown(show, b)) });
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
    fn get<'a>(&mut self, (x, z): Col, local: bool, list: impl FnOnce() -> Vec<([i32; 3], Option<&'a Shown>)>) -> ClientboundBlockEntities {
        let slot = if local { &mut self.local } else { &mut self.wire };
        slot.get_or_insert_with(|| {
            let list = list();
            let body = if local {
                let list: List = list.into_iter().map(|(p, s)| (p, s.map(|s| (s.state, s.data.clone())))).collect();
                ChunkBody::local(Arc::new(list), |_| Vec::new())
            } else {
                ChunkBody::received(encode(&list).into())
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
    home: Option<Box<Home>>,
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

fn encode(list: &[([i32; 3], Option<&Shown>)]) -> Vec<u8> {
    let mut o = FriendlyByteBuf::new();
    o.write_var_int(list.len() as i32);
    for (p, s) in list {
        // 都是自己的数据，写不出来只会是超过长度上限；那一个当没有
        let one = s.and_then(|s| put(s).map_err(|e| world::log::warn(format!("{p:?} 的方块实体发不出去：{}", e.0))).ok());
        BLOCK_POS.encode(&mut o, p).expect("加载着的列里的坐标都写得下");
        o.write_bool(one.is_some());
        if let Some(b) = one {
            o.write_bytes(&b);
        }
    }
    o.into_vec()
}

fn put(s: &Shown) -> Result<Vec<u8>, CodecError> {
    let b = &s.data;
    let plain = Plain {
        block: reg().block(s.state).name.into(),
        data: b.data,
        total: b.total,
        title: title_text(b.title).into(),
        sign: b.sign.as_ref().map(|s| (s.text.clone(), s.color, s.glow, s.waxed)),
        home: b.home.clone(),
        hist: b.tech.as_ref().map_or_else(Vec::new, |t| t.hist.clone()),
        mek: b.tech.as_ref().and_then(|t| t.mek.as_ref()).map(|m| (m.received, m.scale)),
        tech: b.tech.clone(),
        extra: b.extra.save().zip(of_state(s.state)).map(|(tag, ty)| (ty.id.as_str().to_string(), tag)),
    };
    let json = serde_json::to_vec(&plain).map_err(|e| CodecError(e.to_string()))?;
    let mut o = FriendlyByteBuf::new();
    DATA.encode(&mut o, &json.into())?;
    o.write_var_int(b.items.len() as i32);
    b.items.iter().for_each(|s| put_slot(&mut o, s));
    Ok(o.into_vec())
}

/// 网络上收到的一列。
pub fn decode(bytes: &[u8]) -> Result<List, CodecError> {
    let mut i = ByteReader::new(bytes);
    let n = i.read_count_max(MAX_LIST)?;
    let mut out = Vec::new();
    for _ in 0..n {
        let p = BLOCK_POS.decode(&mut i)?;
        out.push((p, if i.read_bool()? { Some(read(&mut i)?) } else { None }));
    }
    if i.remaining() > 0 {
        return Err(CodecError(format!("方块实体后面还多 {} 字节", i.remaining())));
    }
    Ok(out)
}

fn read(i: &mut ByteReader) -> Result<(BlockId, Arc<BlockEntity>), CodecError> {
    let mut p: Plain = serde_json::from_slice(&DATA.decode(i)?).map_err(|e| CodecError(format!("方块实体：{e}")))?;
    let block = reg().default_of(&p.block).ok_or_else(|| CodecError(format!("方块实体：没有方块 {}", p.block)))?;
    if let Some(t) = &mut p.tech {
        t.hist = p.hist;
        if let (Some(m), Some(shown)) = (&mut t.mek, p.mek) {
            (m.received, m.scale) = shown;
        }
    }
    let mut extra = Default::default();
    if let Some((ty, tag)) = &p.extra {
        extra = fresh_extra_of(ty);
        extra.load(tag);
    }
    let n = i.read_count_max(MAX_SLOTS)?;
    let items = (0..n).map(|_| read_slot(i)).collect::<Result<_, _>>()?;
    let entity = BlockEntity {
        items,
        data: p.data,
        total: p.total,
        sign: p.sign.map(|(text, color, glow, waxed)| Box::new(Sign { text, color, glow, waxed })),
        title: title_id(&p.title),
        home: p.home,
        tech: p.tech,
        extra,
        ..Default::default()
    };
    Ok((block, Arc::new(entity)))
}

/// 一格。`tag`、`title`、`comps` 是本进程表里的编号，另一个进程里是别的东西；`net-id-tables` 合回以后这两个函数换成它的 `stack`。
fn put_slot(o: &mut FriendlyByteBuf, s: &Slot) {
    let Some(Stack { id, count, damage, tag, title, comps }) = *s else { return o.write_var_int(0) };
    for n in [count as u32, id, damage as u32, tag, title, comps] {
        o.write_var_int(n as i32);
    }
}

fn read_slot(i: &mut ByteReader) -> Result<Slot, CodecError> {
    let mut n = || i.read_var_int().map(|n| n as u32);
    let count = n()? as u8;
    if count == 0 {
        return Ok(None);
    }
    Ok(Some(Stack { count, id: n()?, damage: n()? as u16, tag: n()?, title: n()?, comps: n()? }))
}
