//! 家具在网络上怎么走：客户端发 [`Ask`]，服务端查过离得够不够近、那格还是不是那样东西再做；要打开的界面、邮箱名单和寄信的结果用
//! [`Tell`] 回。家具的样子跟着方块实体同步走，不在这里。
//!
//! 照原模组 `MessageSetName`、`MessageWorkbench`、`MessageSendPackage`、`MessageUpdatePainting`、`MessageTogglePower`、
//! `MessageLinkBlocks`、`MessageDeleteLink`。

use modapi::building::sim::item::name;
use modapi::payload::{CodecError, HandlerThread, Reader, RegisterPayloads, Writer, of};
use modapi::{BlockId, Cmd, DVec3, EditCx, GameMode, IVec3, Payload, PlayerItems, Registrar, Stack};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use crate::home::*;
use crate::power::{self, Homes};
use crate::bench;

type Pos = [i32; 3];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// 拿着扳手把两个接线点连起来；`chain` = 接着还要从 `to` 往下接。
    Link { from: Pos, to: Pos, chain: bool },
    /// 拿着扳手剪断一根线。
    Unlink { a: Pos, b: Pos },
    /// 机器面板上的开关；智能家居里的也是它，`by` 是那台电脑。
    Toggle { pos: Pos, by: Option<Pos> },
    /// 工作站：选第几条配方（从 1 数）、只用不用旁边的箱子、做一份（真 = 一直做到放不下）。
    Pick { pos: Pos, recipe: u16 },
    Alone(Pos),
    /// 工作站：四周的箱子里有什么材料；`seen` 是手里那份的记号（[`mark`]），一样就不用回。
    Near { pos: Pos, seen: u64 },
    Make { pos: Pos, all: bool },
    /// 邮筒：要邮箱名单、寄出去。
    Boxes(Pos),
    Mail { pos: Pos, to: Pos, note: String },
    Name { pos: Pos, name: String },
    Paint { pos: Pos, image: Vec<u8> },
    /// 截图自测摆东西；编不进网络包，只有单人时走得通。
    #[serde(skip)]
    Test(String),
}

/// 整页的界面。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Page {
    Computer,
    Mailbox,
    Doorbell,
    Mat,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Tell {
    Open { page: Page, pos: Pos },
    /// 所有邮箱：在哪、叫什么。
    Boxes(Vec<(Pos, String)>),
    /// 寄出去了没有；不成的是语言键 `gui.refurbished_furniture.` 后面那段。
    Mailed(Result<(), String>),
    /// 工作站四周的箱子里有多少材料：(物品, 个数)。
    Near(Vec<(String, u32)>),
}

fn write<T: Serialize>(o: &mut Writer, v: &T) -> Result<(), CodecError> {
    let b = serde_json::to_vec(v).map_err(|e| CodecError::new(e.to_string()))?;
    o.write_byte_array(&b)
}

fn read<T: DeserializeOwned>(i: &mut Reader) -> Result<T, CodecError> {
    serde_json::from_slice(i.read_byte_array()?).map_err(|e| CodecError::new(e.to_string()))
}

/// 离它不到 8 格才能动（`Container.stillValidBlockEntity`）。
fn near(cx: &EditCx, p: IVec3) -> bool {
    cx.player.alive() && cx.player.mode != GameMode::Spectator && eye(cx).distance_squared(p.as_dvec3() + CENTER) <= 64.0
}

fn eye(cx: &EditCx) -> DVec3 {
    cx.player.pos + DVec3::Y * cx.player.eye_height_target() as f64
}

/// 手里拿着扳手，够得到两头里的一头。
fn wrench(cx: &EditCx, ends: [IVec3; 2]) -> bool {
    let reach = cx.player.block_range() + 1.0;
    let held = cx.items.selected_stack().is_some_and(|s| is_own(&s, "wrench"));
    // 剪线时指着的是线的中间，按线段算
    let (a, d) = (ends[0].as_dvec3() + CENTER, (ends[1] - ends[0]).as_dvec3());
    let t = if d == DVec3::ZERO { 0.0 } else { ((eye(cx) - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) };
    held && cx.player.alive() && cx.player.mode != GameMode::Spectator && eye(cx).distance_squared(a + d * t) <= reach * reach
}

/// 放得进 `items` 几个（只看 36 格），剩几个。
pub fn stow(items: &mut PlayerItems, mut s: Stack) -> u8 {
    let max = s.max();
    for pass in [true, false] {
        for i in 0..36 {
            let slot = &mut items.slots[i];
            let have = match slot {
                Some(t) if pass && t.same(&s) => t.count,
                None if !pass => 0,
                _ => continue,
            };
            let n = max.saturating_sub(have).min(s.count);
            if n > 0 {
                *slot = s.with(have + n);
                s.count -= n;
            }
            if s.count == 0 {
                return 0;
            }
        }
    }
    s.count
}

/// 工作站做一份；`all` 是一直做到放不下或者材料没了。
fn make(cx: &mut EditCx, p: IVec3, all: bool) {
    if !all {
        let Some(out) = bench::result(cx.edits, p, &cx.items.slots[..36]) else { return };
        // 拿到鼠标上：叠得上才拿
        let have = match cx.items.carried.clone() {
            None => 0,
            Some(c) if c.same(&out) && c.count as u32 + out.count as u32 <= c.max() as u32 => c.count,
            _ => return,
        };
        if bench::make(cx.edits, p, &mut cx.items.slots[..36]).is_some() {
            cx.items.carried = out.with(have + out.count);
        }
        return;
    }
    // 一次最多做满一背包
    for _ in 0..36 * 64 {
        let Some(out) = bench::result(cx.edits, p, &cx.items.slots[..36]) else { return };
        // 先在一份拷贝上试：扣了材料以后放不放得下
        let mut trial = cx.items.clone();
        if stow(&mut trial, out.clone()) > 0 {
            return;
        }
        if bench::make(cx.edits, p, &mut cx.items.slots[..36]).is_none() {
            return;
        }
        stow(cx.items, out);
    }
}

/// 四周箱子里的一份材料名单的记号：客户端带着它来问，没变就不用再发一遍。空的是 0。
pub fn mark(stock: &HashMap<BlockId, u32>) -> u64 {
    // 物品编号两边可能不一样，按名字算；和次序无关
    stock.iter().map(|(id, n)| name(*id).bytes().chain(n.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325, |h: u64, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))).fold(0, u64::wrapping_add)
}

fn serve(a: Ask, cx: &mut EditCx, tell: &Payload<Tell>) {
    let at = |cx: &mut EditCx, p: Pos| {
        let p = IVec3::from(p);
        near(cx, p).then(|| (p, kind(cx.edits.get(p))))
    };
    match a {
        Ask::Link { from, to, chain } => {
            let (a, b) = (IVec3::from(from), IVec3::from(to));
            // 起点可以很远（线能拉很长），指着的那头要够得到
            if wrench(cx, [b, b]) {
                power::wire_up(cx.edits, a, b, chain);
            }
        }
        Ask::Unlink { a, b } => {
            let (a, b) = (IVec3::from(a), IVec3::from(b));
            if cx.edits.wired(a).is_some_and(|h| h.links.contains(&b.to_array())) && wrench(cx, [a, b]) {
                power::unlink(cx.edits, a, b);
                cx.edits.play((a.as_dvec3() + b.as_dvec3()) / 2.0 + CENTER, "item.wrench.remove_link", 1.0, 1.0);
            }
        }
        Ask::Toggle { pos, by: None } => {
            if let Some((p, K::Generator | K::Freezer | K::Microwave | K::Stove | K::Recycle)) = at(cx, pos) {
                power::toggle(cx.edits, p);
            }
        }
        Ask::Toggle { pos, by: Some(by) } => {
            let q = IVec3::from(pos);
            if let Some((c, K::Computer)) = at(cx, by)
                && on(cx.edits.get(c), "powered")
                && cx.edits.devices(c).contains(&q)
            {
                power::toggle(cx.edits, q);
            }
        }
        Ask::Pick { pos, recipe } => {
            if let Some((p, K::Workbench)) = at(cx, pos)
                && (recipe as usize) <= crate::table::recipes().bench.len()
            {
                let h = cx.edits.home(p);
                h.recipe = if h.recipe == recipe { 0 } else { recipe };
            }
        }
        Ask::Alone(pos) => {
            if let Some((p, K::Workbench)) = at(cx, pos) {
                let h = cx.edits.home(p);
                h.alone = !h.alone;
            }
        }
        Ask::Near { pos, seen } => {
            if let Some((p, K::Workbench)) = at(cx, pos) {
                let stock = bench::around(cx.edits, p);
                if mark(&stock) != seen {
                    tell.reply(Tell::Near(stock.into_iter().map(|(id, n)| (name(id).to_string(), n)).collect()));
                }
            }
        }
        Ask::Make { pos, all } => {
            if let Some((p, K::Workbench)) = at(cx, pos) {
                make(cx, p, all);
            }
        }
        Ask::Boxes(pos) => {
            if let Some((_, K::PostBox)) = at(cx, pos) {
                tell.reply(Tell::Boxes(bench::mailboxes(cx.edits).into_iter().map(|(p, n)| (p.to_array(), n)).collect()));
            }
        }
        Ask::Mail { pos, to, note } => {
            if let Some((p, K::PostBox)) = at(cx, pos) {
                let sender = cx.player.name.clone();
                match bench::send(cx.edits, p, to.into(), &sender, &note) {
                    Ok(()) => tell.reply(Tell::Mailed(Ok(()))),
                    Err("") => {}
                    Err(e) => tell.reply(Tell::Mailed(Err(e.into()))),
                }
            }
        }
        Ask::Name { pos, name } => {
            if let Some((p, _)) = at(cx, pos) {
                bench::rename(cx.edits, p, name.trim());
            }
        }
        Ask::Paint { pos, image } => {
            if let Some((p, _)) = at(cx, pos) {
                bench::paint(cx.edits, p, &image);
            }
        }
        Ask::Test(what) => crate::views::stage(&what, cx, tell),
    }
}

pub fn register(r: &mut Registrar, on_tell: impl Fn(Tell) + Send + Sync + 'static) -> (Payload<Ask>, Payload<Tell>) {
    let told: Arc<OnceLock<Payload<Tell>>> = Arc::default();
    let mut p = r.payloads("1").executes_on(HandlerThread::Main);
    let tell = p.play_to_client("tell", of(write::<Tell>, read::<Tell>), on_tell);
    let to = told.clone();
    let ask = p.play_to_server("ask", of(write::<Ask>, read::<Ask>), move |a, _, ctx| {
        let Some(tell) = to.get().cloned() else { return };
        ctx.cmd(Cmd::edit(move |cx| serve(a.clone(), cx, &tell)));
    });
    let _ = told.set(tell.clone());
    (ask, tell)
}
