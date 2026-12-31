//! 场景测试：几个人一起用、口袋电脑、声音（`specs/cc-system-devices` 的「联机」「口袋电脑」「声音」）。

use crate::rig::{AT, FEET, Rig, st};
use cc_system_devices::host::item_state;
use cc_system_devices::input::CcInput;
use cc_system_devices::net::{Ask, Tell};
use glam::DVec3;
use modapi::client::screen::Screen;

const POCKET: &str = "cc_system_devices:system_pocket_computer";

// cc-system-devices / 联机 / 两个人看着同一台
#[test]
fn 两个人看着同一台() {
    let mut r = Rig::new();
    let yi = r.join();
    let id = r.open();
    assert!(r.yi.iter().all(|t| !matches!(t, Tell::Screen(_) | Tell::Open { .. })), "没打开的人收不到屏幕");
    r.yi_clicks(yi);
    assert!(r.yi.iter().any(|t| matches!(t, Tell::Open { id: i, pocket: false } if *i == id)), "同一台");
    r.types("abc");
    r.line("> abc");
    r.shows("甲敲的字", |r| r.yi_rows().is_some_and(|l| l.iter().any(|l| l == "> abc")));
    // 乙也开着，他敲的也算
    for c in *b"de" {
        r.yi_says(yi, Ask::Input { id, input: CcInput::Char(c) });
    }
    r.line("> abcde");
}

// cc-system-devices / 联机 / 不是他开着的
#[test]
fn 不是他开着的() {
    let mut r = Rig::new();
    let yi = r.join();
    let id = r.open();
    r.yi_says(yi, Ask::Input { id, input: CcInput::Shutdown });
    // 电脑按先后办：甲后敲的都显示了，前面要是有关机也早办了
    r.types("type rom");
    r.enter();
    r.line("directory");
    assert!(r.on(), "还开着");
    assert_eq!(r.yi_rows(), None);
    // 开着的人自己关得掉
    r.app.ask(Ask::Input { id, input: CcInput::Shutdown });
    r.shows("关机", |r| !r.on());
}

// cc-system-devices / 联机 / 走远了：界面关掉，再说的不算
#[test]
fn 走远了() {
    let mut r = Rig::new();
    let id = r.open();
    r.g.player.pos = FEET + DVec3::new(0.0, 0.0, -20.0);
    r.shows("界面关掉", |r| r.page.is_none());
    r.app.ask(Ask::Input { id, input: CcInput::Shutdown });
    for _ in 0..20 {
        r.tick();
    }
    r.g.player.pos = FEET;
    r.click();
    r.line(">");
    assert_eq!(r.rows().iter().filter(|l| *l == ">").count(), 1, "没有重新开机：{:#?}", r.rows());
}

// cc-system-devices / 口袋电脑 / 拿着用
#[test]
fn 口袋电脑() {
    let mut r = Rig::new();
    r.g.inv.items[0] = st(POCKET);
    r.g.inv.selected = 0;
    r.g.act(game::Action::UseItem, &mut r.w);
    r.tick();
    let id = r.opened();
    assert!(matches!(r.told.iter().rev().find(|t| matches!(t, Tell::Open { .. })), Some(Tell::Open { pocket: true, .. })));
    r.line(">");
    r.types("type rom");
    r.enter();
    r.line("directory");
    assert_eq!(item_state(&r.g.inv.items[0].clone().unwrap()), (Some(id), true), "物品记着编号和开着");
    assert!(r.told.iter().any(|t| matches!(t, Tell::Looks(l) if l.iter().any(|l| l.0 == id && l.1 > 0))), "手上的模型亮着");
    // 关掉界面以后就不是他开着的了；手上那台接着看得到
    let last = r.rows();
    r.page().removed();
    r.page = None;
    r.tick();
    r.app.ask(Ask::Input { id, input: CcInput::Shutdown });
    for _ in 0..60 {
        r.tick();
    }
    let seen = r.app.screen(id).expect("手上那台的屏幕还在");
    assert_eq!((seen.on, crate::rig::rows(&seen)), (true, last));
    // 换下去的不能接着用
    r.g.act(game::Action::UseItem, &mut r.w);
    r.tick();
    assert!(r.page.is_some());
    r.g.inv.items[0] = None;
    r.shows("界面关掉", |r| r.page.is_none());
}

// cc-system-devices / 声音 / 扬声器：附近的人听得到，在电脑那儿响，拆了就停
#[test]
fn 扬声器() {
    let mut r = Rig::new();
    r.write(0, "beep.lua", "local s = {} for i = 1, 4800 do s[i] = i % 100 end speaker.playAudio(s, 1) print('played')");
    r.open();
    r.types("beep");
    r.enter();
    r.line("played");
    let heard = |t: &Tell| if let Tell::Pcm { key, at, samples } = t { Some((*key, *at, samples.len())) } else { None };
    r.shows("样本", |r| r.told.iter().any(|t| heard(t).is_some()));
    let (key, at, n) = r.told.iter().find_map(heard).unwrap();
    assert_eq!((at.pos, at.volume, at.attenuation, n), (Some(AT.as_dvec3() + 0.5), 1.0, 16.0, 4800));
    r.edit(|e| e.dig_quiet(AT, None, false));
    r.shows("停下", |r| r.told.iter().any(|t| matches!(t, Tell::Stop { key: k } if *k == key)));
}

// cc-system-devices / 声音 / mp3：分块发、到齐了和原来一样；走出范围停
#[test]
fn 放音乐() {
    let mut r = Rig::new();
    // MPEG 1 第三层、128 kbit/s、44.1 kHz 的帧头
    let song: Vec<u8> = (0..200).flat_map(|i| [0xFF, 0xFB, 0x90, 0x00].into_iter().chain(std::iter::repeat_n(i as u8, 413))).collect();
    r.write(0, "song.mp3", &song);
    r.write(0, "music.lua", "audio.setRange(8) audio.play('song.mp3', true) print('played')");
    r.open();
    r.types("music");
    r.enter();
    r.line("played");
    r.shows("到齐了", |r| r.told.iter().any(|t| matches!(t, Tell::Mp3 { last: true, .. })));
    let parts: Vec<_> = r.told.iter().filter_map(|t| if let Tell::Mp3 { key, looping, at, bytes, .. } = t { Some((*key, *looping, *at, bytes.clone())) } else { None }).collect();
    assert!(parts.len() > 1 && parts.iter().all(|p| p.0 == parts[0].0 && p.1 && p.2.attenuation == 8.0 && p.2.pos == Some(AT.as_dvec3() + 0.5)));
    assert_eq!(parts.iter().flat_map(|p| p.3.clone()).collect::<Vec<_>>(), song);
    r.told.clear();
    r.g.player.pos = FEET + DVec3::new(0.0, 0.0, -20.0);
    r.shows("走出范围停", |r| r.told.iter().any(|t| matches!(t, Tell::Stop { key } if *key == parts[0].0)));
}
