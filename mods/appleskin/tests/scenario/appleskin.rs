//! AppleSkin 的场景测试（openspec 变更 mod-client-ui，`specs/appleskin`，design.md D12）。
//!
//! 用 `modtest::client::Recorded` 记绘制调用、`FakePlayer` 当玩家，不要窗口和显卡，不读本机文件。
//! 这里写「AppleSkin 的 HUD 层」「HUD 叠加的显示条件」「饱和度外框」「消耗度进度条」「闪烁」
//! 「手上食物的饥饿和饱和度预览」「血量预览」的场景；「AppleSkin 在模组列表里」「食物提示框」在别处。
//!
//! 注意：AppleSkin 每个界面刻（`draw_hud` 的 `gui_ticks`）只查一次手上的食物、算一次图标偏移，
//! 所以同一个测试里换了物品或玩家数据之后再画，要换新的 `gui_ticks`。饱和度为 0 时饥饿图标在
//! `gui_ticks % (饥饿值 × 3 + 1) == 0` 时会抖动，这些场景的 `gui_ticks` 都避开了整除。

use appleskin::hud::{EXHAUSTION_LEVEL, FOOD_OFFSET, HEALTH_OFFSET, HEALTH_RESTORED, HUNGER_RESTORED, MOD_ICONS, SATURATION_LEVEL};
use modapi::client::{ClientContent, ClientTick};
use modapi::{Hooks, Slot, Stack};
use modtest::client::{draw_hud, Draw, DrawKind, FakePlayer, Recorded};

const EPS: f32 = 0.005;

fn hooks() -> Hooks {
    modapi::build(&[&appleskin::MOD], &modapi::Env::default()).unwrap()
}

/// 按名字取一个物品；名字不对时直接失败，免得测成"手上是空的"。
fn item(name: &str) -> Slot {
    let s = Stack::named(name, 1);
    assert!(s.is_some(), "物品 {name} 不存在");
    s
}

fn draw(c: &ClientContent, player: &FakePlayer, gui_ticks: u32) -> Recorded {
    let mut rec = Recorded::new(320, 240);
    draw_hud(c, player, &mut rec, 0.0, gui_ticks);
    rec
}

fn ticks(c: &ClientContent, player: &FakePlayer, n: u32) {
    for _ in 0..n {
        c.fire_client_tick(&ClientTick { player });
    }
}

fn assert_alpha(d: &Draw, want: f32) {
    assert!((d.alpha() - want).abs() < EPS, "不透明度 {} ≠ {want}：{d:?}", d.alpha());
}

/// 图标图的一块：位置、u、v、大小。
fn assert_icon(d: &Draw, x: i32, y: i32, u: f32, v: f32, w: i32, h: i32) {
    assert_eq!(d.kind, DrawKind::Blit, "{d:?}");
    assert_eq!(d.name, MOD_ICONS, "{d:?}");
    assert_eq!((d.x, d.y), (x, y), "{d:?}");
    assert_eq!((d.u, d.v), (u, v), "{d:?}");
    assert_eq!((d.w, d.h), (w, h), "{d:?}");
}

/// `hunger_restored` 层里满的和半个的图标（不含空图标）。
fn hunger_fills<'a>(rec: &'a Recorded) -> Vec<&'a Draw> {
    rec.of_layer(HUNGER_RESTORED)
        .into_iter()
        .filter(|d| d.name == "minecraft:hud/food_full" || d.name == "minecraft:hud/food_half")
        .collect()
}

/// 检查一组"先画底图、再画满的或半个的"预览：底图在 `xs` 各一个（不透明度 `bg_alpha`），
/// 满的或半个的依次是 `fills`（不透明度 `alpha`），同一个位置上底图先画。
fn assert_preview(draws: &[&Draw], bg: &str, xs: &[i32], y: i32, bg_alpha: f32, fills: &[&str], alpha: f32) {
    let idx: Vec<(usize, &&Draw)> = draws.iter().enumerate().collect();
    let bgs: Vec<_> = idx.iter().filter(|(_, d)| d.name == bg).collect();
    let fs: Vec<_> = idx.iter().filter(|(_, d)| d.name != bg).collect();
    assert_eq!(bgs.len(), xs.len(), "底图个数：{draws:?}");
    assert_eq!(fs.len(), fills.len(), "满的、半个的个数：{draws:?}");
    for (k, &x) in xs.iter().enumerate() {
        let (bi, b) = bgs[k];
        let (fi, f) = fs[k];
        assert_eq!(b.kind, DrawKind::Sprite, "{b:?}");
        assert_eq!((b.x, b.y), (x, y), "{b:?}");
        assert_alpha(b, bg_alpha);
        assert_eq!(f.kind, DrawKind::Sprite, "{f:?}");
        assert_eq!(f.name, fills[k], "{f:?}");
        assert_eq!((f.x, f.y), (x, y), "{f:?}");
        assert_alpha(f, alpha);
        assert!(bi < fi, "x = {x} 的底图要先于满的画");
    }
}

// appleskin / AppleSkin 的 HUD 层 / 层的顺序
#[test]
fn hud_layer_order() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    assert_eq!(
        c.layer_ids(),
        [
            HEALTH_OFFSET,
            "minecraft:player_health",
            HEALTH_RESTORED,
            FOOD_OFFSET,
            EXHAUSTION_LEVEL,
            "minecraft:food_level",
            SATURATION_LEVEL,
            HUNGER_RESTORED,
        ]
    );
    // 常量的值就是规格里的名字。
    assert_eq!(
        [HEALTH_OFFSET, HEALTH_RESTORED, FOOD_OFFSET, EXHAUSTION_LEVEL, SATURATION_LEVEL, HUNGER_RESTORED],
        [
            "appleskin:health_offset",
            "appleskin:health_restored",
            "appleskin:food_offset",
            "appleskin:exhaustion_level",
            "appleskin:saturation_level",
            "appleskin:hunger_restored",
        ]
    );
    assert_eq!(MOD_ICONS, "appleskin:textures/icons.png");
}

// appleskin / HUD 叠加的显示条件 / 创造模式不画
#[test]
fn overlay_creative_not_drawn() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 20, saturation: 5.0, exhaustion: 2.0, can_hurt: false, ..Default::default() };
    let rec = draw(c, &player, 1);
    assert!(rec.using(MOD_ICONS).is_empty(), "{:?}", rec.using(MOD_ICONS));
}

// appleskin / HUD 叠加的显示条件 / 生存模式画
#[test]
fn overlay_survival_drawn() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 20, saturation: 5.0, exhaustion: 2.0, can_hurt: true, ..Default::default() };
    let rec = draw(c, &player, 1);
    assert!(!rec.using(MOD_ICONS).is_empty());
}

// appleskin / 饱和度外框 / 饱和度 5.0
#[test]
fn saturation_5() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 20, saturation: 5.0, main_hand: None, ..Default::default() };
    let rec = draw(c, &player, 1);
    let d = rec.of_layer(SATURATION_LEVEL);
    assert_eq!(d.len(), 3, "{d:?}");
    assert_icon(d[0], 242, 201, 27.0, 0.0, 9, 9);
    assert_icon(d[1], 234, 201, 27.0, 0.0, 9, 9);
    assert_icon(d[2], 226, 201, 9.0, 0.0, 9, 9);
}

// appleskin / 饱和度外框 / 饱和度 0
#[test]
fn saturation_0() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 10, saturation: 0.0, main_hand: None, ..Default::default() };
    // 饥饿 10：gui_ticks 避开 31 的倍数。
    let rec = draw(c, &player, 1);
    assert!(rec.of_layer(SATURATION_LEVEL).is_empty(), "{:?}", rec.of_layer(SATURATION_LEVEL));
}

// appleskin / 饱和度外框 / 饱和度 1.0
#[test]
fn saturation_1() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 20, saturation: 1.0, main_hand: None, ..Default::default() };
    let rec = draw(c, &player, 1);
    let d = rec.of_layer(SATURATION_LEVEL);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_icon(d[0], 242, 201, 9.0, 0.0, 9, 9);
}

// appleskin / 消耗度进度条 / 消耗度 2.0
#[test]
fn exhaustion_2() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { exhaustion: 2.0, ..Default::default() };
    let rec = draw(c, &player, 1);
    let d = rec.of_layer(EXHAUSTION_LEVEL);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_icon(d[0], 211, 201, 41.0, 18.0, 40, 9);
    assert_alpha(d[0], 0.75);
    // 排在饥饿条的底图之前。
    let bar = rec.calls.iter().position(|x| x.layer.as_deref() == Some(EXHAUSTION_LEVEL) && x.kind == DrawKind::Blit).unwrap();
    let food = rec
        .calls
        .iter()
        .position(|x| x.kind == DrawKind::Vanilla && x.name == "minecraft:food_level")
        .expect("没有饥饿条的标记");
    assert!(bar < food, "消耗度（第 {bar} 个）要先于饥饿条（第 {food} 个）");
}

// appleskin / 消耗度进度条 / 消耗度超过上限
#[test]
fn exhaustion_over_max() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { exhaustion: 6.0, ..Default::default() };
    let rec = draw(c, &player, 1);
    let d = rec.of_layer(EXHAUSTION_LEVEL);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_icon(d[0], 170, 201, 0.0, 18.0, 81, 9);
}

// appleskin / 闪烁 / 一个周期里的几个点
#[test]
fn flash_cycle() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 14, main_hand: item("bread"), ..Default::default() };
    let mut gui = 1;
    draw(c, &player, gui);
    let mut done = 0;
    for (at, want) in [(4, 0.325), (8, 0.65), (12, 0.65), (20, 0.325), (24, 0.0)] {
        ticks(c, &player, at - done);
        done = at;
        gui += 1;
        let rec = draw(c, &player, gui);
        let fills = hunger_fills(&rec);
        assert!(!fills.is_empty(), "推进 {at} 刻：没画满的或半个的图标");
        for f in fills {
            assert!((f.alpha() - want).abs() < EPS, "推进 {at} 刻：不透明度 {} ≠ {want}", f.alpha());
        }
    }
}

// appleskin / 闪烁 / 没拿食物时清零
#[test]
fn flash_reset_without_food() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let mut player = FakePlayer { food_level: 14, main_hand: item("bread"), ..Default::default() };
    draw(c, &player, 1);
    ticks(c, &player, 8);
    // 前提：清零之前闪烁不是 0。
    let rec = draw(c, &player, 2);
    let fills = hunger_fills(&rec);
    assert!(!fills.is_empty());
    for f in fills {
        assert_alpha(f, 0.65);
    }
    player.main_hand = item("cobblestone");
    draw(c, &player, 3);
    player.main_hand = item("bread");
    let rec = draw(c, &player, 4);
    let fills = hunger_fills(&rec);
    assert!(!fills.is_empty(), "换回面包后没画预览");
    for f in fills {
        assert_alpha(f, 0.0);
    }
}

// appleskin / 手上食物的饥饿和饱和度预览 / 饥饿值 14 拿着面包
#[test]
fn preview_hunger_14_bread() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 14, saturation: 2.0, main_hand: item("bread"), ..Default::default() };
    draw(c, &player, 1);
    ticks(c, &player, 4);
    let rec = draw(c, &player, 2);

    let h = rec.of_layer(HUNGER_RESTORED);
    assert_preview(
        &h,
        "minecraft:hud/food_empty",
        &[186, 178, 170],
        201,
        0.08125,
        &["minecraft:hud/food_full", "minecraft:hud/food_full", "minecraft:hud/food_half"],
        0.325,
    );

    let s = rec.of_layer(SATURATION_LEVEL);
    assert_eq!(s.len(), 4, "{s:?}");
    assert_icon(s[0], 242, 201, 27.0, 0.0, 9, 9);
    assert_alpha(s[0], 1.0);
    for (d, x) in s[1..].iter().zip([234, 226, 218]) {
        assert_icon(d, x, 201, 27.0, 0.0, 9, 9);
        assert_alpha(d, 0.325);
    }
}

// appleskin / 手上食物的饥饿和饱和度预览 / 吃饱了不预览
#[test]
fn preview_full_not_drawn() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 20, main_hand: item("bread"), ..Default::default() };
    let rec = draw(c, &player, 1);
    assert!(rec.of_layer(HUNGER_RESTORED).is_empty(), "{:?}", rec.of_layer(HUNGER_RESTORED));
}

// appleskin / 手上食物的饥饿和饱和度预览 / 随时能吃的食物
#[test]
fn preview_always_edible() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 20, saturation: 0.0, main_hand: item("golden_apple"), ..Default::default() };
    // 饥饿 20、饱和度 0：gui_ticks 避开 61 的倍数。先画一帧，推进 4 刻让闪烁不是 0。
    draw(c, &player, 1);
    ticks(c, &player, 4);
    let rec = draw(c, &player, 2);
    let s = rec.of_layer(SATURATION_LEVEL);
    assert!(!s.is_empty(), "没画饱和度增量的外框");
    for d in s {
        assert_eq!(d.name, MOD_ICONS, "{d:?}");
        assert_alpha(d, 0.325);
    }
}

// appleskin / 手上食物的饥饿和饱和度预览 / 主手不是食物时看副手
#[test]
fn preview_off_hand() {
    let base = {
        let hooks = hooks();
        let c = ClientContent::of(&hooks);
        let player = FakePlayer { food_level: 14, main_hand: item("bread"), ..Default::default() };
        let rec = draw(c, &player, 1);
        rec.of_layer(HUNGER_RESTORED).into_iter().map(|d| (d.kind, d.name.clone(), d.x, d.y, d.color)).collect::<Vec<_>>()
    };
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 14, main_hand: item("cobblestone"), off_hand: item("bread"), ..Default::default() };
    let rec = draw(c, &player, 1);
    let got: Vec<_> = rec.of_layer(HUNGER_RESTORED).into_iter().map(|d| (d.kind, d.name.clone(), d.x, d.y, d.color)).collect();
    // 3 组：每组一个空图标加一个满的或半个的。
    assert_eq!(got.len(), 6, "{got:?}");
    assert_eq!(got, base);
}

// appleskin / 手上食物的饥饿和饱和度预览 / 带有害效果的食物
#[test]
fn preview_harmful_food() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { food_level: 14, main_hand: item("rotten_flesh"), ..Default::default() };
    let rec = draw(c, &player, 1);
    let h = rec.of_layer(HUNGER_RESTORED);
    assert!(!h.is_empty(), "没画饥饿预览");
    let allowed = ["minecraft:hud/food_empty_hunger", "minecraft:hud/food_full_hunger", "minecraft:hud/food_half_hunger"];
    for d in &h {
        assert_eq!(d.kind, DrawKind::Sprite, "{d:?}");
        assert!(allowed.contains(&d.name.as_str()), "用了 {}", d.name);
    }
    assert!(h.iter().any(|d| d.name == "minecraft:hud/food_empty_hunger"));
    assert!(h.iter().any(|d| d.name != "minecraft:hud/food_empty_hunger"));
}

// appleskin / 血量预览 / 饥饿值 13 拿着面包
#[test]
fn health_preview_hunger_13_bread() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer {
        health: 10.0,
        max_health: 20.0,
        food_level: 13,
        saturation: 0.0,
        exhaustion: 0.0,
        main_hand: item("bread"),
        ..Default::default()
    };
    // 饥饿 13、饱和度 0：gui_ticks 避开 40 的倍数。
    draw(c, &player, 1);
    ticks(c, &player, 4);
    let rec = draw(c, &player, 2);
    let h = rec.of_layer(HEALTH_RESTORED);
    assert_preview(
        &h,
        "minecraft:hud/heart/container",
        &[109, 117, 125],
        201,
        0.08125,
        &["minecraft:hud/heart/full", "minecraft:hud/heart/full", "minecraft:hud/heart/half"],
        0.325,
    );
}

// appleskin / 血量预览 / 吃完到不了 18 不预览
#[test]
fn health_preview_below_18_not_drawn() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { health: 10.0, food_level: 10, main_hand: item("bread"), ..Default::default() };
    let rec = draw(c, &player, 1);
    assert!(rec.of_layer(HEALTH_RESTORED).is_empty(), "{:?}", rec.of_layer(HEALTH_RESTORED));
}

// appleskin / 血量预览 / 饥饿值已经 18 不预览
#[test]
fn health_preview_already_18_not_drawn() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { health: 10.0, food_level: 18, main_hand: item("bread"), ..Default::default() };
    let rec = draw(c, &player, 1);
    assert!(rec.of_layer(HEALTH_RESTORED).is_empty(), "{:?}", rec.of_layer(HEALTH_RESTORED));
}

// appleskin / 血量预览 / 没受伤不预览
#[test]
fn health_preview_not_hurt_not_drawn() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let player = FakePlayer { health: 20.0, food_level: 13, main_hand: item("bread"), ..Default::default() };
    let rec = draw(c, &player, 1);
    assert!(rec.of_layer(HEALTH_RESTORED).is_empty(), "{:?}", rec.of_layer(HEALTH_RESTORED));
}

// ---------------- 食物提示框 ----------------

use modapi::client::{ClientTooltipComponent, GatherTooltip};

/// 提示框组件画在这里（左上角）。
const TIP_X: i32 = 100;
const TIP_Y: i32 = 50;

/// 鼠标指着 `name` 时追加的提示框组件。
fn gather(c: &ClientContent, name: &str, shift: bool) -> Vec<Box<dyn ClientTooltipComponent>> {
    let stack = item(name).unwrap();
    let mut ev = GatherTooltip::new(stack, shift);
    c.fire_gather_tooltip(&mut ev);
    ev.into_components()
}

/// 量一个组件的宽高，再在 (TIP_X, TIP_Y) 画出来。
fn measure_and_render(comp: &dyn ClientTooltipComponent) -> (i32, i32, Recorded) {
    let mut rec = Recorded::new(320, 240);
    let w = comp.width(&mut rec);
    let h = comp.height();
    comp.render(&mut rec, TIP_X, TIP_Y);
    (w, h, rec)
}

/// 第一行的饥饿图标：不透明的 `minecraft:hud/food_full` 和 `minecraft:hud/food_half` 正好是 `want`（名字、相对位置），
/// 都是精灵。规格只说不透明的这几个；原件在同一位置还先画一层半透明的（默认食物值），不算在内。
fn assert_tip_hunger(rec: &Recorded, want: &[(&str, i32, i32)]) {
    let got: Vec<&Draw> = rec
        .calls
        .iter()
        .filter(|d| d.name == "minecraft:hud/food_full" || d.name == "minecraft:hud/food_half")
        .filter(|d| (d.alpha() - 1.0).abs() < 0.005)
        .collect();
    assert_eq!(got.len(), want.len(), "饥饿图标个数：{got:?}");
    for &(name, dx, dy) in want {
        let (x, y) = (TIP_X + dx, TIP_Y + dy);
        let d = got
            .iter()
            .find(|d| d.name == name && (d.x, d.y) == (x, y))
            .unwrap_or_else(|| panic!("({x}, {y}) 没有 {name}：{got:?}"));
        assert_eq!(d.kind, DrawKind::Sprite, "{d:?}");
        assert_alpha(d, 1.0);
    }
}

/// 第二行的饱和度图标：图标图上 7×7 的块正好是 `want`（相对位置、u），v 都是 27。
fn assert_tip_saturation(rec: &Recorded, want: &[(i32, i32, f32)]) {
    let got: Vec<&Draw> = rec
        .calls
        .iter()
        .filter(|d| d.kind == DrawKind::Blit && d.name == MOD_ICONS && (d.w, d.h) == (7, 7))
        .collect();
    assert_eq!(got.len(), want.len(), "饱和度图标个数：{got:?}");
    for &(dx, dy, u) in want {
        let (x, y) = (TIP_X + dx, TIP_Y + dy);
        let d = got
            .iter()
            .find(|d| (d.x, d.y) == (x, y))
            .unwrap_or_else(|| panic!("({x}, {y}) 没有饱和度图标：{got:?}"));
        assert_eq!((d.u, d.v), (u, 27.0), "{d:?}");
    }
}

// appleskin / 食物提示框 / 面包
#[test]
fn tooltip_bread() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let comps = gather(c, "bread", true);
    assert_eq!(comps.len(), 1, "组件个数");
    let (w, h, rec) = measure_and_render(comps[0].as_ref());
    assert_eq!((w, h), (29, 20));
    assert_tip_hunger(
        &rec,
        &[("minecraft:hud/food_full", 18, 0), ("minecraft:hud/food_full", 9, 0), ("minecraft:hud/food_half", 0, 0)],
    );
    assert_tip_saturation(&rec, &[(14, 10, 21.0), (7, 10, 21.0), (0, 10, 21.0)]);
}

// appleskin / 食物提示框 / 苹果
#[test]
fn tooltip_apple() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let comps = gather(c, "apple", true);
    assert_eq!(comps.len(), 1, "组件个数");
    let (w, h, rec) = measure_and_render(comps[0].as_ref());
    assert_eq!((w, h), (20, 20));
    assert_tip_hunger(&rec, &[("minecraft:hud/food_full", 9, 0), ("minecraft:hud/food_full", 0, 0)]);
    assert_tip_saturation(&rec, &[(7, 10, 21.0), (0, 10, 0.0)]);
}

// appleskin / 食物提示框 / 不是食物
#[test]
fn tooltip_not_food() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let comps = gather(c, "cobblestone", true);
    assert!(comps.is_empty(), "圆石多出了 {} 个组件", comps.len());
}

// appleskin / 食物提示框 / 不用按 Shift
#[test]
fn tooltip_without_shift() {
    let hooks = hooks();
    let c = ClientContent::of(&hooks);
    let comps = gather(c, "bread", false);
    assert_eq!(comps.len(), 1, "不按 Shift 时组件个数");
}
