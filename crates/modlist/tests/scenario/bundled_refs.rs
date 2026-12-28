//! 场景测试：能力 mod-resources「按命名空间读资源」。把各模组自带的资源照启动时那样全加进一张表，
//! 模型里写的父模型、贴图都要读得到，读不到的画出来是粉黑格子。

use modjar::Jars;
use serde_json::Value;

/// 原模组的 jar 里本来就没有的。
const MISSING: &[&str] = &["assets/kaleidoscope_tavern/textures/block/deco/sandwich_board/base.png"];

// mod-resources / 按命名空间读资源 / 引用了不存在的贴图：自带的资源里不能有这种引用
#[test]
fn every_reference_is_found() {
    let mut jars = Jars::empty();
    for id in modlist::OPTIONAL {
        if let Some(files) = modlist::resources(id) {
            jars.add_bundled(id, files);
        }
    }
    let (mut seen, mut bad) = (0, Vec::new());
    for j in &jars.jars {
        for name in j.list("assets/").iter().filter(|n| n.contains("/models/") && n.ends_with(".json")) {
            let v: Value = serde_json::from_slice(modjar::strip_bom(&j.read(name).unwrap())).unwrap_or_else(|e| panic!("{name}：{e}"));
            let file = |r: &str, dir: &str, ext: &str| r.split_once(':').filter(|r| r.0 != "minecraft").map(|(ns, p)| (ns.to_owned(), format!("assets/{ns}/{dir}/{p}.{ext}")));
            let parent = v["parent"].as_str().and_then(|p| file(p, "models", "json"));
            let textures = v["textures"].as_object().into_iter().flatten().filter_map(|(_, t)| file(t.as_str().or(t["sprite"].as_str())?, "textures", "png"));
            for (ns, want) in parent.into_iter().chain(textures) {
                seen += 1;
                if jars.read(&ns, &want).is_none() && !MISSING.contains(&want.as_str()) {
                    bad.push(format!("{name} → {want}"));
                }
            }
        }
    }
    assert!(seen > 1000, "前提：查到了引用，只有 {seen} 条");
    assert!(bad.is_empty(), "读不到：{bad:#?}");
    // 代码里直接按名字要的，不在模型里：系统电脑的界面
    for n in ["gui/border_advanced", "gui/term_font", "gui/sprites/buttons/turned_on"] {
        assert!(jars.read("computercraft", &format!("assets/computercraft/textures/{n}.png")).is_some(), "{n}");
    }
}
