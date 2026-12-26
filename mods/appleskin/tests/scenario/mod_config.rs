//! AppleSkin 配置的场景测试（openspec 变更 mod-config-commands，`specs/mod-config` 的需求「AppleSkin 的配置」，design.md D1～D4）。
//!
//! 配置文件只写 `modtest::ConfigDir` 的临时目录。改配置的做法：先用一份 `Hooks` 在空目录里加载，生成默认文件；
//! 换掉其中一行写回去；再用新建的一份 `Hooks` 加载（一份 `Hooks` 只加载一次）。
//! 效果类的场景都用同样的玩家、同样的画法，先在默认配置下画一遍当对照。

use appleskin::hud::{EXHAUSTION_LEVEL, HEALTH_RESTORED, HUNGER_RESTORED, MOD_ICONS, SATURATION_LEVEL};
use modapi::client::{ClientContent, ClientTick, GatherTooltip};
use modapi::{Hooks, Slot, Stack};
use modtest::client::{draw_hud, Draw, FakePlayer, Recorded};
use modtest::ConfigDir;

const FILE: &str = "appleskin-client.toml";
const EPS: f32 = 0.005;

fn hooks() -> Hooks {
    modapi::build(&[&appleskin::MOD], &modapi::Env::default()).unwrap()
}

/// 新建一份 `Hooks`，从 `dir` 加载配置。
fn load(dir: &ConfigDir) -> Hooks {
    let h = hooks();
    h.load_configs(dir.path()).unwrap();
    h
}

/// 默认配置：在空目录里加载。
fn load_default() -> Hooks {
    load(&ConfigDir::new())
}

/// 生成默认文件，把 `key = from` 换成 `key = to`，再用新的一份 `Hooks` 加载。
fn load_with(key: &str, from: &str, to: &str) -> Hooks {
    load_edited(&[(key, from, to)])
}

/// 同 [`load_with`]，一次改几项。
fn load_edited(edits: &[(&str, &str, &str)]) -> Hooks {
    let dir = ConfigDir::new();
    load(&dir);
    let mut text = dir.read(FILE);
    for (key, from, to) in edits {
        let (old, new) = (format!("\t{key} = {from}"), format!("\t{key} = {to}"));
        let n = text.lines().filter(|l| *l == old).count();
        assert_eq!(n, 1, "默认文件里 {old:?} 的行数：{text}");
        text = text.replace(&old, &new);
    }
    dir.write(FILE, &text);
    let h = load(&dir);
    // 前提：改过的文件是合法的，没有被改正回去。
    assert_eq!(dir.read(FILE), text, "合法的文件被改写了");
    assert_eq!(dir.files(), [FILE], "多出了文件");
    h
}

/// 按名字取一个物品；名字不对时直接失败，免得测成"手上是空的"。
fn item(name: &str) -> Slot {
    let s = Stack::named(name, 1);
    assert!(s.is_some(), "物品 {name} 不存在");
    s
}

fn draw(hooks: &Hooks, player: &FakePlayer, gui_ticks: u32) -> Recorded {
    let mut rec = Recorded::new(320, 240);
    draw_hud(&ClientContent::of(hooks), player, &mut rec, 0.0, gui_ticks);
    rec
}

/// 某个层画的调用，拷出来好在两次画之间比较。
fn layer(rec: &Recorded, id: &str) -> Vec<Draw> {
    rec.of_layer(id).into_iter().cloned().collect()
}

// mod-config / AppleSkin 的配置 / 默认文件
#[test]
fn default_file() {
    let dir = ConfigDir::new();
    load(&dir);
    assert_eq!(dir.files(), [FILE]);
    // 注释原文照 26.3 版 jar 的 `squeek.appleskin.ModConfig`。
    assert_eq!(
        dir.lines(FILE),
        [
            "[client]",
            "\t#If true, shows the hunger and saturation values of food in its tooltip while holding SHIFT",
            "\tshowFoodValuesInTooltip = true",
            "\t#If true, shows the hunger and saturation values of food in its tooltip automatically (without needing to hold SHIFT)",
            "\tshowFoodValuesInTooltipAlways = true",
            "\t#If true, shows your current saturation level overlayed on the hunger bar",
            "\tshowSaturationHudOverlay = true",
            "\t#If true, shows the hunger (and saturation if showSaturationHudOverlay is true) that would be restored by food you are currently holding",
            "\tshowFoodValuesHudOverlay = true",
            "\t#If true, enables the hunger/saturation/health overlays for food in your off-hand",
            "\tshowFoodValuesHudOverlayWhenOffhand = true",
            "\t#If true, shows your food exhaustion as a progress bar behind the hunger bars",
            "\tshowFoodExhaustionHudUnderlay = true",
            "\t#If true, shows estimated health restored by food on the health bar",
            "\tshowFoodHealthHudOverlay = true",
            "\t#If true, health/hunger overlay will shake to match Minecraft's icon animations",
            "\tshowVanillaAnimationsOverlay = true",
            "\t#Alpha value of the flashing icons at their most visible point (1.0 = fully opaque, 0.0 = fully transparent)",
            "\t# Default: 0.65",
            "\t# Range: 0.0 ~ 1.0",
            "\tmaxHudOverlayFlashAlpha = 0.65",
        ]
    );
}

// mod-config / AppleSkin 的配置 / 关掉饱和度外框
#[test]
fn saturation_overlay_off() {
    // 规格没给消耗度；取 2.0，进度条才有东西可画。
    let player = FakePlayer { food_level: 20, saturation: 10.0, exhaustion: 2.0, ..Default::default() };

    let base = draw(&load_default(), &player, 1);
    let bar = layer(&base, EXHAUSTION_LEVEL);
    assert!(!layer(&base, SATURATION_LEVEL).is_empty(), "对照：默认配置下没画饱和度外框");
    assert_eq!(bar.len(), 1, "对照：默认配置下的消耗度进度条：{bar:?}");

    let rec = draw(&load_with("showSaturationHudOverlay", "true", "false"), &player, 1);
    assert_eq!(layer(&rec, SATURATION_LEVEL), [], "还画了饱和度外框");
    assert_eq!(layer(&rec, EXHAUSTION_LEVEL), bar, "消耗度进度条变了");
    // 图标图上只剩进度条，外框没有画到别的层里去。
    assert_eq!(rec.using(MOD_ICONS).len(), 1, "{:?}", rec.using(MOD_ICONS));
}

// mod-config / AppleSkin 的配置 / 关掉消耗度进度条
#[test]
fn exhaustion_underlay_off() {
    let player = FakePlayer { food_level: 20, saturation: 5.0, exhaustion: 2.0, ..Default::default() };

    let base = draw(&load_default(), &player, 1);
    let outline = layer(&base, SATURATION_LEVEL);
    assert_eq!(layer(&base, EXHAUSTION_LEVEL).len(), 1, "对照：默认配置下没画消耗度进度条");
    assert!(!outline.is_empty(), "对照：默认配置下没画饱和度外框");

    let rec = draw(&load_with("showFoodExhaustionHudUnderlay", "true", "false"), &player, 1);
    assert_eq!(layer(&rec, EXHAUSTION_LEVEL), [], "还画了消耗度进度条");
    assert_eq!(layer(&rec, SATURATION_LEVEL), outline, "饱和度外框变了");
    assert_eq!(rec.using(MOD_ICONS).len(), outline.len(), "{:?}", rec.using(MOD_ICONS));
}

/// 给苹果收集提示框内容，返回追加了几个组件。
fn apple_components(hooks: &Hooks, shift: bool) -> usize {
    let mut ev = GatherTooltip::new(item("apple").unwrap(), shift);
    ClientContent::of(hooks).fire_gather_tooltip(&mut ev);
    ev.into_components().len()
}

// mod-config / AppleSkin 的配置 / 提示框只在按着 Shift 时有
#[test]
fn tooltip_only_with_shift() {
    let base = load_default();
    assert_eq!(apple_components(&base, false), 1, "对照：默认配置下没按 Shift");
    assert_eq!(apple_components(&base, true), 1, "对照：默认配置下按着 Shift");

    let h = load_with("showFoodValuesInTooltipAlways", "true", "false");
    assert_eq!(apple_components(&h, false), 0, "没按 Shift 时还有食物组件");
    assert_eq!(apple_components(&h, true), 1, "按着 Shift 时没有食物组件");
}

/// 饥饿 10、主手拿面包，闪烁走一个来回（24 刻），每刻画一次；返回每刻里食物预览最大的不透明度。
/// 饱和度取 0：饱和度层里就只有面包带来的增量，没有玩家自己那一份不透明的外框。
fn flash_alphas(hooks: &Hooks) -> Vec<f32> {
    let c = ClientContent::of(hooks);
    let player = FakePlayer { food_level: 10, saturation: 0.0, main_hand: item("bread"), ..Default::default() };
    // 第一次画时才查手上的食物，之后闪烁才开始走。
    draw(hooks, &player, 1);
    (0..24)
        .map(|t| {
            c.fire_client_tick(&ClientTick { player: &player });
            let rec = draw(hooks, &player, 2 + t);
            let max = |id: &str| {
                let d = rec.of_layer(id);
                assert!(!d.is_empty(), "第 {} 刻：{id} 没画预览", t + 1);
                d.iter().map(|d| d.alpha()).fold(0.0, f32::max)
            };
            let (hunger, saturation) = (max(HUNGER_RESTORED), max(SATURATION_LEVEL));
            assert!((hunger - saturation).abs() < EPS, "第 {} 刻：饥饿 {hunger}、饱和度 {saturation} 不一样", t + 1);
            hunger
        })
        .collect()
}

/// 最大值是 `want`，而且确实走完一个来回：先升上去，最后回到 0。
fn assert_flash_peak(alphas: &[f32], want: f32) {
    let peak = alphas.iter().copied().fold(0.0, f32::max);
    assert!((peak - want).abs() < EPS, "最大不透明度 {peak} ≠ {want}：{alphas:?}");
    assert!(alphas[0] < want - EPS, "一开始就是最大值：{alphas:?}");
    assert!(alphas[alphas.len() - 1] < EPS, "没有回到 0：{alphas:?}");
}

// mod-config / AppleSkin 的配置 / 闪烁的最大不透明度
#[test]
fn flash_max_alpha() {
    assert_flash_peak(&flash_alphas(&load_default()), 0.65);
    assert_flash_peak(&flash_alphas(&load_with("maxHudOverlayFlashAlpha", "0.65", "0.2")), 0.2);
}

// ---------------- 补充：规格场景没单独写的 5 项 ----------------
//
// 不是规格里的场景；期望照需求的「每项 SHALL 控制对应的画法」和 jar 里每项的注释。

/// 四种叠加都有得画的玩家：饱和度外框、消耗度进度条、饥饿和饱和度预览、血量预览（吃完面包饥饿到 18）。
/// 饱和度大于 0、血量大于 4，图标都不抖。
fn all_overlays_player(main_hand: Slot, off_hand: Slot) -> FakePlayer {
    FakePlayer { health: 10.0, food_level: 13, saturation: 2.0, exhaustion: 2.0, main_hand, off_hand, ..Default::default() }
}

/// 一帧里 AppleSkin 各层画的东西。
#[derive(Debug, PartialEq)]
struct Overlays {
    exhaustion: Vec<Draw>,
    /// 玩家自己的饱和度外框（不透明）。
    saturation: Vec<Draw>,
    /// 手上食物带来的饱和度（闪烁，半透明）。
    saturation_preview: Vec<Draw>,
    hunger_preview: Vec<Draw>,
    health_preview: Vec<Draw>,
}

/// 推进 4 刻让闪烁走到一半再画，好按不透明度分开饱和度层里的两部分。
fn overlays(hooks: &Hooks, player: &FakePlayer) -> Overlays {
    draw(hooks, player, 1);
    for _ in 0..4 {
        ClientContent::of(hooks).fire_client_tick(&ClientTick { player });
    }
    let rec = draw(hooks, player, 2);
    let (saturation, saturation_preview) = layer(&rec, SATURATION_LEVEL).into_iter().partition(|d| d.alpha() > 1.0 - EPS);
    Overlays {
        exhaustion: layer(&rec, EXHAUSTION_LEVEL),
        saturation,
        saturation_preview,
        hunger_preview: layer(&rec, HUNGER_RESTORED),
        health_preview: layer(&rec, HEALTH_RESTORED),
    }
}

/// 默认配置下的对照：五部分都画了。
fn default_overlays(player: &FakePlayer) -> Overlays {
    let o = overlays(&load_default(), player);
    for part in [&o.exhaustion, &o.saturation, &o.saturation_preview, &o.hunger_preview, &o.health_preview] {
        assert!(!part.is_empty(), "对照：默认配置下有一部分没画：{o:?}");
    }
    o
}

// mod-config / AppleSkin 的配置 / 补充：showFoodValuesInTooltip
//
// 这一项管"按着 Shift 时显示"，`showFoodValuesInTooltipAlways` 管"不按也显示"，所以要先关掉后者才看得出来。
#[test]
fn extra_food_values_in_tooltip() {
    let base = load_default();
    assert_eq!((apple_components(&base, false), apple_components(&base, true)), (1, 1), "对照：默认配置");
    let always_off = load_with("showFoodValuesInTooltipAlways", "true", "false");
    assert_eq!(apple_components(&always_off, true), 1, "对照：只关掉 Always，按着 Shift");

    let both_off = load_edited(&[("showFoodValuesInTooltip", "true", "false"), ("showFoodValuesInTooltipAlways", "true", "false")]);
    assert_eq!(apple_components(&both_off, true), 0, "两项都关了，按着 Shift 还有食物组件");
    assert_eq!(apple_components(&both_off, false), 0, "两项都关了，没按 Shift 还有食物组件");

    // 只关这一项：不按 Shift 的显示归 Always 管，照旧。
    let h = load_with("showFoodValuesInTooltip", "true", "false");
    assert_eq!(apple_components(&h, false), 1, "只关这一项，没按 Shift 时的食物组件没了");
}

// mod-config / AppleSkin 的配置 / 补充：showFoodValuesHudOverlay
#[test]
fn extra_food_values_hud_overlay() {
    let player = all_overlays_player(item("bread"), None);
    let base = default_overlays(&player);
    let got = overlays(&load_with("showFoodValuesHudOverlay", "true", "false"), &player);
    // 注释写明这一项连饱和度的预览一起管；血量预览另有一项。
    assert_eq!(got, Overlays { hunger_preview: vec![], saturation_preview: vec![], ..base });
}

// mod-config / AppleSkin 的配置 / 补充：showFoodValuesHudOverlayWhenOffhand
#[test]
fn extra_food_values_hud_overlay_when_offhand() {
    let off = all_overlays_player(item("cobblestone"), item("bread"));
    let base = default_overlays(&off);
    let got = overlays(&load_with("showFoodValuesHudOverlayWhenOffhand", "true", "false"), &off);
    // 注释写明管饥饿、饱和度、血量三种预览。
    assert_eq!(got, Overlays { hunger_preview: vec![], saturation_preview: vec![], health_preview: vec![], ..base });

    // 主手拿着食物时不受影响。
    let main = all_overlays_player(item("bread"), None);
    let got = overlays(&load_with("showFoodValuesHudOverlayWhenOffhand", "true", "false"), &main);
    assert_eq!(got, default_overlays(&main), "主手食物的预览变了");
}

// mod-config / AppleSkin 的配置 / 补充：showFoodHealthHudOverlay
#[test]
fn extra_food_health_hud_overlay() {
    let player = all_overlays_player(item("bread"), None);
    let base = default_overlays(&player);
    let got = overlays(&load_with("showFoodHealthHudOverlay", "true", "false"), &player);
    assert_eq!(got, Overlays { health_preview: vec![], ..base });
}

// mod-config / AppleSkin 的配置 / 补充：showVanillaAnimationsOverlay
//
// 原版的饥饿图标在饱和度为 0、界面刻是（饥饿值 × 3 + 1）的倍数时抖，血量不超过 4 时心每刻都抖。
// 默认配置下叠加层跟着抖；关掉以后留在不抖时的位置（y = 201），别的都不变。
#[test]
fn extra_vanilla_animations_overlay() {
    const Y: i32 = 201;
    let player = FakePlayer { health: 4.0, food_level: 13, saturation: 0.0, main_hand: item("bread"), ..Default::default() };
    let on = load_default();
    let off = load_with("showVanillaAnimationsOverlay", "true", "false");
    for id in [HUNGER_RESTORED, SATURATION_LEVEL, HEALTH_RESTORED] {
        let mut shaken = false;
        // 每次抖多少是随机的，可能正好是 0，所以看 10 次。
        for gui in (1..=10).map(|k| k * 40) {
            let base = layer(&draw(&on, &player, gui), id);
            assert!(!base.is_empty(), "对照：默认配置下 {id} 没画（界面刻 {gui}）");
            shaken |= base.iter().any(|d| d.y != Y);
            let still: Vec<Draw> = base.into_iter().map(|d| Draw { y: Y, ..d }).collect();
            assert_eq!(layer(&draw(&off, &player, gui), id), still, "关掉以后的 {id}（界面刻 {gui}）");
        }
        assert!(shaken, "对照：默认配置下 {id} 没有跟着抖");
    }
}
