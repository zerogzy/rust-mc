//! client 层的 Carry On 场景测试（openspec 变更 mod-client-render，`specs/carryon/spec.md`，design.md D7、D9）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。这里放「Carry On 在模组列表里」的
//! "不放 jar 也能启动"和「不装时搬不起来」的两个场景；画法在 `mods/carryon/tests/scenario_carryon.rs`。
//!
//! 约定：
//! - 搬起、放下走 `Interact::tick` 的真实右键路径（tick 的 `shift` 参数为真就是潜行）；事件总线用 `modlist` 里的模组
//!   `sim::hooks::build` 出来，装到 `Level` 和 `Mobs` 上。InControl 注册的附件类型在全局注册表里，所以这两个场景在子进程里
//!   跑（[`in_child`]），子进程最先用模组列表 `[incontrol]` 装上全局注册表。
//! - "不放 jar 也能启动"照 `hooks::load` 的步骤走（扫模组目录 → 拿掉不在列表里的 jar → 装进全局 → `modlist::start` →
//!   检查要从 jar 读资源的模组），只是模组目录换成空的临时目录：`hooks::load` 固定读 `paths::mods()`（`run/mods/`），
//!   不能指定目录，而本机的 `run/mods/` 里可能放着 jar。装全局注册表、全局 jar 表，所以也在子进程里跑。
//! - 临时目录（规则目录、模组目录）都是系统临时目录下的 `rmc-test-*`，测完删掉。

use crate::interact::{EditWorld, Interact};
use crate::inventory::{Inventory, Stack};
use crate::testkit::{Flat, in_child, nobody};
use glam::{DVec3, IVec3};
use modtest::RulesDir;
use sim::Blocks;
use sim::hooks::{Env, Hooks, ModDef, build, build_all};
use sim::level::{BlockEntity, Kind, Level};
use sim::mob::Mobs;
use sim::player::{GameMode, Player};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

// ---------------- 测试环境 ----------------

fn id(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 游戏模组列表里按 `ids` 选出来的模组（顺序照 `modlist::ALL`）。
fn mods(ids: &[&str]) -> Vec<&'static ModDef> {
    let m = modlist::selected(Some(ids)).unwrap_or_else(|e| panic!("模组列表里应有 {ids:?}：{e}"));
    assert_eq!(m.len(), ids.len(), "应正好选中 {ids:?}");
    m
}

/// 子进程里最先用模组列表 `[incontrol]` 装上全局注册表（InControl 的附件类型在全局注册表里）。
fn install_incontrol() {
    let rules = RulesDir::new();
    build_all(&mods(&["incontrol"]), &Env { rules_dir: rules.path().to_path_buf() })
        .and_then(|b| b.install())
        .unwrap_or_else(|e| panic!("装不上含 incontrol 的全局注册表：{e}"));
}

/// 一个玩家、物品栏、测试世界（y < 64 是石头）、Level、Mobs 和交互状态，Level 和 Mobs 装上同一套事件总线。
struct Rig {
    p: Player,
    inv: Inventory,
    w: Flat,
    lv: Level,
    mobs: Mobs,
    it: Interact,
    _rules: RulesDir,
}

impl Rig {
    /// 用模组列表 `ids` 建事件总线（规则目录用临时的）；生存模式玩家站在 (0.5,64,0.5) 的石头上，朝 +Z，两手空着。
    fn new(ids: &[&str]) -> Self {
        let rules = RulesDir::new();
        let h: Arc<Hooks> = Arc::new(build(&mods(ids), &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("模组列表 {ids:?} 应通过启动检查：{e}")));
        let mut lv = Level::new(1);
        lv.set_hooks(h.clone());
        let mut mobs = Mobs::new(1);
        mobs.set_hooks(h);
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 0.0, true);
        let mut inv = Inventory::default();
        inv.items = [None; 36];
        inv.offhand = None;
        inv.selected = 0;
        Self { p, inv, w: Flat::default(), lv, mobs, it: Interact::default(), _rules: rules }
    }

    /// 按下一次右键，走一刻；`shift` 为真是潜行着。
    fn right_click(&mut self, shift: bool) {
        self.it.press_use();
        self.it.tick(&mut self.p, shift, &mut self.inv, &mut self.w, &mut self.lv, &mut nobody(&mut self.mobs));
        self.it.ready_use();
    }

    /// 俯仰对准 `target`（偏航不变，朝 +Z）。按站着的眼睛高度算，只用在不潜行的时候。
    fn aim(&mut self, target: DVec3) {
        let d = target - (self.p.pos + DVec3::Y * self.p.eye_height_target() as f64);
        self.p.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
    }

    /// 在 [`CHEST`] 放一个箱子并建好方块实体，里面是 `items`。
    fn chest_at(&mut self, items: Vec<Option<Stack>>) {
        self.w.apply(&[(CHEST.to_array(), id("chest"))]);
        self.lv.restore(CHEST, Kind::Chest, BlockEntity { items, ..Default::default() });
    }

    /// 两手空着、潜行着右键 [`CHEST`] 上的箱子（俯仰 48°，和 `scenario_mod_events` 的 `sneak_lift_chest` 一样）。
    fn sneak_click_chest(&mut self) {
        assert!(self.inv.items.iter().all(|s| s.is_none()) && self.inv.offhand.is_none(), "前提：两手空着");
        self.p.x_rot = 48.0;
        self.right_click(true);
    }

    fn is_chest(&self, pos: IVec3) -> bool {
        reg().block(self.w.block(pos.x, pos.y, pos.z)).name == "chest"
    }
}

/// 箱子放在玩家正前方脚边。
const CHEST: IVec3 = IVec3::new(0, 64, 1);

/// 箱子里的东西：名字 → 总个数。
fn contents(be: &BlockEntity) -> Vec<(&'static str, u32)> {
    let mut m = std::collections::BTreeMap::new();
    for s in be.items.iter().flatten() {
        *m.entry(s.name()).or_insert(0u32) += s.count as u32;
    }
    m.into_iter().collect()
}

/// 一个装着 3 个圆石的箱子的格子（27 格，第 1 格是 3 个圆石）。
fn three_cobble() -> Vec<Option<Stack>> {
    let mut items = vec![None; 27];
    items[0] = Some(Stack::named("cobblestone", 3).expect("没有物品 cobblestone"));
    items
}

// ---------------- 不装时搬不起来 ----------------

// carryon / 不装时搬不起来 / 不装时右键照常
#[test]
fn without_carryon_sneak_click_does_not_lift() {
    in_child(concat!(module_path!(), "::without_carryon_sneak_click_does_not_lift"), || {
        install_incontrol();
        // 对照：模组列表里多一个 carryon，同样的操作能搬起来（证明对准了箱子、条件都满足）
        let mut c = Rig::new(&["incontrol", "carryon"]);
        c.chest_at(three_cobble());
        c.sneak_click_chest();
        assert!(c.inv.carry.is_some(), "对照：模组列表里有 carryon 时，两手空着潜行右键箱子应搬起来");
        assert_eq!(c.w.block(CHEST.x, CHEST.y, CHEST.z), AIR, "对照：搬起后箱子那一格应空了");

        // 模组列表只有 incontrol
        let mut g = Rig::new(&["incontrol"]);
        assert!(!g.lv.hooks.has_mod("carryon"), "前提：模组列表里没有 carryon");
        g.chest_at(three_cobble());
        g.sneak_click_chest();
        assert!(g.inv.carry.is_none(), "模组列表只有 incontrol 时，玩家不应搬着东西：{:?}", g.inv.carry.as_deref().map(|_| "搬着东西"));
        assert!(g.is_chest(CHEST), "箱子应还在原处 {CHEST}");
        let be = g.lv.entities.get(&CHEST).expect("箱子的方块实体应还在");
        assert_eq!(contents(be), vec![("cobblestone", 3)], "箱子里应还是 3 个圆石");
    });
}

// carryon / 不装时搬不起来 / 已经搬着的还能放下
#[test]
fn without_carryon_carried_chest_can_be_placed() {
    in_child(concat!(module_path!(), "::without_carryon_carried_chest_can_be_placed"), || {
        install_incontrol();
        let mut g = Rig::new(&["incontrol"]);
        assert!(!g.lv.hooks.has_mod("carryon"), "前提：模组列表里没有 carryon");
        // 已经搬着一个装着 3 个圆石的箱子（像从存档里读出来的那样）
        let inside = BlockEntity { items: three_cobble(), ..Default::default() };
        g.inv.carry = Some(Box::new(sim::haul::Load::Block { id: id("chest"), inside: Some(inside), hive: None }));
        // 右键地面：点 (0,63,1) 那块石头的顶面中心，不潜行
        let ground = IVec3::new(0, 63, 1);
        let want = ground + IVec3::Y;
        assert_eq!(g.w.block(ground.x, ground.y, ground.z), STONE, "前提：点的那一格是石头");
        assert_eq!(g.w.block(want.x, want.y, want.z), AIR, "前提：顶面外的那一格是空的");
        g.aim(ground.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
        g.right_click(false);
        assert!(g.inv.carry.is_none(), "放下以后玩家不应再搬着东西");
        assert!(g.is_chest(want), "箱子应放在点的那一格 {ground} 顶面外的 {want}，实际那里是 {}", reg().block(g.w.block(want.x, want.y, want.z)).name);
        let chests: Vec<_> = g.w.0.iter().filter(|(_, b)| reg().block(**b).name == "chest").map(|(p, _)| *p).collect();
        assert_eq!(chests, vec![want.to_array()], "世界里应只有放下的这一个箱子");
        let be = g.lv.entities.get(&want).expect("放下的箱子应有方块实体");
        assert_eq!(contents(be), vec![("cobblestone", 3)], "放下的箱子里应还是 3 个圆石");
    });
}

// ---------------- Carry On 在模组列表里 ----------------

/// 空的临时模组目录：`<系统临时目录>/rmc-test-carryon-mods-<进程号>`，drop 时删掉。
struct EmptyDir(PathBuf);

impl EmptyDir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("rmc-test-carryon-mods-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时模组目录");
        Self(p)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for EmptyDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// carryon / Carry On 在模组列表里 / 不放 jar 也能启动
#[test]
fn starts_without_carryon_jar() {
    in_child(concat!(module_path!(), "::starts_without_carryon_jar"), || {
        let dir = EmptyDir::new();
        assert_eq!(std::fs::read_dir(dir.path()).expect("读临时模组目录").count(), 0, "前提：模组目录是空的");
        let rules = RulesDir::new();
        let log = world::log::Capture::start();
        // 照 hooks::load：模组列表用游戏的全部模组（里面有 carryon），模组目录换成空的
        let ids: Vec<&str> = modlist::selected(None).expect("游戏的模组列表").iter().map(|m| m.id).collect();
        assert!(ids.contains(&"carryon"), "前提：模组列表里有 carryon：{ids:?}");
        let mut jars = modjar::Jars::scan(dir.path()).unwrap_or_else(|e| panic!("扫空的模组目录应成功：{e}"));
        jars.check(&ids, &[]);
        modjar::install(jars).unwrap_or_else(|e| panic!("装模组 jar 表应成功：{e}"));
        let hooks = modlist::start(None, &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("模组目录是空的时启动应成功，结果报错：{e}"));
        modjar::get().warn_wanted(hooks.jar_resources());
        assert!(hooks.has_mod("carryon"), "启动后模组列表里应有 carryon");
        assert!(
            log.lines().iter().any(|l| l.contains("carryon") && l.contains("2.12.4")),
            "日志里应有一条同时含 carryon 和 2.12.4 的警告，收到的：{:#?}",
            log.lines()
        );
    });
}
