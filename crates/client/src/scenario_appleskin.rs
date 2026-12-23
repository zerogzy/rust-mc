//! 场景测试：能力 `appleskin` 里要读本机 `run/mods/` 里 AppleSkin jar 的场景（openspec 变更 mod-client-ui，design.md D12）。
//! 在 `tools/ci/test.ps1` 的本机清单里；jar 不在时失败，不静默跳过。别的场景在 `mods/appleskin/tests/scenario_appleskin.rs`。

use crate::gui::Gui;

/// AppleSkin 的 jar 文件名。
const JAR: &str = "appleskin-neoforge-mc26.3-3.0.10.jar";

// appleskin / AppleSkin 在模组列表里 / 图标图从 jar 读到
#[test]
fn icons_from_jar() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let dir = root.join("run").join("mods");
    assert!(dir.join(JAR).is_file(), "缺 AppleSkin 的 jar：把 {JAR} 放到 {}", dir.display());
    let jars = modjar::Jars::scan(&dir).unwrap_or_else(|e| panic!("扫 {} 失败：{e}", dir.display()));
    assert!(jars.by_mod("appleskin").is_some(), "扫 {} 没认出 appleskin 模组（{JAR} 应放在这里）", dir.display());

    let mut gui = Gui::new(None, None, "en_us");
    gui.mod_jars = Some(Box::leak(Box::new(jars)));
    let log = world::log::Capture::start();
    let id = "appleskin:textures/icons.png";
    let r = gui.mod_texture(id);
    let r = r.unwrap_or_else(|| panic!("应从 jar 取到贴图 {id}，警告：{:?}", log.lines()));
    assert_eq!((r.w, r.h), (256, 256), "贴图 {id} 的大小应是 256×256");
    let warned: Vec<String> = log.lines().into_iter().filter(|l| l.contains(id)).collect();
    assert!(warned.is_empty(), "取贴图 {id} 时不应有警告，实际有：{warned:?}");
}
