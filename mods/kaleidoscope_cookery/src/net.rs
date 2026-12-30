//! 客户端说的两件事：潜行挥一下便当袋、潜行对着空气挥包子（`onEntitySwing`、`SimpleC2SModMessage`）。

use modapi::payload::{CodecError, HandlerThread, Reader, RegisterPayloads, Writer, of};
use modapi::{Cmd, DVec3, GameMode, MobsCx, Payload, Registrar};

use crate::hand::{pack, packed};
use crate::lunch;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// 袋子里的全倒回背包。
    Empty,
    /// 把包子扔出去。
    Throw,
}

fn write(o: &mut Writer, a: &Ask) -> Result<(), CodecError> {
    o.write_byte_array(&[*a as u8])
}

fn read(i: &mut Reader) -> Result<Ask, CodecError> {
    match i.read_byte_array()? {
        [0] => Ok(Ask::Empty),
        [1] => Ok(Ask::Throw),
        other => Err(CodecError::new(format!("没有这种请求 {other:?}"))),
    }
}

/// 客户端来的一样请求，查过才做。
pub fn serve(a: Ask, cx: &mut MobsCx) {
    let p = cx.player;
    if !p.alive() || p.mode == GameMode::Spectator || !p.keys.shift {
        return;
    }
    let i = cx.items.selected;
    let Some(s) = cx.items.slots[i].clone() else { return };
    let lv = &mut *cx.edits.lv;
    match (a, s.name()) {
        (Ask::Empty, "kaleidoscope_cookery:transmutation_lunch_bag") if packed(&s) => {
            cx.cmds.extend(lunch::items(&s).into_iter().flatten().map(Cmd::Give));
            cx.items.slots[i] = Some(pack(s, &[]));
            let pitch = 0.8 + lv.float() * 0.4;
            lv.sound_at(p.pos, "item.bundle.drop_contents", 0.8, pitch);
        }
        (Ask::Throw, "kaleidoscope_cookery:baozi") => {
            let pitch = 0.4 / (lv.float() * 0.4 + 0.8);
            lv.sound_at(p.pos, "entity.snowball.throw", 0.5, pitch);
            // Projectile.shootFromRotation：速度 1.5，偏一点，加上人自己的速度
            let mut off = || (lv.float() - lv.float()) as f64 * 0.0172275;
            let dir = p.look_vector().as_dvec3() + DVec3::new(off(), off(), off());
            let own = p.known_movement();
            let own = DVec3::new(own.x, if p.on_ground { 0.0 } else { own.y }, own.z);
            let from = p.pos + DVec3::Y * (p.eye_height as f64 - 0.1);
            lv.throw_item(from, dir * 1.5 + own, s.clone(), 0.03, cx.id);
            cx.items.slots[i] = s.with(s.count - 1);
        }
        _ => {}
    }
}

pub fn register(r: &mut Registrar) -> Payload<Ask> {
    let mut p = r.payloads("1").executes_on(HandlerThread::Main);
    p.play_to_server("ask", of(write, read), |a, _, ctx| ctx.cmd(Cmd::edit_mobs(move |cx| serve(a, cx))))
}
