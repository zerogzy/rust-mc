//! 场景测试：模组自带的文字（openspec 变更 ftb-essentials-mod，`specs/mod-server-commands/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。界面不给原版 jar 和资源索引（`Gui::new(None, None, ..)`），
//! 语言表里只有游戏自带的和测试模组登记的，不读本机文件。这份规格其余的场景在 `crates/game/tests/scenario_mod_server_commands.rs`。

use crate::gui::Gui;
use sim::hooks::{Env, ModDef, Registrar, build};
use std::sync::Arc;

/// 两种语言都有的键。
const HELLO: &str = "commands.rmc_test_lang.hello";
/// 只有 `en_us` 有的键。
const ONLY_EN: &str = "commands.rmc_test_lang.only_en";

static MOD: ModDef = ModDef { id: "rmc_test_lang", deps: &[], init };

fn init(r: &mut Registrar) {
    r.language("zh_cn", r#"{"commands.rmc_test_lang.hello": "你好"}"#);
    r.language("en_us", r#"{"commands.rmc_test_lang.hello": "Hello", "commands.rmc_test_lang.only_en": "Only English"}"#);
}

/// 装着测试模组、语言是 `code` 的界面。
fn gui(code: &str) -> Gui {
    let mut g = Gui::new(None, None, "en_us");
    g.mod_hooks = Some(Arc::new(build(&[&MOD], &Env::default()).unwrap_or_else(|e| panic!("测试模组应通过启动检查：{e}"))));
    g.load_lang(code);
    g
}

// mod-server-commands / 模组自带的文字 / 中文
#[test]
fn 中文() {
    let g = gui("zh_cn");
    assert_eq!(g.tr(HELLO), "你好");
    // 需求正文：当前语言没有的键用 en_us 的
    assert_eq!(g.tr(ONLY_EN), "Only English");
}

// mod-server-commands / 模组自带的文字 / 没有这种语言
#[test]
fn 没有这种语言用英文() {
    let g = gui("ja_jp");
    assert_eq!((g.tr(HELLO), g.tr(ONLY_EN)), ("Hello".to_string(), "Only English".to_string()));
}

// mod-server-commands / 模组自带的文字 / 表写坏了
#[test]
fn 表写坏了启动失败() {
    static BAD: ModDef = ModDef { id: "rmc_test_badlang", deps: &[], init: |r| r.language("fr_fr", r#"{"a": "#) };
    let e = build(&[&BAD], &Env::default()).err().expect("语言表不是合法的 json，应启动失败");
    assert!(e.contains("rmc_test_badlang") && e.contains("fr_fr"), "报错里应有模组 id 和语言代码：{e}");
}
