//! 按键：放下、翻起头上的夜视仪（O），开关背上的电子战背包（L）。

use crate::{is_reb, piece};
use modapi::client::actions::ClientActionsRegistrar;
use modapi::client::event::{ClientEvents, ClientTickPost};
use modapi::client::{ClientRegistrar, KeyMapping};
use modapi::payload::{RegisterPayloads, byte_buf_codecs::BOOL};
use modapi::{Cmd, EditCx, Prio, Registrar, Stack};

/// USB HID 键码。
const O: i32 = 18;
const L: i32 = 15;
const CATEGORY: &str = "warbornrenewed:warbornrenewed";

fn nvg(s: &Stack) -> bool {
    piece(s.id).is_some_and(|p| p.vision > 0)
}

/// NVGToggleHandler（`reb` 是假）、RebBackpackToggleHandler（没有声音；干扰无人机要 wrbdrones 模组，这里只有开关和提示）。
fn flip(cx: &mut EditCx, reb: bool) {
    let it = if reb { cx.items.extra.slot_mut("curios:back").and_then(Option::as_mut).filter(|s| is_reb(s.id)) } else { cx.items.armor[3].as_mut().filter(|s| nvg(s)) };
    if let Some(s) = it {
        s.tag ^= 1;
    }
}

pub fn register(r: &mut Registrar) {
    let toggle = r.payloads("1").play_to_server("toggle", BOOL, |reb, _, ctx| ctx.cmd(Cmd::edit(move |cx| flip(cx, reb))));
    let key = |r: &mut Registrar, name, code| r.register_key_mapping(KeyMapping::new(name, code, CATEGORY));
    let (o, l) = (key(r, "key.warbornrenewed.nvg_toggle", O), key(r, "key.warbornrenewed.reb_backpack_toggle", L));
    let actions = r.client_actions();
    r.on_client::<ClientTickPost>(Prio::Normal, move |t| {
        while o.consume_click() {
            let Some(p) = t.player.filter(|_| t.in_world) else { continue };
            // 头上不是夜视仪的，什么都不变
            let Some(helmet) = p.armor()[3].clone().filter(nvg) else { continue };
            // WarbornSoundPlayer.playVisionToggle：开 0.95、关 1.05 的音调
            let (name, pitch) = if helmet.tag & 1 == 0 { ("nvg_enable", 0.95) } else { ("nvg_disable", 1.05) };
            actions.play_sound("player", format!("warbornrenewed:vision.{name}"), None, 1.0, pitch);
            toggle.send_to_server(false);
        }
        while l.consume_click() {
            if t.in_world {
                toggle.send_to_server(true);
            }
        }
    });
}
