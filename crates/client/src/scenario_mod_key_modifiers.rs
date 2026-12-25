//! 场景测试：能力 `mod-client-events` 里按键的修饰键、冲突上下文、默认鼠标键（openspec 变更 mod-client-events，design.md D7）；
//! 按键设置页的重复标记照 `KeyMapping.same`、上下文不重叠也标（openspec 变更 vanilla-parity-2）。
//! 改绑走按键设置页的真实输入（`ui_stage.rs`）；每个测试用自己的模组（测试并行跑）。

use crate::gui::canvas::argb;
use crate::modkeys;
use crate::options::{Bind, Options};
use crate::ui_stage::Stage;
use modapi::client::event::{ClientEvents, KeyPressedPre};
use modapi::client::key::{KeyConflictContext, KeyModifier, Mods};
use modapi::client::{ClientContent, ClientRegistrar, KeyMapping};
use modapi::{Env, Hooks, ModDef, Prio, Registrar};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use winit::keyboard::KeyCode;

/// 26.3 键码。
const CODE_G: i32 = 10;
const CODE_K: i32 = 14;
const CODE_LEFT_CTRL: i32 = 224;

const G: Bind = Bind::Key(KeyCode::KeyG);
const J: Bind = Bind::Key(KeyCode::KeyJ);
const K: Bind = Bind::Key(KeyCode::KeyK);
const LEFT_CTRL: Bind = Bind::Key(KeyCode::ControlLeft);
/// `Bind` 的鼠标键编号：1 右、2 中。
const RIGHT_BUTTON: Bind = Bind::Mouse(1);
const MIDDLE_BUTTON: Bind = Bind::Mouse(2);

const NO_MODS: Mods = Mods { shift: false, ctrl: false, alt: false };
const CTRL: Mods = Mods { shift: false, ctrl: true, alt: false };

const CATEGORY: &str = "rmc_test_keys:main";
const ONE: &str = "key.rmc_test_keys.one";
const TWO: &str = "key.rmc_test_keys.two";
const THREE: &str = "key.rmc_test_keys.three";

const fn test_mod(init: fn(&mut Registrar)) -> ModDef {
    ModDef { id: "rmc_test_keys", deps: &[], init }
}

fn hooks_of(m: &'static ModDef) -> Arc<Hooks> {
    Arc::new(modapi::build(&[m], &Env::default()).expect("测试模组应通过启动检查"))
}

/// 名字是 `name` 的模组按键。
fn key_named(hooks: &Hooks, name: &str) -> KeyMapping {
    ClientContent::of(hooks).keys().iter().find(|k| k.name() == name).cloned().unwrap_or_else(|| panic!("没有注册 {name}"))
}

/// 默认设置，套用过模组按键。
fn options_for(hooks: &Hooks) -> Options {
    let mut o = Options::default();
    modkeys::apply(&mut o, ClientContent::of(hooks));
    o
}

/// 取走记着的点击，返回有几次。
fn clicks(k: &KeyMapping) -> u32 {
    let mut n = 0;
    while k.consume_click() {
        n += 1;
        assert!(n <= 100, "consume_click 一直返回真");
    }
    n
}

/// 世界里（没有界面开着）按下一个键，返回它有没有被带修饰键的绑定拿走。
fn press(hooks: &Hooks, o: &Options, b: Bind, mods: Mods) -> bool {
    modkeys::on_input_with(o, ClientContent::of(hooks), b, true, false, false, mods)
}

/// 世界里松开一个键。
fn release(hooks: &Hooks, o: &Options, b: Bind, mods: Mods) {
    modkeys::on_input_with(o, ClientContent::of(hooks), b, false, false, false, mods);
}

/// 世界里开着按键设置页的测试台。界面开得很高，所有行不用滚动就都看得见、点得到。
fn keys_stage(hooks: &Arc<Hooks>) -> Stage {
    let mut s = Stage::world(hooks.clone());
    s.o = options_for(hooks);
    s.pause();
    s.resize(427.0, 4000.0);
    s.menu.as_mut().expect("暂停菜单开着").test_open(&mut s.g, &s.o, "keys");
    s.sync();
    s
}

/// 按键设置页上名字是 `name` 的模组按键的按钮 id。
fn button_of(s: &Stage, name: &str) -> String {
    let i = ClientContent::of(&s.hooks).keys().iter().position(|k| k.name() == name).unwrap_or_else(|| panic!("没有注册 {name}"));
    format!("BindMod({i})")
}

/// 名字是 `name` 的模组按键的按钮上的字。
fn button_text(s: &mut Stage, name: &str) -> String {
    let id = button_of(s, name);
    s.menu_widgets().into_iter().find(|w| w.0 == id).unwrap_or_else(|| panic!("按键设置页里应有 {id}")).2
}

/// 画一帧按键设置页，看名字是 `name` 的那一行有没有标成重复：按钮左边 6 到 3 像素有一条黄色的竖条。
fn marked_duplicate(s: &mut Stage, name: &str) -> bool {
    let id = button_of(s, name);
    let (cx, cy) = s.menu.as_mut().expect("菜单开着").test_center(&mut s.g, &s.o, &id);
    // 按钮是 75×20
    let (x, y) = (cx - 37.5, cy - 10.0);
    let yellow = argb(0xFFFF_FF55);
    let cv = s.draw();
    let corner = |px: f32, py: f32| cv.verts.iter().any(|v| v.color == yellow && v.pos == [px, py]);
    corner(x - 6.0, y - 1.0) && corner(x - 3.0, y + 20.0)
}

/// 解绑在 `b` 上的内置动作，这样重不重复只看两个模组按键互相之间。
fn free(s: &mut Stage, b: Bind) {
    for a in s.o.acts(b) {
        s.o.set_bind(a, Bind::None);
    }
    assert!(s.o.acts(b).is_empty(), "前提：{b:?} 上没有内置动作");
}

/// 腾出 K。
fn free_k(s: &mut Stage) {
    free(s, K);
}

// ---------------- 带修饰键的按键 ----------------

static CTRL_K_MOD: ModDef = test_mod(|r| {
    r.register_key_mapping(KeyMapping::new(ONE, CODE_K, CATEGORY).modifier(KeyModifier::Control));
});

/// mod-client-events / 带修饰键的按键 / Ctrl 加 K
#[test]
fn ctrl_plus_k() {
    let hooks = hooks_of(&CTRL_K_MOD);
    let (o, k) = (options_for(&hooks), key_named(&hooks, ONE));
    press(&hooks, &o, LEFT_CTRL, CTRL);
    assert!(!k.is_down(), "只按着 Ctrl 时不算按着");
    let taken = press(&hooks, &o, K, CTRL);
    assert!(taken, "K 应被带修饰键的绑定拿走，内置动作不做");
    assert!(k.is_down(), "应标成按着");
    assert_eq!(clicks(&k), 1, "应记一次点击");
}

/// mod-client-events / 带修饰键的按键 / 没按修饰键
#[test]
fn k_without_modifier() {
    let hooks = hooks_of(&CTRL_K_MOD);
    let (o, k) = (options_for(&hooks), key_named(&hooks, ONE));
    let taken = press(&hooks, &o, K, NO_MODS);
    assert!(!taken, "没按修饰键时 K 不该被拿走");
    assert_eq!(clicks(&k), 0, "应没有点击");
    assert!(!k.is_down(), "不该标成按着");
}

static PRIORITY_MOD: ModDef = test_mod(|r| {
    r.register_key_mapping(KeyMapping::new(ONE, CODE_K, CATEGORY));
    r.register_key_mapping(KeyMapping::new(TWO, CODE_K, CATEGORY).modifier(KeyModifier::Control));
});

/// mod-client-events / 带修饰键的按键 / 带修饰键的优先
#[test]
fn modifier_binding_wins() {
    let hooks = hooks_of(&PRIORITY_MOD);
    let o = options_for(&hooks);
    let (plain, combo) = (key_named(&hooks, ONE), key_named(&hooks, TWO));
    press(&hooks, &o, LEFT_CTRL, CTRL);
    assert!(press(&hooks, &o, K, CTRL), "K 应被带修饰键的绑定拿走，内置动作不做");
    assert_eq!((clicks(&plain), clicks(&combo)), (0, 1), "（绑 K 的, 绑 Ctrl+K 的）点击次数");
}

/// mod-client-events / 带修饰键的按键 / 松开修饰键
#[test]
fn releasing_modifier_releases_key() {
    let hooks = hooks_of(&CTRL_K_MOD);
    let (o, k) = (options_for(&hooks), key_named(&hooks, ONE));
    press(&hooks, &o, LEFT_CTRL, CTRL);
    press(&hooks, &o, K, CTRL);
    assert!(k.is_down(), "前提：按住 Ctrl 和 K 时是按着的");
    release(&hooks, &o, LEFT_CTRL, NO_MODS);
    assert!(!k.is_down(), "松开 Ctrl 以后，K 还按着也不算按着");
}

static PLAIN_K_MOD: ModDef = test_mod(|r| {
    r.register_key_mapping(KeyMapping::new(ONE, CODE_K, CATEGORY));
});

/// mod-client-events / 带修饰键的按键 / 改绑成组合
#[test]
fn rebind_to_combo() {
    let hooks = hooks_of(&PLAIN_K_MOD);
    let k = key_named(&hooks, ONE);
    let mut s = keys_stage(&hooks);
    assert_eq!(button_text(&mut s, ONE), "K", "前提：默认绑 K");
    let id = button_of(&s, ONE);
    s.click_menu(&id);
    s.mods.shift = true;
    s.key(KeyCode::ShiftLeft, None);
    s.key(KeyCode::KeyG, Some("G"));
    s.key_up(KeyCode::KeyG);
    s.mods.shift = false;
    s.key_up(KeyCode::ShiftLeft);
    assert_eq!((modkeys::bind_of(&s.o, &k), modkeys::modifier_of(&s.o, &k)), (G, KeyModifier::Shift), "应绑成 Shift+G");
    assert_eq!(button_text(&mut s, ONE), "SHIFT + G", "按钮上的字");
}

/// mod-client-events / 带修饰键的按键 / 改绑成修饰键本身
#[test]
fn rebind_to_modifier_itself() {
    // 默认是 Ctrl+K，改绑以后原来的修饰键也要去掉
    let hooks = hooks_of(&CTRL_K_MOD);
    let k = key_named(&hooks, ONE);
    let mut s = keys_stage(&hooks);
    assert_eq!(modkeys::modifier_of(&s.o, &k), KeyModifier::Control, "前提：默认带 Ctrl");
    let id = button_of(&s, ONE);
    s.click_menu(&id);
    s.mods.shift = true;
    s.key(KeyCode::ShiftLeft, None);
    s.mods.shift = false;
    s.key_up(KeyCode::ShiftLeft);
    let bound = (modkeys::bind_of(&s.o, &k), modkeys::modifier_of(&s.o, &k));
    assert_eq!(bound, (Bind::Key(KeyCode::ShiftLeft), KeyModifier::None), "应绑成左 Shift，不带修饰键");
}

/// 系统临时目录下的 `rmc-test-<进程号>-<测试名>`，丢掉时删除（测试失败时也删）。
struct Temp(PathBuf);

impl Temp {
    fn new(test: &str) -> Self {
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

static SAVE_MOD: ModDef = test_mod(|r| {
    r.register_key_mapping(KeyMapping::new(ONE, CODE_K, CATEGORY));
    r.register_key_mapping(KeyMapping::new(TWO, CODE_K, CATEGORY));
    r.register_key_mapping(KeyMapping::new(THREE, CODE_G, CATEGORY).modifier(KeyModifier::Control));
});

/// mod-client-events / 带修饰键的按键 / 保存读回
#[test]
fn save_and_read_back() {
    let tmp = Temp::new("key_modifiers_save_and_read_back");
    let hooks = hooks_of(&SAVE_MOD);
    let mut o = options_for(&hooks);
    modkeys::set_binding(&mut o, &key_named(&hooks, ONE), J, KeyModifier::Alt);

    // `Options::save` 写的是用户的 run/options.json，这里用同样的 json 写到临时目录
    let file = tmp.0.join("options.json");
    std::fs::write(&file, serde_json::to_string_pretty(&o).expect("设置写成 json")).expect("写设置文件");
    let mut back = Options::parse(&std::fs::read_to_string(&file).expect("读设置文件")).expect("读回设置");
    modkeys::apply(&mut back, ClientContent::of(&hooks));

    let bound = |name: &str| {
        let k = key_named(&hooks, name);
        (modkeys::bind_of(&back, &k), modkeys::modifier_of(&back, &k))
    };
    assert_eq!(bound(ONE), (J, KeyModifier::Alt), "改过的应还是 Alt+J");
    assert_eq!(bound(TWO), (K, KeyModifier::None), "没改过的应是默认的 K");
    assert_eq!(bound(THREE), (G, KeyModifier::Control), "没改过的应是默认的 Ctrl+G");
}

/// mod-client-events / 带修饰键的按键 / 旧设置文件
#[test]
fn old_options_file() {
    let mut v = serde_json::to_value(Options::default()).expect("设置写成 json");
    v.as_object_mut().expect("设置是 json 对象").remove("mod_key_modifiers").expect("前提：现在的设置文件有 mod_key_modifiers");
    v["mod_keys"] = serde_json::json!({ ONE: { "Key": "KeyJ" } });
    let mut o = Options::parse(&v.to_string()).expect("旧设置文件应能读");

    let hooks = hooks_of(&CTRL_K_MOD);
    modkeys::apply(&mut o, ClientContent::of(&hooks));
    let k = key_named(&hooks, ONE);
    assert_eq!((modkeys::bind_of(&o, &k), modkeys::modifier_of(&o, &k)), (J, KeyModifier::None), "应绑着 J，不带修饰键");
    press(&hooks, &o, J, NO_MODS);
    assert_eq!(clicks(&k), 1, "只按 J 应记一次点击");
}

// ---------------- 按键的上下文和重复标记 ----------------

static APART_MOD: ModDef = test_mod(|r| {
    r.register_key_mapping(KeyMapping::new(ONE, CODE_K, CATEGORY).context(KeyConflictContext::Gui));
    r.register_key_mapping(KeyMapping::new(TWO, CODE_K, CATEGORY).context(KeyConflictContext::InGame));
});

/// mod-client-events / 按键的上下文和重复标记 / 上下文不重叠也算重复
#[test]
fn separate_contexts_still_clash() {
    let mut s = keys_stage(&hooks_of(&APART_MOD));
    free_k(&mut s);
    assert_eq!((button_text(&mut s, ONE), button_text(&mut s, TWO)), ("K".to_owned(), "K".to_owned()), "前提：都绑 K");
    assert_eq!((marked_duplicate(&mut s, ONE), marked_duplicate(&mut s, TWO)), (true, true), "两行都应标成重复");
}

static APART_MODIFIER_MOD: ModDef = test_mod(|r| {
    r.register_key_mapping(KeyMapping::new(ONE, CODE_K, CATEGORY).context(KeyConflictContext::Gui));
    r.register_key_mapping(KeyMapping::new(TWO, CODE_K, CATEGORY).modifier(KeyModifier::Control).context(KeyConflictContext::InGame));
});

/// mod-client-events / 按键的上下文和重复标记 / 上下文不重叠时不看修饰键
#[test]
fn separate_contexts_ignore_modifiers() {
    let mut s = keys_stage(&hooks_of(&APART_MODIFIER_MOD));
    // 内置动作也会让这两行标成重复，先腾出来
    free_k(&mut s);
    free(&mut s, LEFT_CTRL);
    assert_eq!((button_text(&mut s, ONE), button_text(&mut s, TWO)), ("K".to_owned(), "CTRL + K".to_owned()), "前提：一个绑 K，一个绑 Ctrl+K");
    assert_eq!((marked_duplicate(&mut s, ONE), marked_duplicate(&mut s, TWO)), (true, true), "两行都应标成重复");
}

static APART_MODIFIER_KEY_MOD: ModDef = test_mod(|r| {
    r.register_key_mapping(KeyMapping::new(ONE, CODE_LEFT_CTRL, CATEGORY).context(KeyConflictContext::Gui));
    r.register_key_mapping(KeyMapping::new(TWO, CODE_K, CATEGORY).modifier(KeyModifier::Control).context(KeyConflictContext::InGame));
});

/// mod-client-events / 按键的上下文和重复标记 / 不重叠时修饰键和键撞上不算
#[test]
fn separate_contexts_modifier_key_does_not_clash() {
    let mut s = keys_stage(&hooks_of(&APART_MODIFIER_KEY_MOD));
    free_k(&mut s);
    free(&mut s, LEFT_CTRL);
    // 测试台没有语言文件，左 Ctrl 的译文就是语言键本身
    let texts = (button_text(&mut s, ONE), button_text(&mut s, TWO));
    assert_eq!(texts, ("key.keyboard.left.control".to_owned(), "CTRL + K".to_owned()), "前提：一个绑左 Ctrl，一个绑 Ctrl+K");
    assert_eq!((marked_duplicate(&mut s, ONE), marked_duplicate(&mut s, TWO)), (false, false), "两行都不该标成重复");
}

static OVERLAP_MOD: ModDef = test_mod(|r| {
    r.register_key_mapping(KeyMapping::new(ONE, CODE_K, CATEGORY).context(KeyConflictContext::Universal));
    r.register_key_mapping(KeyMapping::new(TWO, CODE_K, CATEGORY).context(KeyConflictContext::Gui));
});

/// mod-client-events / 按键的上下文和重复标记 / 到处的和别的都重叠
#[test]
fn universal_context_clashes() {
    let mut s = keys_stage(&hooks_of(&OVERLAP_MOD));
    free_k(&mut s);
    assert_eq!((marked_duplicate(&mut s, ONE), marked_duplicate(&mut s, TWO)), (true, true), "两行都应标成重复");
}

/// 每次按键时三个按键对上没有。
static MATCH_LOG: Mutex<Vec<[bool; 3]>> = Mutex::new(Vec::new());
static MATCH_MOD: ModDef = test_mod(|r| {
    let universal = r.register_key_mapping(KeyMapping::new(ONE, CODE_K, CATEGORY).context(KeyConflictContext::Universal));
    let gui = r.register_key_mapping(KeyMapping::new(TWO, CODE_K, CATEGORY).context(KeyConflictContext::Gui));
    let in_game = r.register_key_mapping(KeyMapping::new(THREE, CODE_K, CATEGORY).context(KeyConflictContext::InGame));
    r.on_client::<KeyPressedPre>(Prio::Normal, move |ev| {
        let seen = [universal.matches(&ev.key), gui.matches(&ev.key), in_game.matches(&ev.key)];
        MATCH_LOG.lock().unwrap().push(seen);
    });
});

/// mod-client-events / 按键的上下文和重复标记 / 界面里对上按键
#[test]
fn matches_in_screen() {
    let mut s = Stage::world(hooks_of(&MATCH_MOD));
    s.pause();
    assert_eq!(s.current(), Some("minecraft:menu/pause"), "前提：暂停菜单开着");
    s.key(KeyCode::KeyK, Some("k"));
    assert_eq!(*MATCH_LOG.lock().unwrap(), [[true, true, false]], "到处、只在界面里、只在游戏里");
}

// ---------------- 默认是鼠标键的按键 ----------------

static MIDDLE_MOD: ModDef = test_mod(|r| {
    r.register_key_mapping(KeyMapping::mouse(ONE, 2, CATEGORY));
});

/// mod-client-events / 默认是鼠标键的按键 / 默认中键
#[test]
fn default_middle_button() {
    let hooks = hooks_of(&MIDDLE_MOD);
    let k = key_named(&hooks, ONE);
    let mut s = keys_stage(&hooks);
    press(&hooks, &s.o, RIGHT_BUTTON, NO_MODS);
    assert_eq!(clicks(&k), 0, "按右键不该记点击");
    press(&hooks, &s.o, MIDDLE_BUTTON, NO_MODS);
    assert_eq!(clicks(&k), 1, "按中键应记一次点击");
    // 测试台没有语言文件，译文就是语言键本身
    assert_eq!(button_text(&mut s, ONE), "key.mouse.middle", "按钮上的字应是“中键”的译文");
}
