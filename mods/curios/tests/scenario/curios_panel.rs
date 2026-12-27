//! 场景测试：能力 curios（openspec 变更 curios-mod，specs/curios/spec.md）里不要客户端的那些：
//! 格子、按键、面板的几何和小圆点、左上角的显示。走事件总线上的真实登记，画图记在 [`Recorded`] 里。
//! 枪背在哪、鞘翅飞不飞、界面怎么开合在 `crates/client` 的 `curio.rs`、`scenario_curios.rs`。

use modapi::client::event::{ClientBus, ClientTickPost, TickInfo};
use modapi::client::key::{KeyInput, Mods};
use modapi::client::screen::ScreenCmd;
use modapi::client::side_panel::{PanelAction, PanelView};
use modapi::client::ClientContent;
use modapi::{DVec3, Env,ExtraSlots, Hooks, SlotTable, Stack};
use modtest::client::{Draw, DrawKind, FakeLevel, FakePlayer, Recorded, draw_hud};

const KEY_G: i32 = 10;

fn load() -> Hooks {
    modapi::build(&[&curios::MOD], &Env::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn item(name: &str) -> Stack {
    Stack::named(name, 1).unwrap_or_else(|| panic!("应有物品 {name}"))
}

/// 三个护符格依次放着这些东西的玩家，第一天早上六点，站在出生点西边 30 格、朝南。
fn wearing(hooks: &Hooks, charms: &[&str]) -> FakePlayer {
    let mut e = ExtraSlots::new(SlotTable::of(hooks));
    let first = e.table().index(curios::CHARM).expect("应有护符格");
    for (k, name) in charms.iter().enumerate() {
        e.slots[first + k] = Some(item(name));
    }
    let level = FakeLevel { day_time: 0.0, spawn: DVec3::new(30.0, 90.0, 0.0) };
    FakePlayer { extra: Some(e), position: (DVec3::new(0.0, 64.0, 0.0), 0.0), level: Some(level), ..Default::default() }
}

fn hud(hooks: &Hooks, p: &FakePlayer) -> Vec<Draw> {
    let mut rec = Recorded::new(640, 360);
    draw_hud(ClientContent::of(hooks), p, &mut rec, 1.0, 0);
    rec.of_layer("curios:charms").into_iter().cloned().collect()
}

fn texts(d: &[Draw]) -> Vec<&str> {
    d.iter().filter(|d| d.kind == DrawKind::Text).map(|d| d.name.as_str()).collect()
}

// curios / 饰品栏的格子 / 护符格放不进别的
#[test]
fn slots_and_what_fits() {
    let t = SlotTable::of(&load());
    let ids: Vec<String> = t.slots().iter().map(|s| format!("{}{}", s.id.path(), s.nth)).collect();
    assert_eq!(ids, ["back0", "belt0", "charm0", "charm1", "charm2", "arms0", "legs0", "ghillie_hood0", "ghillie_top0", "ghillie_pants0"]);
    assert_eq!(t.len(), curios::COUNT);
    for (name, at) in [("elytra", vec![0]), ("compass", vec![2, 3, 4]), ("clock", vec![2, 3, 4]), ("filled_map", vec![2, 3, 4]), ("stone", vec![]), ("map", vec![])] {
        let got: Vec<usize> = (0..t.len()).filter(|&k| t.fits(k, item(name).id)).collect();
        assert_eq!(got, at, "{name}");
    }
    assert!(t.slots().iter().enumerate().all(|(k, s)| s.wings == (k == 0)), "只有背饰格能放鞘翅飞");
}

// curios / 饰品栏的面板 / 打开和关上（按键）
#[test]
fn g_opens_only_in_world() {
    let hooks = load();
    let bus = ClientBus::of(&hooks);
    let opens = |in_world| {
        let k = ClientContent::of(&hooks).keys().iter().find(|k| k.name() == "key.curios.open").expect("应有按键");
        k.press();
        bus.fire::<ClientTickPost>(&mut TickInfo { in_world, paused: false, player: None });
        bus.take_screen_cmds().iter().filter(|c| matches!(c, ScreenCmd::OpenSidePanel)).count()
    };
    assert_eq!(opens(true), 1);
    assert_eq!(opens(false), 0, "不在世界里不开");
    assert_eq!(opens(true), 1, "标题界面按过的不留到进世界");
    let panel = ClientContent::of(&hooks).side_panel().expect("应有面板");
    assert!(panel.closes(&KeyInput::new(KEY_G, Mods::default())), "开着时再按 G 关掉");
    assert!(!panel.closes(&KeyInput::new(KEY_G + 1, Mods::default())));
}

// curios / 饰品栏的面板 / 小圆点（点在哪算哪一格、画成什么样）
#[test]
fn dots_toggle_their_slot() {
    let hooks = load();
    let panel = ClientContent::of(&hooks).side_panel().expect("应有面板");
    let [ax, ay, aw, ah] = panel.area();
    let mut e = ExtraSlots::new(SlotTable::of(&hooks));
    e.hidden[3] = true;
    for k in 0..curios::COUNT {
        let (x, y) = panel.slot_at(k);
        assert!(x >= ax && y >= ay && x + 16 <= ax + aw && y + 16 <= ay + ah, "第 {k} 格在面板里");
        assert_eq!(panel.mouse_pressed(x as f32 + 14.0, y as f32 + 2.0), Some(PanelAction::ToggleVisible(k)));
        assert_eq!(panel.mouse_pressed(x as f32 + 4.0, y as f32 + 12.0), None, "点格子照常拿东西");
    }
    let mut rec = Recorded::new(640, 360);
    panel.render_over(&mut rec, &PanelView { left: 200, top: 100, mouse: (0.0, 0.0), slots: &e });
    let u: Vec<f32> = rec.calls.iter().map(|d| d.u).collect();
    assert_eq!(u, [75.0, 75.0, 75.0, 83.0, 75.0, 75.0, 75.0, 75.0, 75.0, 75.0], "藏起来的那格换一个图");
}

// curios / 饰品栏的面板（提示写着放得进哪几种格子）
#[test]
fn tooltip_names_each_kind_once() {
    let hooks = load();
    let panel = ClientContent::of(&hooks).side_panel().expect("应有面板");
    let t = SlotTable::of(&hooks);
    let lines = |name: &str| panel.item_lines(&|k| k.rsplit('.').next().unwrap().to_string(), &t, &|k| t.fits(k, item(name).id));
    assert_eq!(lines("clock").iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["§6slot §echarm"]);
    assert!(lines("stone").is_empty());
}

// curios / 护符直接显示在左上角 / 戴着时钟
#[test]
fn clock_and_compass_show() {
    let hooks = load();
    let d = hud(&hooks, &wearing(&hooks, &["clock", "compass"]));
    assert_eq!(texts(&d), ["curios.day(1, 06:00)", "curios.home(curios.dirs, 30)"], "高度差不算进距离");
    let icons: Vec<(&str, i32)> = d.iter().filter(|d| d.kind == DrawKind::Item).map(|d| (d.name.as_str(), d.y)).collect();
    assert_eq!(icons, [("clock", 15), ("compass", 35)], "一行一行往下排");
}

// curios / 护符直接显示在左上角 / 关掉显示
#[test]
fn hidden_charm_not_shown() {
    let hooks = load();
    let mut p = wearing(&hooks, &["clock"]);
    assert!(!hud(&hooks, &p).is_empty(), "前提：没关时有");
    let e = p.extra.as_mut().unwrap();
    let k = e.table().index(curios::CHARM).unwrap();
    e.hidden[k] = true;
    assert_eq!(hud(&hooks, &p), []);
}
