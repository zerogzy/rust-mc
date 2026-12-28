//! 客户端说的几件事：快捷界面里换一格、全收回去、忘掉一格记的东西；按着 Caps Lock 把两叠一样的热菜并到一起
//! （RackCommand、`network/*`）。

use modapi::payload::{CodecError, HandlerThread, Reader, RegisterPayloads, Writer, of};
use modapi::{Cmd, EditCx, GameMode, IVec3, Payload, Registrar, serde_json};
use serde::{Deserialize, Serialize};

use crate::{rack, rec};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// 把这个架子第几格拿到手上。
    Swap([i32; 3], u8),
    Deposit([i32; 3]),
    /// 空着的格子忘掉原来放什么。
    Forget([i32; 3], u8),
    /// 鼠标上拿着的热菜并进背包第几格。
    Merge(u8),
}

fn write(o: &mut Writer, a: &Ask) -> Result<(), CodecError> {
    o.write_byte_array(&serde_json::to_vec(a).map_err(|e| CodecError::new(e.to_string()))?)
}

fn read(i: &mut Reader) -> Result<Ask, CodecError> {
    serde_json::from_slice(i.read_byte_array()?.as_ref()).map_err(|e| CodecError::new(format!("读不懂的请求：{e}")))
}

/// 客户端来的一样请求，查过才做。
pub fn serve(a: Ask, cx: &mut EditCx) {
    if !cx.player.alive() || cx.player.mode == GameMode::Spectator {
        return;
    }
    match a {
        Ask::Swap(p, k) => rack::swap(cx, IVec3::from(p), k as usize),
        Ask::Deposit(p) => rack::deposit_all(cx, IVec3::from(p)),
        Ask::Forget(p, k) => rack::forget(cx, IVec3::from(p), k as usize),
        Ask::Merge(i) => {
            let now = cx.edits.lv.time;
            if let Some(Some(s)) = cx.items.slots.get_mut(..36).and_then(|s| s.get_mut(i as usize)) {
                rec::merge_hot(now, s, &mut cx.items.carried);
            }
        }
    }
}

pub fn register(r: &mut Registrar) -> Payload<Ask> {
    let mut p = r.payloads("1").executes_on(HandlerThread::Main);
    p.play_to_server("ask", of(write, read), |a, _, ctx| ctx.cmd(Cmd::edit(move |cx| serve(a, cx))))
}
