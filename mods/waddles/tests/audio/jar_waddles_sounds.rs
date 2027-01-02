//! 单独成一个程序：隔离音频依赖，避免 game 经 Waddles 开发依赖到达 audio 与 cpal。
//! 场景测试：waddles 的「叫声」里的"四个声音都解得出来"（openspec 变更 mod-entities，specs/waddles/spec.md）。
//! 要读本机 `run/mods/` 里的 Waddles jar（只读），jar 不在时测试失败。
//!
//! "播放声音事件"在 audio 这一层是：按事件 id 查声音事件表（[`SoundEvents::get`]）→
//! 取声音名对应的文件（[`sound_file`]）→ 从模组 jar 读出 ogg（[`read_mod_sound`]）→ 解码（[`audio::decode_ogg`]）。不开声卡。
//! 模组 jar 表用 `modjar::Jars::scan` 扫 `run/mods/` 自己建（只留 waddles），不装全局。

use audio::{SoundEvents, read_mod_sound, sound_file};
use modjar::Jars;

/// Waddles 模组 jar 的文件名。
const WADDLES_JAR: &str = "Waddles-neoforge-26.3-0.15.0.jar";

/// 只有 Waddles jar 的模组 jar 表（扫 `run/mods/`，只留 waddles）。jar 不在时 panic。
fn waddles_jars() -> Jars {
    // 独立测试包在 mods/waddles/tests
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).expect("仓库根目录");
    let dir = root.join("run").join("mods");
    let jar = dir.join(WADDLES_JAR);
    if !jar.is_file() {
        panic!("缺 Waddles 模组的 jar：把 {WADDLES_JAR} 放到仓库的 run/mods 目录里（jar 不随程序分发，找的是 {}）", dir.display());
    }
    let mut j = Jars::scan(&dir).unwrap_or_else(|e| panic!("扫 {} 失败：{e}", dir.display()));
    j.check(&["waddles"], &[("waddles", "0.15.0")]);
    assert!(j.by_mod("waddles").is_some(), "run/mods 里应认出 Waddles 模组");
    j
}

// waddles / 叫声 / 四个声音都解得出来
#[test]
fn four_sounds_decode() {
    let jars = waddles_jars();
    let mut ev = SoundEvents::new();
    ev.add_mod_jars(&jars);
    let cases = [
        ("waddles:adelie.ambient", "waddles:adelie_ambient", "assets/waddles/sounds/adelie_ambient.ogg"),
        ("waddles:adelie.baby.ambient", "waddles:adelie_baby_ambient", "assets/waddles/sounds/adelie_baby_ambient.ogg"),
        ("waddles:adelie.hurt", "waddles:adelie_hurt", "assets/waddles/sounds/adelie_hurt.ogg"),
        ("waddles:adelie.death", "waddles:adelie_death", "assets/waddles/sounds/adelie_death.ogg"),
    ];
    for (event, sound, path) in cases {
        let list = ev.get(event).unwrap_or_else(|| panic!("应有声音事件 {event}"));
        assert_eq!(list.len(), 1, "Waddles jar 的 sounds.json 里 {event} 只有一个声音：{list:?}");
        let s = &list[0];
        assert!(!s.is_event, "{event} 的声音是文件，不是引用别的事件：{s:?}");
        assert_eq!(s.name, sound, "{event} 的声音名");
        // 解码的是 Waddles jar 里的 path
        assert_eq!(sound_file(&s.name), ("waddles".to_string(), path.to_string()), "{event} 对应的文件");
        let bytes = read_mod_sound(&jars, &s.name).unwrap_or_else(|| panic!("应从 Waddles jar 读到 {}", s.name));
        let in_jar = jars.by_mod("waddles").unwrap().read(path).unwrap_or_else(|| panic!("Waddles jar 里应有 {path}"));
        assert_eq!(bytes, in_jar, "{event} 读到的应是 Waddles jar 里的 {path}");
        let clip = audio::decode_ogg(bytes).unwrap_or_else(|e| panic!("解不了 {path}：{e}"));
        assert!(!clip.samples.is_empty(), "{path} 解出来的采样数应大于 0");
        assert!(clip.rate > 0, "{path} 的采样率应大于 0");
    }
}
