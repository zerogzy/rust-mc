//! 地图的画面和标记（openspec 变更 net-maps）。照 26.3 `MapItemSavedData.tickCarriedBy`、`HoldingPlayer.nextUpdatePacket`，
//! `ServerPlayer.synchronizeSpecialItemUpdates`，`ServerEntity.sendChanges`（展示框）。

use game::Game;
use game::inventory::Inventory;
use protocol::game::hud::{ClientboundMapItemData, MAX_MAP_DECORATIONS, MapDecoration, MapPatch};
use protocol::{Component, ConnectionHandle};
use sim::item::{Stack, title_text};
use sim::map::{Map, Mark, SIZE, is_map, static_marks};
use sim::rules::map_id;
use std::collections::{BTreeSet, HashMap};

/// 展示框里的隔这么多刻看一次。
const FRAME_EVERY: u32 = 10;
/// 标记变了，最快隔这么多刻发一次。
const MARKS_EVERY: u32 = 5;
/// 戴着它的人，只有自己看得到自己的标记（`map_invisibility_equipment`）。
const HIDES: &str = "carved_pumpkin";

/// 发给他的一张图是什么样子。
struct Sent {
    /// 画面照 [`Map::version`] 发到第几版。
    version: u32,
    pixels: Vec<u8>,
    /// 标记和它的名字（[`sim::item::title_text`]，0 是没有）。
    marks: Vec<(Mark, u32)>,
    /// 标记变过、还没发。
    dirty: bool,
    /// 有没发的标记的刻数。
    waited: u32,
}

#[derive(Default)]
pub struct Seen {
    of: HashMap<u32, Sent>,
    ticks: u32,
}

/// 身上带着的地图。
fn carried_stacks(inv: &Inventory) -> impl Iterator<Item = &Stack> {
    let all = inv.items.iter().chain([&inv.offhand]).chain(&inv.extra.slots);
    all.flatten().filter(|s| s.tag != 0 && is_map(s))
}

/// 身上带着的地图的编号。
fn carried(inv: &Inventory) -> impl Iterator<Item = u32> {
    carried_stacks(inv).map(|s| map_id(s.tag))
}

/// `game.id` 看到的标记：加上去的旗帜、挂着它的展示框，然后是带着它的人，最后是物品上带的。后面的画在上面，
/// 照原版读档、重新拿起以后的次序。
fn marks(game: &Game, id: u32, m: &Map) -> Vec<(Mark, u32)> {
    let hidden = |inv: &Inventory| inv.armor.iter().flatten().any(|s| s.name() == HIDES);
    let people = game.people().filter(|p| carried(p.inv).any(|i| i == id) && (p.id == game.id || !hidden(p.inv)));
    let people = people.filter_map(|p| m.player_mark(p.player.pos, p.player.y_rot));
    let frames = || game.lv.frames.iter().filter(|f| f.map() == Some(id));
    let hung = frames().filter_map(|f| m.frame_mark(f.pos, f.dir));
    let banners = m.banners.iter().filter_map(|b| m.banner_mark(b));
    let own = own_marks(game.people().flat_map(|p| carried_stacks(p.inv)).filter(|s| map_id(s.tag) == id).chain(frames().filter_map(|f| f.item.as_ref())), m);
    banners.chain(hung.chain(people).chain(own).map(|m| (m, 0))).take(MAX_MAP_DECORATIONS).collect()
}

/// 这几叠同一张图的东西上带的标记（组件 `map_decorations`）。同一个键的只有一个，先碰到的算。
fn own_marks<'a>(stacks: impl Iterator<Item = &'a Stack>, m: &Map) -> Vec<Mark> {
    let mut keys: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (key, kind, pos, yaw) in stacks.flat_map(static_marks) {
        if !keys.contains(&key) {
            out.extend(m.mark(kind, pos, yaw));
            keys.push(key);
        }
    }
    out
}

/// 改过的那一块；没改是 None。
fn patch(was: &[u8], now: &[u8]) -> Option<MapPatch> {
    let changed = (0..SIZE * SIZE).filter(|&i| was[i] != now[i]).map(|i| (i % SIZE, i / SIZE));
    let [x0, y0, x1, y1] = changed.fold(None, |b: Option<[usize; 4]>, (x, y)| {
        let [x0, y0, x1, y1] = b.unwrap_or([x, y, x, y]);
        Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)])
    })?;
    Some(cut(now, x0, y0, x1, y1))
}

fn cut(now: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> MapPatch {
    let colors: Vec<u8> = (y0..=y1).flat_map(|y| &now[y * SIZE + x0..=y * SIZE + x1]).copied().collect();
    MapPatch { start_x: x0 as u8, start_y: y0 as u8, width: (x1 - x0 + 1) as u8, height: (y1 - y0 + 1) as u8, map_colors: colors.into() }
}

impl Seen {
    /// 走完一刻以后调，`game.id` 是收的人。
    pub fn send(&mut self, game: &Game, to: &ConnectionHandle) {
        self.ticks = self.ticks.wrapping_add(1);
        // 编号小的先发，次序不跳
        let mut list: BTreeSet<u32> = carried(&game.inv).collect();
        if self.ticks % FRAME_EVERY == 0 {
            list.extend(game.lv.frames.iter().filter_map(|f| f.map()));
        }
        for id in list {
            let Some(m) = game.lv.map(id) else { continue };
            self.one(id, m, marks(game, id, m), to);
        }
    }

    fn one(&mut self, id: u32, m: &Map, marks: Vec<(Mark, u32)>, to: &ConnectionHandle) {
        let (s, color_patch) = match self.of.entry(id) {
            std::collections::hash_map::Entry::Vacant(v) => {
                let whole = cut(&m.pixels, 0, 0, SIZE - 1, SIZE - 1);
                (v.insert(Sent { version: m.version, pixels: m.pixels.clone(), marks: Vec::new(), dirty: true, waited: 0 }), Some(whole))
            }
            std::collections::hash_map::Entry::Occupied(o) => {
                let s = o.into_mut();
                let p = if s.version == m.version { None } else { patch(&s.pixels, &m.pixels) };
                if p.is_some() {
                    s.pixels.copy_from_slice(&m.pixels);
                }
                s.version = m.version;
                (s, p)
            }
        };
        if s.marks != marks {
            (s.marks, s.dirty) = (marks, true);
        }
        let mut decorations = None;
        if s.dirty {
            if s.waited % MARKS_EVERY == 0 {
                s.dirty = false;
                let name = |n: u32| (n != 0).then(|| Component::literal(title_text(n)));
                decorations = Some(s.marks.iter().map(|&(m, n)| MapDecoration { ty: m.kind as u32, x: m.x, y: m.y, rot: m.rot, name: name(n) }).collect());
            }
            s.waited += 1;
        }
        if decorations.is_some() || color_patch.is_some() {
            let _ = to.send(ClientboundMapItemData { map_id: id as i32, scale: m.scale as i8, locked: m.locked, decorations, color_patch });
        }
    }
}
