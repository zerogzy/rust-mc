//! 截图自测 `--ui-test cc_system_devices:<什么>`：`cc` 开系统电脑的界面，`ccpocket` 开口袋电脑的界面，`cchand` 拿着开着的口袋电脑，
//! `ccaudio` 开一台在放正弦波的电脑。开机先跑一段带中文的 startup。

use modapi::{EditCx, IVec3, Stack, reg};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::host;
use crate::server::Host;

/// 这个进程是带着 `--ui-test` 开的：服务端只认自己这边的截图自测，不听别的客户端说摆就摆。
pub static ON: AtomicBool = AtomicBool::new(false);

const HELLO: &str = "term.setTextColor(colors.yellow) print(os.version()) term.setTextColor(colors.white)\nuterm.print(\"你好，世界！系统电脑\")\nterm.blit(\"colours\", \"0123456\", \"fedcba9\") print()\n";
const TONE: &str = "local s = {} for i = 1, 48000 do s[i] = math.floor(math.sin(i / 48000 * 2 * math.pi * 440) * 100) end print(speaker.playAudio(s, 1))\n";

pub fn stage(h: &Host, what: &str, cx: &mut EditCx) {
    if !ON.load(Relaxed) {
        return;
    }
    let Some(all) = host::of(cx.edits) else { return };
    // 先定好编号，把开机程序写进它的盘里
    let id = {
        let mut g = all.lock();
        let m = g.machines(cx.edits);
        let id = m.next_id();
        let disk = m.dir.join("computer").join(id.to_string());
        let _ = std::fs::create_dir_all(&disk);
        let _ = std::fs::write(disk.join("startup.lua"), if what == "ccaudio" { TONE } else { HELLO });
        id
    };
    match what {
        "cc" | "ccaudio" => {
            let p = cx.player.pos.floor().as_ivec3() + IVec3::new(0, 0, 2);
            cx.edits.set(p, reg().with(reg().default_of(host::COMPUTER).unwrap_or(modapi::AIR), "facing", "north"));
            if let Some(u) = host::unit_mut(cx.edits, p) {
                u.id = Some(id);
            }
            h.open_block(p, cx);
        }
        "ccpocket" | "cchand" => {
            let mut s = Stack::named(host::POCKET, 1);
            if let Some(s) = &mut s {
                host::set_item_state(s, id, true);
            }
            let i = cx.items.selected;
            (cx.items.slots[i], cx.items.slots[36]) = (s, None);
            if what == "ccpocket" {
                h.open_pocket(false, cx);
            }
        }
        _ => {}
    }
}
