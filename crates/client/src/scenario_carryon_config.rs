//! 场景测试：Carry On 的配置对搬运的作用（openspec 变更 mod-config-commands，`specs/mod-config/spec.md`「Carry On 配置的效果」）。
//!
//! 这里写前 7 个场景（搬运的数值）；画法的两个场景（不画手臂姿势、正面朝着玩家）不在这个文件里。
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//!
//! 约定：
//! - 配置文件在临时目录里（[`ConfigDir`]，测完删掉）：先用一份 `Hooks` 在空目录里加载，生成默认的 `carryon-common.toml`，
//!   把要改的那一行换掉写回去，再用新建的一份 `Hooks` 加载，装到 `Level` 和 `Mobs` 上（[`hooks_with`]）。
//! - 搬起、摞、打都走 `Interact::tick` 的真实左右键路径（`testkit::Rig`）。
//! - 每个场景先用默认配置跑一遍同样的摆法和操作当对照，两边只差配置文件里的那一行。
//! - 移动速度的倍数照客户端每刻给 `player.burden` 赋值的式子算（[`speed`]）。

use crate::inventory::Stack;
use crate::testkit::Rig;
use glam::{DVec3, IVec3};
use modtest::ConfigDir;
use sim::Blocks;
use sim::haul::Load;
use sim::hooks::{Env, Hooks, build};
use sim::level::{BlockEntity, Kind as BeKind};
use sim::mob::Kind;
use sim::player::GameMode;
use std::sync::Arc;
use world::AIR;
use world::blocks::reg;

// ---------------- 测试环境 ----------------

const COMMON: &str = "carryon-common.toml";

/// 新建一份模组列表 `[carryon]` 的事件总线，从 `dir` 加载配置。
fn load(dir: &ConfigDir) -> Hooks {
    let mods = modlist::selected(Some(&["carryon"])).unwrap_or_else(|e| panic!("模组列表里应有 carryon：{e}"));
    assert_eq!(mods.len(), 1, "应只选中 carryon");
    let h = build(&mods, &Env::default()).unwrap_or_else(|e| panic!("carryon 应通过启动检查：{e}"));
    h.load_configs(dir.path()).unwrap_or_else(|e| panic!("加载配置应成功：{e}"));
    h
}

/// 加载过配置的事件总线。`change` 是 None 时用默认配置；是 `(原来的行, 换成的行)` 时把默认的 `carryon-common.toml` 里
/// 那一行换掉再加载（行里不带缩进）。
fn hooks_with(change: Option<(&str, &str)>) -> Arc<Hooks> {
    let dir = ConfigDir::new();
    let first = load(&dir);
    let Some((old, new)) = change else {
        return Arc::new(first);
    };
    let text = dir.read(COMMON);
    assert_eq!(text.lines().filter(|l| l.trim() == old).count(), 1, "前提：默认的 {COMMON} 里应正好有一行 {old}：\n{text}");
    assert_eq!(text.matches(old).count(), 1, "前提：{old} 在 {COMMON} 里只出现一次，替换不会碰到别的地方");
    let changed = text.replace(old, new);
    dir.write(COMMON, &changed);
    let h = load(&dir);
    assert_eq!(dir.read(COMMON), changed, "前提：{new} 是合法的值，加载时不应改写文件");
    Arc::new(h)
}

/// 两手空着的玩家，站在 (0.5, 64, 0.5)。
fn rig(change: Option<(&str, &str)>, mode: GameMode) -> Rig {
    let mut r = Rig::new(hooks_with(change), mode);
    r.inv.items = [None; 36];
    r.inv.offhand = None;
    r
}

/// 潜行着右键一次。
fn sneak_click(r: &mut Rig) {
    assert!(r.inv.items[r.inv.selected].is_none() && r.inv.offhand.is_none(), "前提：两手空着");
    r.shift = true;
    r.right_click();
    r.shift = false;
}

fn carry_desc(r: &Rig) -> String {
    match r.inv.carry.as_deref() {
        None => "没有搬东西".into(),
        Some(Load::Block { id, .. }) => format!("方块 {}", reg().block(*id).name),
        Some(Load::Beast(m)) => format!("动物 {:?}", m.kind),
    }
}

fn carries_chest(r: &Rig) -> bool {
    matches!(r.inv.carry.as_deref(), Some(Load::Block { id, .. }) if reg().block(*id).name == "chest")
}

fn carries(r: &Rig, kind: Kind) -> bool {
    matches!(r.inv.carry.as_deref(), Some(Load::Beast(m)) if m.kind == kind)
}

/// 箱子放在玩家正前方 2 格：玩家脚底 (0.5, 64, 0.5)，箱子底面中心 (0.5, 64, 2.5)。
const CHEST: IVec3 = IVec3::new(0, 64, 2);

fn block_name(r: &Rig, p: IVec3) -> &'static str {
    reg().block(r.w.block(p.x, p.y, p.z)).name
}

/// 在 [`CHEST`] 放一个箱子（`full` 为真时 27 格各 64 个圆石，否则是空的），对准它潜行空手右键。
fn sneak_click_chest(r: &mut Rig, full: bool) {
    r.chest_at(CHEST);
    if full {
        let cobble = Stack::named("cobblestone", 64).expect("没有物品 cobblestone");
        r.lv.restore(CHEST, BeKind::Chest, BlockEntity { items: vec![Some(cobble); 27], ..Default::default() });
    }
    assert_eq!(block_name(r, CHEST), "chest", "前提：箱子放好了");
    r.aim(CHEST.as_dvec3() + 0.5);
    sneak_click(r);
}

/// 从世界里搬起一个箱子（装满的或空的），返回移动速度的倍数。
fn speed_with_chest(change: Option<(&str, &str)>, mode: GameMode, full: bool) -> f32 {
    let mut r = rig(change, mode);
    sneak_click_chest(&mut r, full);
    assert!(carries_chest(&r), "前提：应搬起了箱子，实际：{}", carry_desc(&r));
    let Some(Load::Block { inside, .. }) = r.inv.carry.as_deref() else { unreachable!() };
    let used = inside.as_ref().map_or(0, |b| b.items.iter().flatten().count());
    assert_eq!(used, if full { 27 } else { 0 }, "前提：搬着的箱子里有东西的格数");
    speed(&r)
}

/// 移动速度的倍数：客户端每刻给 `player.burden` 赋值的式子。
fn speed(r: &Rig) -> f32 {
    let load = r.inv.carry.as_deref().expect("前提：搬着东西");
    load.burden_by(&sim::haul::rules(&r.lv.hooks), r.p.mode == GameMode::Creative)
}

#[track_caller]
fn assert_speed(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() < 1e-5, "{what}：移动速度的倍数应是 {want}，实际 {got}");
}

/// 在玩家身后 2 格放一只成年鸡，转过去潜行空手右键搬起来，再转回来朝 +Z。
fn grab_chicken_behind(r: &mut Rig) {
    let pos = DVec3::new(0.5, 64.0, -1.5);
    let id = r.mobs.spawn(Kind::Chicken, pos, false, false);
    let h = r.mob(id).expect("刚放的鸡应在").height();
    r.p.y_rot = 180.0;
    r.aim(pos + DVec3::Y * (h / 2.0));
    sneak_click(r);
    r.p.y_rot = 0.0;
    assert!(carries(r, Kind::Chicken), "前提：应搬起了鸡，实际：{}", carry_desc(r));
    assert!(r.mob(id).is_none(), "前提：搬起以后鸡不在世界里");
}

/// 对准编号是 `id` 的生物的身体中间，不潜行右键一次。
fn click_mob(r: &mut Rig, id: u32) {
    let m = r.mob(id).expect("生物应在");
    let center = m.pos + DVec3::Y * (m.height() / 2.0);
    r.aim(center);
    r.right_click();
}

/// 世界里的鸡各摞在谁身上（0 是站在地上）。
fn chickens_on(r: &Rig) -> Vec<u32> {
    r.mobs.list.iter().filter(|m| m.kind == Kind::Chicken).map(|m| m.on).collect()
}

// ---------------- 搬得起来搬不起来 ----------------

// mod-config / Carry On 配置的效果 / 搬得多远
#[test]
fn max_distance_limits_lifting() {
    // 对照：默认配置
    let mut c = rig(None, GameMode::Survival);
    sneak_click_chest(&mut c, false);
    assert!(carries_chest(&c), "对照：默认配置下应能搬起 2 格外的箱子，实际：{}", carry_desc(&c));
    assert_eq!(c.w.block(CHEST.x, CHEST.y, CHEST.z), AIR, "对照：搬起后箱子那一格应空了");

    let mut r = rig(Some(("maxDistance = 2.5", "maxDistance = 1.0")), GameMode::Survival);
    sneak_click_chest(&mut r, false);
    assert!(r.inv.carry.is_none(), "maxDistance 是 1.0 时不应搬起 2 格外的箱子，实际：{}", carry_desc(&r));
    assert_eq!(block_name(&r, CHEST), "chest", "箱子应还在原处");
}

// mod-config / Carry On 配置的效果 / 多大的动物
#[test]
fn max_entity_width_limits_lifting() {
    // 对照：默认配置
    let mut c = rig(None, GameMode::Survival);
    let sheep = c.mob_ahead(Kind::Sheep, false);
    sneak_click(&mut c);
    assert!(carries(&c, Kind::Sheep), "对照：默认配置下应能搬起成年羊，实际：{}", carry_desc(&c));
    assert!(c.mob(sheep).is_none(), "对照：搬起后羊不在世界里");

    let mut r = rig(Some(("maxEntityWidth = 1.5", "maxEntityWidth = 0.5")), GameMode::Survival);
    let sheep = r.mob_ahead(Kind::Sheep, false);
    assert!(!r.mob(sheep).unwrap().baby(), "前提：是成年羊");
    sneak_click(&mut r);
    assert!(r.inv.carry.is_none(), "maxEntityWidth 是 0.5 时不应搬起成年羊，实际：{}", carry_desc(&r));
    assert!(r.mob(sheep).is_some(), "羊应还在世界里");
}

// ---------------- 摞 ----------------

// mod-config / Carry On 配置的效果 / 不许摞
#[test]
fn stackable_entities_off_keeps_chicken_in_hand() {
    // 对照：默认配置
    let mut c = rig(None, GameMode::Survival);
    grab_chicken_behind(&mut c);
    let sheep = c.mob_ahead(Kind::Sheep, false);
    click_mob(&mut c, sheep);
    assert!(c.inv.carry.is_none(), "对照：默认配置下鸡应摞上去了，实际还搬着：{}", carry_desc(&c));
    assert_eq!(chickens_on(&c), vec![sheep], "对照：鸡应摞在羊身上");

    let mut r = rig(Some(("stackableEntities = true", "stackableEntities = false")), GameMode::Survival);
    grab_chicken_behind(&mut r);
    let sheep = r.mob_ahead(Kind::Sheep, false);
    click_mob(&mut r, sheep);
    assert!(carries(&r, Kind::Chicken), "stackableEntities 是 false 时鸡应还在手上，实际：{}", carry_desc(&r));
    assert_eq!(chickens_on(&r), Vec::<u32>::new(), "世界里不应有鸡");
}

/// 正前方一只羊，上面摞着一只鸡（真实右键摞上去的），玩家搬着另一只鸡，不潜行右键这只羊。返回羊的编号。
fn stack_second_chicken(r: &mut Rig) -> u32 {
    let sheep = r.mob_ahead(Kind::Sheep, false);
    grab_chicken_behind(r);
    click_mob(r, sheep);
    assert!(r.inv.carry.is_none(), "前提：第一只鸡应摞上去了，实际还搬着：{}", carry_desc(r));
    assert_eq!(chickens_on(r), vec![sheep], "前提：羊上面摞着一只鸡");
    grab_chicken_behind(r);
    click_mob(r, sheep);
    sheep
}

// mod-config / Carry On 配置的效果 / 摞几只
#[test]
fn stack_limit_two_keeps_second_chicken_in_hand() {
    // 对照：默认配置
    let mut c = rig(None, GameMode::Survival);
    stack_second_chicken(&mut c);
    assert!(c.inv.carry.is_none(), "对照：默认配置下第二只鸡应摞上去了，实际还搬着：{}", carry_desc(&c));
    let on = chickens_on(&c);
    assert!(on.len() == 2 && on.iter().all(|&o| o != 0), "对照：两只鸡都应摞着，不在地上：{on:?}");

    let mut r = rig(Some(("maxEntityStackLimit = 10", "maxEntityStackLimit = 2")), GameMode::Survival);
    let sheep = stack_second_chicken(&mut r);
    assert!(carries(&r, Kind::Chicken), "maxEntityStackLimit 是 2 时第二只鸡应还在手上，实际：{}", carry_desc(&r));
    assert_eq!(chickens_on(&r), vec![sheep], "羊上面应还是只摞着第一只鸡");
}

// ---------------- 移动速度 ----------------

// mod-config / Carry On 配置的效果 / 方块的重量倍数
#[test]
fn block_slowness_multiplier_zero_ignores_contents() {
    // 对照：默认配置下装满的箱子比空的慢
    let (full, empty) = (speed_with_chest(None, GameMode::Survival, true), speed_with_chest(None, GameMode::Survival, false));
    assert_speed(empty, 0.85, "对照：默认配置下搬着空箱子");
    assert!(full < empty - 0.01, "对照：默认配置下搬着装满的箱子应比空的慢，实际装满 {full}、空的 {empty}");

    let change = Some(("blockSlownessMultiplier = 1.0", "blockSlownessMultiplier = 0.0"));
    assert_speed(speed_with_chest(change, GameMode::Survival, true), 0.85, "blockSlownessMultiplier 是 0.0，搬着装满的箱子");
    assert_speed(speed_with_chest(change, GameMode::Survival, false), 0.85, "blockSlownessMultiplier 是 0.0，搬着空箱子");
}

// mod-config / Carry On 配置的效果 / 创造模式不减速
#[test]
fn no_slowness_in_creative() {
    // 对照：默认配置下创造模式也减速
    let slow = speed_with_chest(None, GameMode::Creative, true);
    assert!(slow < 0.85, "对照：默认配置下创造模式搬着装满的箱子也应减速，实际 {slow}");

    let change = Some(("slownessInCreative = true", "slownessInCreative = false"));
    assert_speed(speed_with_chest(change, GameMode::Creative, true), 1.0, "slownessInCreative 是 false，创造模式搬着装满的箱子");
    // 只管创造模式：生存模式照样减速
    assert_speed(speed_with_chest(change, GameMode::Survival, true), slow, "slownessInCreative 是 false，生存模式搬着装满的箱子");
}

// ---------------- 搬着东西打 ----------------

/// 搬起一个箱子，对着正前方的一只成年羊打一下，返回羊打之前和之后的血量。
fn hit_sheep_with_chest(r: &mut Rig) -> (f32, f32) {
    sneak_click_chest(r, false);
    assert!(carries_chest(r), "前提：应搬起了箱子，实际：{}", carry_desc(r));
    let sheep = r.mob_ahead(Kind::Sheep, false);
    let before = r.mob(sheep).unwrap().health;
    assert!(r.it.hands.attack_strength() >= 20, "前提：攻击冷却应是蓄满的，实际 {}", r.it.hands.attack_strength());
    r.left_click();
    assert!(carries_chest(r), "打完以后应还搬着箱子，实际：{}", carry_desc(r));
    (before, r.mob(sheep).expect("羊应还活着").health)
}

// mod-config / Carry On 配置的效果 / 搬着东西也能打
#[test]
fn hit_while_carrying_hurts_sheep() {
    // 对照：默认配置
    let (before, after) = hit_sheep_with_chest(&mut rig(None, GameMode::Survival));
    assert_eq!(after, before, "对照：默认配置下搬着箱子打羊，羊不应掉血");

    let (before, after) = hit_sheep_with_chest(&mut rig(Some(("hitWhileCarrying = false", "hitWhileCarrying = true")), GameMode::Survival));
    assert!(after < before, "hitWhileCarrying 是 true 时搬着箱子打羊，羊应掉血，实际打之前 {before}、之后 {after}");
}
