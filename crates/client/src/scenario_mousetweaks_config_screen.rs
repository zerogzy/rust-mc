//! 场景测试：Mouse Tweaks 的设置界面（openspec 变更 mod-client-events，`specs/mod-screens/spec.md` 最后一条需求）。
//!
//! 从标题画面的“模组”页点进去，输入都走测试台 [`Stage`] 的真实流程；手势用的配置从行为看：对一个箱子界面派发滚轮，看挪没挪物品。
//! 配置目录是临时的，测完自动删，不碰 `run/`。

use crate::gui::Gui;
use crate::testkit::with_port;
use crate::gui::modscreen::{ModScreen, MouseIn, dispatch};
use crate::gui::screen::{Screen, SlotRef};
use crate::inventory::Inventory;
use crate::ui_stage::Stage;
use modapi::client::screen::{Widget, WidgetKind};
use modapi::client::{ClientContent, ContainerScreen};
use modtest::ConfigDir;
use sim::item::Stack;
use std::sync::Arc;

const CFG: &str = "MouseTweaks.cfg";
const DEFAULTS: &str = "RMBTweak=1\nLMBTweakWithItem=1\nLMBTweakWithoutItem=1\nWheelTweak=1\nWheelSearchOrder=1\nWheelScrollDirection=0\nScrollItemScaling=0\nDebug=0\n";

/// 只装 Mouse Tweaks，从 `dir` 加载配置，停在标题画面（英文，427×240）。
fn title_in(dir: &ConfigDir) -> Stage {
    let mods = modlist::selected(Some(&["mousetweaks"])).unwrap_or_else(|e| panic!("模组列表里应有 mousetweaks：{e}"));
    let hooks = modapi::build(&mods, &modapi::Env::default()).unwrap_or_else(|e| panic!("只装 mousetweaks 时应启动成功：{e}"));
    hooks.load_configs(dir.path()).unwrap_or_else(|e| panic!("加载配置应成功：{e}"));
    let s = Stage::title(Arc::new(hooks));
    assert_eq!(s.g.size, (427.0, 240.0), "前提：界面大小是 427×240");
    s
}

/// 从标题画面经“模组”页打开设置界面。
fn open_config(s: &mut Stage) {
    s.click_menu("Open(Mods)");
    assert_eq!(s.current(), Some("minecraft:menu/mods"), "前提：在“模组”页");
    s.click_menu("ModConfig(0)");
    assert!(s.current().is_some_and(|id| !id.starts_with("minecraft:")), "应打开模组的设置界面，现在是 {:?}", s.current());
}

/// 循环按钮上的字，按放的先后。
fn cycle_labels(s: &Stage) -> Vec<String> {
    s.widgets().iter().filter(|w| matches!(w.kind, WidgetKind::Cycle { .. })).map(|w| s.label(w)).collect()
}

/// 字以 `text` 开头的那个控件。
fn find<'a>(s: &'a Stage, text: &str) -> &'a Widget {
    let hits: Vec<&Widget> = s.widgets().iter().filter(|w| s.label(w).starts_with(text)).collect();
    assert_eq!(hits.len(), 1, "界面上应有一个以 {text} 开头的控件");
    hits[0]
}

fn rect(w: &Widget) -> [i32; 4] {
    [w.x, w.y, w.w, w.h]
}

/// 左键点字以 `text` 开头的控件的中心。
fn click(s: &mut Stage, text: &str) {
    let [x, y, w, h] = rect(find(s, text));
    s.click((x + w / 2) as f32, (y + h / 2) as f32, 0);
}

/// 新开一个箱子界面，第 0 格放 5 个木板，指着它往下滚一下；返回第 0 格还剩几个。
fn planks_after_wheel(hooks: &modapi::Hooks) -> u8 {
    const UI: (f32, f32) = (640.0, 360.0);
    let mut g = Gui::new(None, None, "en_us");
    g.size = UI;
    let pos = glam::IVec3::new(0, 64, 0);
    let mut items = vec![None; 27];
    items[0] = Stack::named("oak_planks", 5);
    assert!(items[0].is_some(), "物品表里应有 oak_planks");
    let mut lv = sim::level::Level::new(1);
    lv.restore(pos, sim::level::Kind::Chest, sim::level::BlockEntity { items, ..Default::default() });
    let block = world::id_of("chest").expect("有箱子");
    let mut sc = Screen::block(sim::uses::Menu::Chest(pos, None), block, &lv, UI, &[[false; 2]; 4]);
    let mut inv = Inventory::default();
    let slot = sc.test_slot_of(SlotRef::Box(0)).expect("箱子界面里有第 0 格");
    let (x, y) = sc.test_slot_center(slot);
    with_port(&mut sc, &mut inv, &mut lv, |sc, port| {
        dispatch(ClientContent::of(hooks), sc, &mut g, port, x, y, false, MouseIn::Wheel(-1.0));
        ModScreen { sc, port }.stack(slot).map_or(0, |s| s.count)
    })
}

/// mod-screens / Mouse Tweaks 的设置界面 / 控件的位置和文字
#[test]
fn widget_positions_and_labels() {
    let dir = ConfigDir::new();
    let mut s = title_in(&dir);
    assert_eq!(dir.read(CFG), DEFAULTS, "前提：配置是默认值");
    open_config(&mut s);

    let width = s.g.text_width("Mouse Tweaks Options") as i32;
    let title = find(&s, "Mouse Tweaks Options");
    assert!(matches!(title.kind, WidgetKind::Label), "标题是一行文字");
    assert_eq!(s.label(title), "Mouse Tweaks Options");
    assert_eq!((title.x, title.y), (427 / 2 - width / 2, 15), "标题的位置");

    assert_eq!(
        cycle_labels(&s),
        [
            "RMB Tweak: ON",
            "Wheel Tweak: ON",
            "LMB Tweak With Item: ON",
            "LMB Tweak Without Item: ON",
            "Wheel Tweak Search Order: Last to First",
            "Scroll Direction: Down to Push, Up to Pull",
            "Scroll Scaling: Multiple Wheel Clicks Move Multiple Items",
            "Debug Mode: OFF",
        ]
    );
    assert_eq!(rect(find(&s, "RMB Tweak: ")), [58, 40, 150, 20]);
    assert_eq!(rect(find(&s, "Scroll Direction: ")), [58, 112, 310, 20]);
    let done = find(&s, "Done");
    assert_eq!(s.label(done), "Done");
    assert_eq!(rect(done), [113, 213, 200, 20]);
}

/// mod-screens / Mouse Tweaks 的设置界面 / 改了马上生效
#[test]
fn change_applies_at_once() {
    let dir = ConfigDir::new();
    let mut s = title_in(&dir);
    open_config(&mut s);
    let screen = s.current().map(str::to_owned);
    assert_eq!(planks_after_wheel(&s.hooks), 4, "对照：改之前往下滚一下推走 1 个");

    click(&mut s, "Wheel Tweak: ");
    assert_eq!(s.label(find(&s, "Wheel Tweak: ")), "Wheel Tweak: OFF");
    assert_eq!(s.current().map(str::to_owned), screen, "设置界面还开着");
    assert_eq!(planks_after_wheel(&s.hooks), 5, "关掉以后滚一下不挪物品");

    // 点回来又会挪，说明上面不挪是因为这一项
    click(&mut s, "Wheel Tweak: ");
    assert_eq!(s.label(find(&s, "Wheel Tweak: ")), "Wheel Tweak: ON");
    assert_eq!(planks_after_wheel(&s.hooks), 4, "对照：打开以后又推走 1 个");
}

/// mod-screens / Mouse Tweaks 的设置界面 / 关掉时写文件
#[test]
fn closing_writes_file() {
    let dir = ConfigDir::new();
    let mut s = title_in(&dir);
    assert_eq!(dir.read(CFG), DEFAULTS, "前提：配置文件是默认值");
    open_config(&mut s);
    click(&mut s, "RMB Tweak: ");
    assert_eq!(s.label(find(&s, "RMB Tweak: ")), "RMB Tweak: OFF");
    click(&mut s, "Scroll Direction: ");
    click(&mut s, "Done");
    assert_eq!(s.current(), Some("minecraft:menu/mods"), "回到上一个界面");
    assert_eq!(
        dir.read(CFG),
        "RMBTweak=0\nLMBTweakWithItem=1\nLMBTweakWithoutItem=1\nWheelTweak=1\nWheelSearchOrder=1\nWheelScrollDirection=1\nScrollItemScaling=0\nDebug=0\n",
        "改了两项，其余六项是默认值"
    );
}

/// mod-screens / Mouse Tweaks 的设置界面 / 打开时重读文件
#[test]
fn opening_rereads_file() {
    let dir = ConfigDir::new();
    let mut s = title_in(&dir);
    assert_eq!(dir.read(CFG), DEFAULTS, "前提：启动时是默认值");
    dir.write(CFG, &DEFAULTS.replace("WheelTweak=1", "WheelTweak=0"));
    assert_eq!(planks_after_wheel(&s.hooks), 4, "前提：打开设置界面之前手势用的还是启动时的配置");
    open_config(&mut s);
    assert_eq!(s.label(find(&s, "Wheel Tweak: ")), "Wheel Tweak: OFF");
}
