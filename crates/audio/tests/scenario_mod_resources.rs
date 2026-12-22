//! 场景测试：mod-resources 的「声音」（openspec 变更 mod-registry，任务 11.2，
//! 规格 `openspec/changes/mod-registry/specs/mod-resources/spec.md`，design.md D9）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! "播放声音事件" 在 audio 这一层是：按事件 id 查声音事件表（[`SoundEvents::get`]）→ 取声音名对应的文件（[`sound_file`]）→
//! 从模组 jar 读出 ogg（[`read_mod_sound`]）→ 解码（[`audio::decode_ogg`]）。不开声卡。
//! 窗户 jar 从 `modtest::windows_jar()` 拿（本机 `run/mods/`，只读），模组 jar 表用 `modjar::Jars::scan` 自己建，不装全局。

use audio::{SoundEvents, read_mod_sound, sound_file};
use modjar::Jars;

/// 只有窗户 jar 的模组 jar 表（扫 `run/mods/`，只留 mcwwindows）。
fn windows_jars() -> Jars {
    let jar = modtest::windows_jar();
    let dir = jar.parent().expect("窗户 jar 应在 run/mods 目录里");
    let mut j = Jars::scan(dir).unwrap_or_else(|e| panic!("扫 {} 失败：{e}", dir.display()));
    j.check(&["mcwwindows"], &[("mcwwindows", "2.4.3")]);
    assert!(j.by_mod("mcwwindows").is_some(), "run/mods 里应认出窗户模组");
    j
}

// mod-resources / 声音 / 窗户的声音
#[test]
fn window_open_sound() {
    let jars = windows_jars();
    let mut ev = SoundEvents::new();
    ev.add_mod_jars(&jars);
    let list = ev.get("mcwwindows:block.window_open").expect("应有声音事件 mcwwindows:block.window_open");
    assert_eq!(list.len(), 1, "窗户 jar 的 sounds.json 里 block.window_open 只有一个声音：{list:?}");
    let s = &list[0];
    assert!(!s.is_event, "block.window_open 的声音是文件，不是引用别的事件：{s:?}");
    assert_eq!(s.name, "mcwwindows:block/window_open");
    // 解码的是窗户 jar 里的 assets/mcwwindows/sounds/block/window_open.ogg
    let path = "assets/mcwwindows/sounds/block/window_open.ogg";
    assert_eq!(sound_file(&s.name), ("mcwwindows".to_string(), path.to_string()));
    let bytes = read_mod_sound(&jars, &s.name).unwrap_or_else(|| panic!("应从窗户 jar 读到 {}", s.name));
    let in_jar = jars.by_mod("mcwwindows").unwrap().read(path).unwrap_or_else(|| panic!("窗户 jar 里应有 {path}"));
    assert_eq!(bytes, in_jar, "读到的应是窗户 jar 里的 {path}");
    let clip = audio::decode_ogg(bytes).unwrap_or_else(|e| panic!("解不了 {path}：{e}"));
    assert!(!clip.samples.is_empty(), "解出来的采样数应大于 0");
    assert!(clip.rate > 0);
}
