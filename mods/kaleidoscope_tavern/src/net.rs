//! 在网络上走的：黑板、立牌写好的字，潜行挥空倒掉雪克杯；服务端叫客户端打开写字界面。照原模组 `TextUpdateC2SMessage`、
//! `ClearShakerC2SMessage`。

use modapi::payload::{CodecError, HandlerThread, Reader, RegisterPayloads, Writer, of};
use modapi::{BlockCtx, Cmd, EditCx, GameMode, IVec3, Payload, Registrar};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::client::Shared;
use crate::decor::write_text;
use crate::shaker::Mix;
use crate::table::own;

type Pos = [i32; 3];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// `align`：0 左 1 中 2 右。
    Write { pos: Pos, text: String, align: u8 },
    /// 倒掉手里雪克杯里的东西。
    Clear,
}

/// 打开写字界面。字从方块实体里看得到，不用带。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tell(pub Pos);

/// 叫右键的那个玩家打开写字界面。
#[derive(Clone)]
pub struct Open(Payload<Tell>);

impl Open {
    pub fn show(&self, c: &mut BlockCtx, at: IVec3) {
        let open = self.clone();
        c.cmd(Cmd::edit(move |_| open.tell(at)));
    }

    /// 正在服务的那个玩家。
    pub fn tell(&self, at: IVec3) {
        self.0.reply(Tell(at.to_array()));
    }
}

fn write<T: Serialize>(o: &mut Writer, v: &T) -> Result<(), CodecError> {
    let b = serde_json::to_vec(v).map_err(|e| CodecError::new(e.to_string()))?;
    o.write_byte_array(&b)
}

fn read<T: DeserializeOwned>(i: &mut Reader) -> Result<T, CodecError> {
    serde_json::from_slice(i.read_byte_array()?).map_err(|e| CodecError::new(e.to_string()))
}

/// 客户端来的一样请求，查过才做。
pub fn serve(a: &Ask, cx: &mut EditCx) {
    if !cx.player.alive() || cx.player.mode == GameMode::Spectator {
        return;
    }
    match a {
        Ask::Write { pos, text, align } => write_text(cx.edits, IVec3::from(*pos), text, *align, cx.player.pos),
        Ask::Clear => {
            let i = cx.items.selected;
            if let Some(s) = cx.items.slots[i].clone().filter(|s| own(s) == Some("shaker") && !Mix::of(s).is_empty()) {
                cx.items.slots[i] = Some(Mix::default().write(s));
                cx.edits.lv.sound_at(cx.player.pos, "item.bottle.fill", 1.0, 1.0);
            }
        }
    }
}

pub fn register(r: &mut Registrar, app: Shared) -> (Payload<Ask>, Open) {
    let mut p = r.payloads("1").executes_on(HandlerThread::Main);
    let tell = p.play_to_client("tell", of(write::<Tell>, read::<Tell>), move |t| app.tell(t));
    let ask = p.play_to_server("ask", of(write::<Ask>, read::<Ask>), move |a, _, ctx| ctx.cmd(Cmd::edit(move |cx| serve(&a, cx))));
    (ask, Open(tell))
}
