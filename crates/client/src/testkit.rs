//! client 测试共用的测试世界（只在测试时编译）。从 interact.rs 的测试里抽出来，场景测试也用。

use crate::interact::{Beasts, EditWorld};
use glam::DVec3;
use sim::Blocks;
use std::collections::HashMap;
use world::{AIR, BlockId};

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
pub struct Flat(pub HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { world::STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 装着饰品栏的事件总线，每次给的是同一份。不碰全局注册表（它不加方块和物品）。
pub fn curios() -> std::sync::Arc<sim::hooks::Hooks> {
    static HOOKS: std::sync::LazyLock<std::sync::Arc<sim::hooks::Hooks>> =
        std::sync::LazyLock::new(|| std::sync::Arc::new(sim::hooks::build(&[&curios::MOD], &sim::hooks::Env::default()).expect("饰品栏应通过启动检查")));
    HOOKS.clone()
}

/// 有饰品格的空物品栏。
pub fn curios_inv() -> crate::inventory::Inventory {
    crate::inventory::Inventory { extra: sim::hooks::ExtraSlots::new(sim::hooks::SlotTable::of(&curios())), ..Default::default() }
}

/// 输入框里最后看到的候选：收到服务端发来的，要问的也问到了。
pub fn hints(before: &str, c: &mut crate::camera::Controller) -> Vec<String> {
    c.news();
    let list = crate::commands::hints(before, c);
    if c.ask(&mut Flat::default()) { crate::commands::hints(before, c) } else { list }
}

/// 原点附近没有骑着东西的玩家；动物用传进来的这群。
pub fn nobody(mobs: &mut sim::mob::Mobs) -> Beasts<'_> {
    let env = sim::mob::Env { who: sim::mob::PLAYER, pos: DVec3::ZERO, eye: DVec3::ZERO, bbox: sim::Aabb::at_feet(DVec3::ZERO, 0.6, 1.8), seen: true, prey: true, sneaking: false, held: None, off: None, worn: [None; 4], look: DVec3::Z, aim: None, day: 6000.0, radius: 8, rain: false, thunder: false, clock: 6000, time: 0 };
    Beasts { mobs, env, ride: None }
}

/// 交互的两半放在一起：按键和准星（直接取字段），权威的一半在 `hands`。
#[derive(Default)]
pub struct Interact {
    own: crate::interact::Interact,
    pub hands: crate::interact::Hands,
}

impl Interact {
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, p: &mut sim::player::Player, shift: bool, inv: &mut crate::inventory::Inventory, w: &mut impl crate::interact::EditWorld, lv: &mut sim::level::Level, b: &mut crate::interact::Beasts) {
        self.own.tick(&mut self.hands, p, shift, inv, w, lv, b);
    }
}

impl std::ops::Deref for Interact {
    type Target = crate::interact::Interact;
    fn deref(&self) -> &Self::Target {
        &self.own
    }
}

impl std::ops::DerefMut for Interact {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.own
    }
}

/// 交互场景的测试台（mod-interaction-events）：一个玩家、物品栏、测试世界（y < 64 是石头）、`Level`、`Mobs`、
/// 交互状态和掉落物。`Level` 和 `Mobs` 装上同一套事件总线。玩家站在 (0.5, 64, 0.5) 的石头上，朝 +Z（`y_rot` = 0）。
///
/// 每刻只走交互（`Interact::tick`，结尾执行 `lv.events` 里的玩家命令）和换装备（`Gear::tick`，照游戏里的先后在交互后面），
/// 不走生物的 AI、玩家物理。
pub struct Rig {
    pub p: sim::player::Player,
    pub gear: ::game::gear::Gear,
    pub inv: crate::inventory::Inventory,
    pub w: Flat,
    pub lv: sim::level::Level,
    pub mobs: sim::mob::Mobs,
    pub it: Interact,
    /// 掉落物（丢出、捡起用）。
    pub items: crate::game::Drops,
    /// 这一刻按着潜行。
    pub shift: bool,
}

impl Rig {
    pub fn new(hooks: std::sync::Arc<sim::hooks::Hooks>, mode: sim::player::GameMode) -> Self {
        let mut lv = sim::level::Level::new(1);
        lv.set_hooks(hooks.clone());
        let mut mobs = sim::mob::Mobs::new(1);
        mobs.set_hooks(hooks);
        let mut p = sim::player::Player::new(DVec3::new(0.5, 64.0, 0.5), mode);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 0.0, true);
        Self { p, gear: Default::default(), inv: Default::default(), w: Flat::default(), lv, mobs, it: Default::default(), items: crate::game::Drops::new(), shift: false }
    }

    /// 在玩家正前方 2 格（脚底 (0.5, 64, 2.5)）放一只生物，准星对准它的身体中间。返回它的编号。
    pub fn mob_ahead(&mut self, kind: sim::mob::Kind, baby: bool) -> u32 {
        let id = self.mobs.spawn(kind, DVec3::new(0.5, 64.0, 2.5), baby, false);
        let m = self.mob(id).expect("刚放的生物应在");
        let center = m.pos + DVec3::Y * (m.height() / 2.0);
        self.aim(center);
        id
    }

    /// 按编号找生物（死了、拿走了是 None）。
    pub fn mob(&self, id: u32) -> Option<&sim::mob::Mob> {
        self.mobs.find(id).map(|i| &self.mobs.list[i])
    }

    /// 俯仰对准 `target`（偏航不变）。
    pub fn aim(&mut self, target: DVec3) {
        let d = target - (self.p.pos + DVec3::Y * self.p.eye_height_target() as f64);
        self.p.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
    }

    /// 走一刻交互。装着 Carry On 时搬运键跟着潜行（默认绑在同一个键上）。
    pub fn tick(&mut self) {
        let shift = self.shift;
        carry_key(&mut self.p, &self.lv.hooks, shift);
        self.it.tick(&mut self.p, shift, &mut self.inv, &mut self.w, &mut self.lv, &mut nobody(&mut self.mobs));
        self.gear.tick(&mut self.p, &self.inv, &self.lv.enchantments);
    }

    /// 按下一次右键，走一刻（之后下一刻就能再右键）。
    pub fn right_click(&mut self) {
        self.it.press_use();
        self.tick();
        self.it.ready_use();
    }

    /// 按下一次左键，走一刻，松开。
    pub fn left_click(&mut self) {
        self.it.press_attack();
        self.tick();
        self.it.attack_down = false;
    }

    /// 在 `pos` 放一个空箱子并建好方块实体。
    pub fn chest_at(&mut self, pos: glam::IVec3) {
        let chest = world::blocks::reg().default_of("chest").expect("应有箱子");
        self.w.apply(&[(pos.to_array(), chest)]);
        self.lv.restore(pos, sim::level::Kind::Chest, sim::level::BlockEntity::default());
    }

    /// 手上搬着什么（要装着 Carry On）。
    pub fn carried(&self) -> Option<&carryon::Carry> {
        carried(&self.p, &self.lv.hooks)
    }

    /// Carry On：在正前方 (0, 64, 2) 放一个箱子，潜行、双手空着右键把它搬起来。之后 [`Self::carried`] 是这个箱子。
    pub fn carry_chest(&mut self) {
        let pos = glam::IVec3::new(0, 64, 2);
        self.chest_at(pos);
        self.aim(pos.as_dvec3() + 0.5);
        (self.inv.items[self.inv.selected], self.inv.offhand) = (None, None);
        self.shift = true;
        self.right_click();
        self.shift = false;
        assert!(self.carried().is_some(), "潜行空手右键箱子应搬了起来");
    }
}

/// 服务端记着的搬运键按着没有（客户端每刻告诉它的）；没装 Carry On 时什么也不做。
pub fn carry_key(p: &mut sim::player::Player, h: &sim::hooks::Hooks, down: bool) {
    if let Some(k) = h.attachment::<carryon::State>("carryon:state") {
        p.attachments.get_data(k).key_pressed = down;
    }
}

/// 玩家搬着什么；没搬、没装 Carry On 是 None。
pub fn carried<'a>(p: &'a sim::player::Player, h: &sim::hooks::Hooks) -> Option<&'a carryon::Carry> {
    p.attachments.get(h.attachment::<carryon::Carry>("carryon:carry")?).filter(|c| !c.is_none())
}

/// 让玩家搬着 `c`。
pub fn set_carried(p: &mut sim::player::Player, inv: &mut crate::inventory::Inventory, h: &sim::hooks::Hooks, c: carryon::Carry) {
    p.attachments.set_data(h.attachment("carryon:carry").expect("应装着 Carry On"), c);
    inv.hands = h.hands(&p.attachments);
}

/// 搬着一个方块（`entity` 是里面的东西）。
pub fn block_carry(state: BlockId, entity: Option<sim::level::BlockEntity>) -> carryon::Carry {
    carryon::Carry::Block(sim::hooks::BlockSnapshot { state, entity: entity.map(std::sync::Arc::new) })
}

/// 搬着的东西写成一行字。
pub fn carry_desc(c: Option<&carryon::Carry>) -> String {
    match c {
        None | Some(carryon::Carry::None) => "没有搬东西".into(),
        Some(carryon::Carry::Block(b)) => format!("方块 {}", world::blocks::reg().block(b.state).name),
        Some(carryon::Carry::Entity(m)) => format!("动物 {:?}", m.0.kind),
    }
}

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_WITH_MODS";

/// 要用测试模组（`modtest` 的 `rmc_test_a`、`rmc_test_b`）的测试这样写（design.md D13）：
///
/// ```ignore
/// #[test]
/// fn 计划刻随存档() {
///     with_test_mods(concat!(module_path!(), "::计划刻随存档"), || { /* 测试本体 */ });
/// }
/// ```
///
/// 父进程（平常跑测试时）把同一个测试二进制当子进程再跑一遍，只跑 `test` 这一个测试，等它结束，退出码不是 0 就 panic
/// （子进程的输出照样打出来）；子进程里最先装上测试模组，再跑 `body`。别的测试先碰了注册表也不影响子进程。
/// `test` 写 `module_path!()` 加 `::` 加测试函数名。
pub fn with_test_mods(test: &str, body: impl FnOnce()) {
    in_child_with(test, modtest::install_test_mods, body);
}

/// 和 [`with_test_mods`] 一样在子进程里跑，只是子进程里装的是给定的模组列表 `mods`（mod-entities design.md D14），
/// 建好的事件总线放进 `hooks::shared()`。装不上时 panic，信息里写原因。
pub fn with_mods(test: &str, mods: &[&sim::hooks::ModDef], body: impl FnOnce()) {
    let install = || {
        let rules = modtest::RulesDir::new();
        let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
        let hooks = sim::hooks::build_all(mods, &env).and_then(|b| b.install()).unwrap_or_else(|e| panic!("装不上模组：{e}"));
        crate::hooks::set_for_test(hooks);
    };
    in_child_with(test, install, body);
}

/// 本线程当作装了 `real_earth`：注册表换成只装它的，真实地球换成平地 `stub` 和地物表 `table`，不下载数据
/// （openspec 变更 earth-mod，design.md D10）。没调过的线程里只有自带的预设，等于没装模组。
pub fn real_earth(stub: real_earth::stub::Stub, table: Option<std::sync::Arc<world::worldgen::Table>>) {
    let mods = modlist::selected(Some(&["trees", "real_earth"])).expect("模组名单里有 real_earth");
    let built = sim::hooks::build_all(&mods, &Default::default()).unwrap_or_else(|e| panic!("real_earth 应通过启动检查：{e}"));
    world::generator::set_for_thread(Some(std::sync::Arc::new(built.generators)));
    real_earth::stub::set(stub, table);
}

/// 和 `with_test_mods` 一样在子进程里跑 `body`，但不装测试模组：只要一个干净的进程（比如先 `install_item_visuals`）。
pub fn in_child(test: &str, body: impl FnOnce()) {
    in_child_with(test, || {}, body);
}

fn in_child_with(test: &str, install: impl FnOnce(), body: impl FnOnce()) {
    // 测试二进制里的测试名不带 crate 名
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    if std::env::var(CHILD).as_deref() == Ok(name) {
        install();
        body();
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, name)
        .output()
        .expect("跑不起子进程");
    let text = |b: &[u8]| String::from_utf8_lossy(b).to_string();
    print!("{}", text(&out.stdout));
    eprint!("{}", text(&out.stderr));
    let ran = text(&out.stdout).contains("1 passed") || text(&out.stdout).contains("1 failed");
    assert!(ran, "子进程里没有跑到测试 {name}");
    assert!(out.status.success(), "测试 {name} 在子进程里失败了（输出见上）");
}

/// 有物品模型的物品：石头、熔炉、箱子。
pub const ITEM_MODELS: [&str; 3] = ["stone", "furnace", "chest"];

/// 后备的样子（`world::visual::fallback`，没有 jar 时用的）里物品没有模型，画物品模型的测试什么也画不出来。
/// 这里在后备之上给 `ITEM_MODELS` 里的物品各配一个整格立方体模型：0 到 1 的 6 个面，贴图层 0，不染色。
/// 只能在进程里第一次用到样子之前调（样子只能设一次），所以放在 `in_child` / `with_test_mods` 的本体开头；
/// 已经设过别的样子时 panic。
pub fn install_item_visuals() {
    use world::visual::{Quad, qflag};
    let mut v = world::visual::fallback();
    let r = world::blocks::reg();
    let base = v.quads.len() as u32;
    // 6 个面：下、上、北、南、西、东（DIR_VEC 的顺序），每面 4 个角逆时针
    let faces: [[[f32; 3]; 4]; 6] = [
        [[0.0, 0.0, 1.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0]],
        [[0.0, 1.0, 0.0], [0.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 0.0]],
        [[1.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        [[0.0, 1.0, 1.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0]],
        [[0.0, 1.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0]],
        [[1.0, 1.0, 1.0], [1.0, 0.0, 1.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
    ];
    for (dir, pos) in faces.into_iter().enumerate() {
        let d = dir as u32;
        v.quads.push(Quad { pos, uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]], layer: 0, flags: d | d << qflag::SHADE, tint: 0xFF_FFFF, pad: 0 });
    }
    for name in ITEM_MODELS {
        let id = sim::item::Stack::named(name, 1).unwrap_or_else(|| panic!("没有物品 {name}")).id;
        let it = r.item_of(id).unwrap_or_else(|| panic!("{name} 不是物品"));
        let i = (it as *const _ as usize - r.items.as_ptr() as usize) / std::mem::size_of::<world::blocks::Item>();
        v.items[i].quads = (base..base + 6).collect();
        // 架子上、头上各挪一点，好认出用了哪一种摆法
        v.items[i].shelf.trans = [0.0, 0.0, 4.0];
        v.items[i].head.trans = [0.0, 8.0, 0.0];
    }
    world::visual::set(v);
    let stone = sim::item::Stack::named("stone", 1).unwrap().id;
    assert!(world::visual::visuals().item(stone).is_some_and(|l| l.quads.len() == 6), "样子已经设过了，install_item_visuals 要在进程里最先调");
}

#[cfg(test)]
mod with_mods_tests {
    use super::*;

    /// 子进程里装上了测试模组；父进程里不跑本体。
    #[test]
    fn child_has_test_mods() {
        with_test_mods(concat!(module_path!(), "::child_has_test_mods"), || {
            assert!(std::env::var(CHILD).is_ok());
            assert!(world::blocks::reg().find("rmc_test_a:toggle").is_some());
        });
    }

    /// 子进程里装上物品模型以后，熔炉的物品模型画出 6 个面（36 个顶点）。
    #[test]
    fn item_visuals_in_child() {
        in_child(concat!(module_path!(), "::item_visuals_in_child"), || {
            install_item_visuals();
            let id = sim::item::Stack::named("furnace", 1).unwrap().id;
            let look = crate::blockitem::paint_stack(&sim::item::Stack::new(id, 1), false, crate::blockitem::At::Hand).unwrap();
            let mut v = crate::blockitem::Verts::default();
            crate::blockitem::emit_paint(&mut v, &look, &glam::Mat4::IDENTITY, &glam::Mat4::IDENTITY, [1.0, 0.0], false);
            assert_eq!(v.solid.len() + v.glass.len(), 36);
        });
    }
}
/// 界面测试用：把散着的物品栏、`Level` 装成一局游戏交给界面，做完装回去。开着的那个方块放在它的位置上。
pub fn with_port<R>(sc: &mut crate::gui::screen::Screen, inv: &mut crate::inventory::Inventory, lv: &mut sim::level::Level, f: impl FnOnce(&mut crate::gui::screen::Screen, &mut ::game::menu::Port) -> R) -> R {
    with_mode(sc.creative, sc, inv, lv, f)
}

/// 同 [`with_port`]，玩家是不是创造模式另给。
pub fn with_mode<R>(creative: bool, sc: &mut crate::gui::screen::Screen, inv: &mut crate::inventory::Inventory, lv: &mut sim::level::Level, f: impl FnOnce(&mut crate::gui::screen::Screen, &mut ::game::menu::Port) -> R) -> R {
    let mode = if creative { sim::player::GameMode::Creative } else { sim::player::GameMode::Survival };
    let mut g = ::game::Game::new(DVec3::ZERO, mode);
    let mut w = Flat::default();
    if let Some(m) = sc.menu {
        w.apply(&[(m.pos().to_array(), sc.c.state)]);
    }
    g.menu = sc.c.clone();
    std::mem::swap(&mut g.inv, inv);
    std::mem::swap(&mut g.lv, lv);
    let r = f(sc, &mut ::game::menu::Port::new(&mut g, &mut w));
    std::mem::swap(&mut g.inv, inv);
    std::mem::swap(&mut g.lv, lv);
    r
}

/// 同 [`with_port`]，方块里没有东西的界面用。
pub fn with_inv<R>(sc: &mut crate::gui::screen::Screen, inv: &mut crate::inventory::Inventory, f: impl FnOnce(&mut crate::gui::screen::Screen, &mut ::game::menu::Port) -> R) -> R {
    with_port(sc, inv, &mut sim::level::Level::new(1), f)
}

/// 配方查看（`mods/jei`）里列的全部分类，资料用客户端真的那份。
pub fn recipe_table() -> &'static [modapi::client::recipe_view::Category] {
    jei::recipes::init(&crate::gui::overlay::Source);
    jei::recipes::table()
}
