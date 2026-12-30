//! 场景测试：背包和开着的容器经包同步（openspec 变更 net-inventory，`specs/net-inventory/spec.md`），客户端这一侧。
//! 只看发了什么包、服务端拒绝什么、几个玩家的，在 `crates/server/tests/scenario/`。
//!
//! 约定：
//! - 整个应用（`App`）在测试里建不出来，用 `Controller`：走一刻是 `Controller::frame`，两刻之间收发是 `Local::receive`、`Local::sync`；
//! - 点击照联机时的走法：`server::action::write` 写成包，`Items::sent` 先改自己这边，再从本地连接发出去；
//! - 要从服务端发特别的包时，用内嵌服务端那一头的连接发；
//! - “影子”是另一局 `Game`，它的世界里没有箱子，只有 `Items::shadow` 写进去的东西。

use crate::camera::Controller;
use crate::replica::inventory::{Items, Screen};
use crate::testkit::Flat;
use ::game::access::{EditWorld, edit};
use ::game::inventory::Inventory;
use ::game::menu::{Container, ContainerInput, SlotRef};
use ::game::{Action, Game};
use glam::{DVec3, IVec3};
use protocol::game::inventory::*;
use protocol::game::player::ClientboundSetHeldSlot;
use protocol::game::types::ItemStack;
use protocol::Component;
use server::sync::inventory::write_menu;
use sim::item::{Name, Slot, Stack};
use sim::level::{BlockEntity, kind};
use sim::player::GameMode;
use sim::uses::Menu;
use world::AIR;

// ---------------- 辅助 ----------------

/// 开着的方块在哪。
const AT: IVec3 = IVec3::new(0, 64, 2);

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

/// 两份背包和容器逐格相同。合成格只比容器列出来的那几格。
fn same(got: (&Inventory, &Container), want: (&Inventory, &Container), when: &str) {
    let ((inv, menu), (inv2, menu2)) = (got, want);
    assert_eq!(inv.items, inv2.items, "{when}：背包 36 格");
    assert_eq!((inv.armor.clone(), inv.offhand.clone()), (inv2.armor.clone(), inv2.offhand.clone()), "{when}：护甲和副手");
    assert_eq!(inv.extra.slots, inv2.extra.slots, "{when}：饰品栏");
    assert_eq!(inv.selected, inv2.selected, "{when}：选中的快捷栏格子");
    assert_eq!(inv.carried, inv2.carried, "{when}：鼠标上的");
    assert_eq!((menu.id, menu.menu, menu.state), (menu2.id, menu2.menu, menu2.state), "{when}：开着的是哪个容器");
    assert_eq!(menu.slots, menu2.slots, "{when}：有哪些格子");
    for (i, &r) in menu2.slots.iter().enumerate() {
        assert_eq!(menu.get(inv, r), menu2.get(inv2, r), "{when}：第 {i} 个格子 {r:?}");
    }
    assert_eq!(menu.data, menu2.data, "{when}：数值");
}

/// 副本现在的样子，用来看它变没变。
#[derive(Debug, PartialEq)]
struct Snap {
    own: Vec<Slot>,
    selected: usize,
    pop: [u8; 36],
    id: i32,
    layout: Vec<SlotRef>,
    slots: Vec<Slot>,
    data: [u16; 4],
    title: Name,
    state_id: i32,
    screens: Vec<Screen>,
}

fn snap(r: &Items) -> Snap {
    let i = &r.inv;
    Snap {
        own: i.items.iter().chain(&i.armor).chain([&i.offhand, &i.carried]).chain(&i.craft).chain(&i.extra.slots).cloned().collect(),
        selected: i.selected,
        pop: i.pop,
        id: r.menu.id,
        layout: r.menu.slots.clone(),
        slots: r.menu.slots.iter().map(|&s| r.menu.get(i, s)).collect(),
        data: r.menu.data,
        title: r.menu.title.clone(),
        state_id: r.state_id,
        screens: r.screens.clone(),
    }
}

/// 单人的一局游戏，生存模式，背包是空的。
struct Stage {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Stage {
    /// 已经走过一刻：第一份整份的内容收到了，之后只收变了的。
    fn new() -> Self {
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.game.time.set(6000.0);
        // 装着饰品栏
        c.game.lv.set_hooks(crate::testkit::curios());
        c.game.inv = crate::testkit::curios_inv();
        c.replica.inventory.install_slots(c.game.inv.extra.table());
        c.game.open_own();
        let fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        let mut s = Self { c, w: Flat::default(), fx };
        s.tick("开局");
        assert!(s.c.replica.inventory.state_id > 0, "前提：第一份内容收到了");
        s
    }

    /// 走一刻，走完副本和权威相同。
    fn tick(&mut self, when: &str) {
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
        self.check(when);
    }

    fn check(&self, when: &str) {
        let (r, g) = (&self.c.replica, &self.c.game);
        same((&r.inventory.inv, &r.inventory.menu), (&g.inv, &g.menu), when);
        assert!(r.unknown.is_empty(), "{when}：有没人认的包：{:?}", r.unknown);
    }

    /// 在 [`AT`] 放下方块，里面先放好 `items`，还不打开。
    fn place(&mut self, block: &str, items: &[(usize, Slot)], title: Name) {
        let id = world::id_of(block).unwrap_or_else(|| panic!("应有方块 {block}"));
        self.w.apply(&[(AT.to_array(), id)]);
        let mut v = vec![None; sim::level::slot_count(id)];
        for (i, s) in items.iter().cloned() {
            v[i] = s;
        }
        if !v.is_empty() {
            self.c.game.lv.restore(AT, kind(id), BlockEntity { items: v, title, ..Default::default() });
        }
    }

    /// 打开 [`AT`] 的方块，走一刻，副本里它就开着了。
    fn open(&mut self, menu: Menu) {
        let state = self.w.0[&AT.to_array()];
        self.c.game.open_menu(menu, state, &mut self.w);
        self.tick("打开容器的这一刻");
        assert_ne!(self.c.replica.inventory.menu.id, 0, "副本里容器应开着");
    }

    fn chest(&mut self, items: &[(usize, Slot)]) {
        self.place("chest", items, Name::default());
        self.open(Menu::Chest(AT, None));
    }

    /// 照联机的走法办一个动作：写成包发出去，不走刻，当场收回来。返回时副本和权威相同。
    fn act(&mut self, a: Action) {
        let before = self.c.game.ticks;
        let c = &mut self.c;
        let p = server::action::write(&a, c.replica.inventory.state_id, &c.game.lv).unwrap_or_else(|| panic!("应有对应的包：{a:?}"));
        c.replica.inventory.sent(&a);
        c.local.connection.handle().send_any(p).unwrap_or_else(|e| panic!("包应发得出去：{e:?}"));
        c.local.receive(&mut c.game, &mut self.w);
        c.local.sync(&mut c.game, &mut c.replica);
        assert_eq!(c.game.ticks, before, "前提：没有走刻");
        self.check(&format!("发出 {a:?} 的当场"));
    }

    /// 这一格在开着的容器里的编号，照副本的格子表数。
    fn num(&self, r: SlotRef) -> i16 {
        self.c.replica.inventory.menu.slots.iter().position(|&s| s == r).unwrap_or_else(|| panic!("容器里应有 {r:?}")) as i16
    }

    fn click(&mut self, r: SlotRef, button_num: u8, input: ContainerInput) {
        let (container_id, slot_num) = (self.c.replica.inventory.menu.id, self.num(r));
        self.act(Action::ContainerClick { container_id, slot_num, button_num, input });
    }

    /// 左键点一下，再走一刻。
    fn left(&mut self, r: SlotRef) {
        self.click(r, 0, ContainerInput::Pickup);
        self.tick(&format!("左键点 {r:?} 以后的一刻"));
    }

    fn close(&mut self) {
        let container_id = self.c.replica.inventory.menu.id;
        self.act(Action::ContainerClose { container_id });
        self.tick("关掉以后的一刻");
    }

    /// 服务端直接发一个包给玩家，客户端收下。
    fn deliver<T: std::any::Any + Send + Sync>(&mut self, packet: T) {
        self.c.local.server.players[0].connection.send(packet).unwrap_or_else(|e| panic!("包应发得出去：{e:?}"));
        self.c.news();
    }

    /// 副本里开着的容器的这一格。
    fn got(&self, r: SlotRef) -> Slot {
        let i = &self.c.replica.inventory;
        i.menu.get(&i.inv, r)
    }

    fn drop_here(&mut self, s: Slot) {
        let at = self.c.game.player.pos;
        self.c.game.drops.spawn_item(at, DVec3::ZERO, s.unwrap(), 0);
    }
}

// ---------------- 背包经包同步 ----------------

// net-inventory / 背包经包同步 / 捡起东西
#[test]
fn 捡起东西图标弹一下() {
    let mut s = Stage::new();
    let before = s.c.replica.inventory.state_id;
    s.drop_here(st("stone", 3));
    s.tick("捡起的这一刻");
    let r = &s.c.replica.inventory;
    assert_eq!(s.c.game.inv.items[0], st("stone", 3), "前提：进了快捷栏第 0 格");
    assert_eq!(r.inv.items[0], st("stone", 3));
    assert_eq!(r.state_id, before + 1, "只该收到一格");
    let mut pop = [0; 36];
    pop[0] = 5;
    assert_eq!(r.inv.pop, pop, "收到包时设 5，只有这一格弹");
    s.tick("下一刻");
    assert_eq!(s.c.replica.inventory.inv.pop[0], 4, "每刻减一");

    // 变多了也弹
    s.drop_here(st("stone", 1));
    s.tick("又捡起一个");
    assert_eq!((s.c.replica.inventory.inv.items[0].clone(), s.c.replica.inventory.inv.pop[0]), (st("stone", 4), 5));
    // 变少了不弹
    for _ in 0..5 {
        s.tick("等弹完");
    }
    s.c.game.inv.items[0] = st("stone", 2);
    s.tick("变少的这一刻");
    assert_eq!((s.c.replica.inventory.inv.items[0].clone(), s.c.replica.inventory.inv.pop[0]), (st("stone", 2), 0));
}

// net-inventory / 背包经包同步 / 捡起东西：26.3 `handleContainerSetSlot` 只在 0 号容器的包里设弹跳，开着箱子时不弹
#[test]
fn 开着箱子时捡起不弹() {
    let mut s = Stage::new();
    s.chest(&[]);
    s.drop_here(st("stone", 3));
    s.tick("捡起的这一刻");
    assert_eq!(s.c.replica.inventory.inv.items[0], st("stone", 3), "前提：收到了");
    assert_eq!(s.c.replica.inventory.inv.pop, [0; 36], "不是 0 号容器的包不设弹跳");
}

// net-inventory / 背包经包同步 / 没有变（客户端能看到的一半：内容编号不动；一个包也没发由服务端的测试看）
#[test]
fn 没有变就没有新内容() {
    let mut s = Stage::new();
    s.chest(&[(0, st("stone", 64))]);
    let before = snap(&s.c.replica.inventory);
    for _ in 0..100 {
        s.tick("站着不动");
    }
    assert_eq!(snap(&s.c.replica.inventory), before);
}

// net-inventory / 背包经包同步 / 开着箱子时护甲变了
#[test]
fn 开着箱子时护甲变了() {
    let mut s = Stage::new();
    s.c.game.inv.armor[2] = st("elytra", 1);
    s.chest(&[]);
    assert_eq!(s.c.replica.inventory.inv.armor[2], st("elytra", 1), "前提：副本里穿着");
    s.c.game.inv.armor[2] = None;
    s.tick("胸甲坏掉的这一刻");
    assert_eq!(s.c.replica.inventory.inv.armor[2], None);
    assert_ne!(s.c.replica.inventory.menu.id, 0, "箱子还开着");
}

// net-inventory / 背包经包同步 / 死亡和重生
#[test]
fn 死亡和重生以后是空的() {
    let mut s = Stage::new();
    s.c.game.inv.items[0] = st("stone", 10);
    s.c.game.inv.items[20] = st("dirt", 5);
    // 没有铁甲和盾牌这些物品（`docs/总纲/内容取舍.md`），用别的东西占住格子
    s.c.game.inv.armor = [st("dirt", 1), st("coal", 1), st("elytra", 1), st("torch", 1)];
    s.c.game.inv.offhand = st("torch", 3);
    s.c.game.inv.selected = 3;
    s.tick("死之前");
    let i = &s.c.replica.inventory.inv;
    assert!(i.items[0].is_some() && i.items[20].is_some() && i.armor.iter().all(Option::is_some) && i.offhand.is_some(), "前提：副本里都有");
    assert!(!s.c.game.lv.game_rules.on(sim::gamerules::Rule::KEEP_INVENTORY), "前提：规则 keep_inventory 关着");

    s.c.game.player.hurt(sim::vitals::Cause::Void, 99.0);
    assert!(!s.c.game.player.alive(), "前提：死了");
    s.tick("死的这一刻");
    let empty = |s: &Stage, when: &str| {
        let i = &s.c.replica.inventory.inv;
        assert_eq!((i.items.clone(), i.armor.clone(), i.offhand.clone(), i.carried.clone()), ([const { None }; 36], [const { None }; 4], None, None), "{when}");
    };
    empty(&s, "死了以后");

    s.c.respawn();
    // 找落脚点可能要几帧，这几帧不走刻
    let before = s.c.game.ticks;
    for _ in 0..200 {
        s.c.frame(0.05, &mut s.w, &mut s.fx);
        if s.c.game.ticks > before {
            break;
        }
    }
    assert!(s.c.game.ticks > before && s.c.game.player.alive(), "前提：重生以后走了一刻");
    s.check("重生以后的一刻");
    empty(&s, "重生以后");
    assert_eq!(s.c.replica.inventory.inv.selected, 0, "新身体选中第 0 格");
}

// net-inventory / 背包经包同步 / 写进影子
#[test]
fn 写进影子() {
    let mut s = Stage::new();
    // 先占掉一份，让下面的编号不是第一份
    s.c.game.lv.pack(vec![st("dirt", 1)]);
    let one = s.c.game.lv.pack(vec![st("diamond", 3), None, st("stone", 7)]);
    let two = s.c.game.lv.pack(vec![None, st("coal", 9)]);
    assert!(one > 1 && two != one, "前提：两份内容，编号都不是 1");
    let boxed = |tag| Some(Stack { tag, ..st("shulker_box", 1).unwrap() });
    s.c.game.inv.items[4] = boxed(one);
    s.c.game.inv.items[30] = st("stone", 12);
    s.c.game.inv.armor[2] = st("elytra", 1);
    s.c.game.inv.offhand = st("torch", 3);
    s.c.game.inv.selected = 4;
    s.chest(&[(0, st("stone", 64)), (13, boxed(two)), (26, st("coal", 5))]);
    s.left(SlotRef::Box(26));
    assert_eq!(s.c.game.inv.carried, st("coal", 5), "前提：鼠标上有东西");

    let mut far = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let mut nothing = Flat::default();
    let into = |s: &mut Stage, far: &mut Game, nothing: &mut Flat, when: &str| {
        s.c.replica.inventory.shadow(far, &s.c.replica.items);
        same((&far.inv, &far.menu), (&s.c.game.inv, &s.c.game.menu), when);
        // 界面每帧重算格子：影子的世界里没有这个箱子
        assert!(far.lv.entities.is_empty(), "前提：影子的世界里没有箱子");
        let Game { menu, inv, lv, .. } = far;
        edit(nothing, lv, |e| menu.refresh(e, inv));
        same((&far.inv, &far.menu), (&s.c.game.inv, &s.c.game.menu), &format!("{when}，重算格子以后"));
    };
    into(&mut s, &mut far, &mut nothing, "写进影子");
    for n in [one, two] {
        let k = n as usize - 1;
        assert_eq!(far.lv.packs[k], s.c.game.lv.packs[k], "潜影盒里的东西在同一个编号下");
    }

    // 之后只收变了的，再写一次还是一样
    s.left(SlotRef::Box(1));
    s.click(SlotRef::Box(0), 0, ContainerInput::QuickMove);
    s.tick("搬走以后");
    into(&mut s, &mut far, &mut nothing, "变了几格以后");
    s.close();
    into(&mut s, &mut far, &mut nothing, "关掉以后");
    assert_eq!(far.menu.id, 0);
}

// ---------------- 开着的容器经包同步 ----------------

// net-inventory / 开着的容器经包同步 / 打开箱子
#[test]
fn 打开箱子() {
    let mut s = Stage::new();
    s.c.game.inv.items[0] = st("dirt", 9);
    s.chest(&[(0, st("stone", 64)), (26, st("coal", 5))]);
    let r = &s.c.replica.inventory;
    assert_eq!(r.screens, [Screen::Open], "界面打开一次");
    assert_eq!((r.menu.slots.len(), r.menu.block, r.menu.title.clone()), (63, "chest", Name::default()), "没起名的箱子，标题照方块写");
    assert_eq!((s.got(SlotRef::Box(0)), s.got(SlotRef::Box(26)), s.got(SlotRef::Inv(0))), (st("stone", 64), st("coal", 5), st("dirt", 9)));

    // 起过名的
    s.close();
    let name = Name::new("仓库");
    s.place("chest", &[], name.clone());
    s.open(Menu::Chest(AT, None));
    assert_eq!(s.c.replica.inventory.menu.title, name);
    assert_eq!(s.c.replica.inventory.menu.label, None);
}

// net-inventory / 开着的容器经包同步 / 指令给的标题
#[test]
fn 指令给的标题() {
    use sim::hooks::{Cmd, server::VanillaMenu};
    let mut s = Stage::new();
    let title = sim::text::Text::translatable("sidebar_button.ftbessentials.trash_can", &[]);
    s.c.game.lv.asks.push(Cmd::OpenMenu { menu: VanillaMenu::Generic9x4, title: Some(title) });
    s.tick("打开的这一刻");
    let mut menu = s.c.replica.inventory.menu.clone();
    assert_eq!((menu.menu, menu.title.clone()), (Some(Menu::Chest(::game::menu::HERE, None)), Name::default()), "前提：客户端开着四行的箱子");
    // 界面照收到的容器画
    let mut screen = crate::gui::screen::Screen::try_block(menu.menu.unwrap(), menu.state, &s.c.game.lv, (400.0, 300.0), &Default::default()).expect("有这个界面");
    screen.c.clone_from(&menu);
    let tr = |key: &str, _: &[String]| if key == "sidebar_button.ftbessentials.trash_can" { "垃圾桶".to_string() } else { key.to_string() };
    assert_eq!(screen.given_title(&tr).as_deref(), Some("垃圾桶"));

    // 之后开的普通箱子不带着它
    s.close();
    s.chest(&[]);
    menu = s.c.replica.inventory.menu.clone();
    assert_eq!((menu.label, menu.title), (None, Name::default()));
}

// net-inventory / 开着的容器经包同步 / 熔炉在烧
#[test]
fn 熔炉在烧每一刻相同() {
    let mut s = Stage::new();
    s.place("furnace", &[(0, st("iron_ore", 1)), (1, st("coal", 2))], Name::default());
    s.c.game.open_menu(Menu::Furnace(AT), world::id_of("furnace").unwrap(), &mut s.w);
    let mut arrow = 0;
    for i in 1..=200 {
        // `tick` 里比了数值和每个格子
        s.tick(&format!("烧的第 {i} 刻"));
        if i == 100 {
            let d = s.c.replica.inventory.menu.data;
            assert!(d[0] > 0 && d[1] > 0, "火焰应烧着：{d:?}");
            arrow = d[2];
        }
    }
    assert!(arrow > 0, "箭头应走到一半");
    assert_eq!((s.got(SlotRef::Box(0)), s.got(SlotRef::Box(2))), (None, st("iron_ingot", 1)), "烧好的铁锭在结果格");
}

// net-inventory / 开着的容器经包同步 / 容器没了
#[test]
fn 箱子被挖掉界面关上() {
    let mut s = Stage::new();
    s.chest(&[(0, st("stone", 64))]);
    s.left(SlotRef::Box(0));
    s.c.replica.inventory.screens.clear();
    s.w.0.insert(AT.to_array(), AIR);
    s.c.game.lv.entities.remove(&AT);
    s.tick("箱子没了的这一刻");
    let r = &s.c.replica.inventory;
    assert_eq!((r.menu.id, r.menu.menu), (0, None), "回到自己的物品栏");
    assert_eq!(r.screens, [Screen::Close]);
    assert_eq!((r.inv.carried.clone(), r.inv.items[0].clone()), (None, st("stone", 64)), "鼠标上的回到背包");
}

// net-inventory / 开着的容器经包同步 / 迟到的包
#[test]
fn 迟到的包不理() {
    let mut s = Stage::new();
    s.place("chest", &[], Name::default());
    for _ in 0..3 {
        s.open(Menu::Chest(AT, None));
        if s.c.replica.inventory.menu.id < 3 {
            s.close();
        }
    }
    assert_eq!(s.c.replica.inventory.menu.id, 3, "前提：开着的是 3 号容器");
    s.close();
    let before = snap(&s.c.replica.inventory);
    assert_eq!(before.id, 0, "前提：关掉了");
    let stone = || ItemStack::new(st("stone", 1).unwrap().id, 64);
    s.deliver(ClientboundContainerSetContent { container_id: 3, state_id: 77, items: vec![stone(); 63], carried_item: stone() });
    s.deliver(ClientboundContainerSetSlot { container_id: 3, state_id: 78, slot: 40, item_stack: stone() });
    s.deliver(ClientboundContainerSetData { container_id: 3, id: 0, value: 9 });
    assert_eq!(snap(&s.c.replica.inventory), before, "副本不变");
    // 对照：编号对得上的同一格收下
    s.deliver(ClientboundContainerSetSlot { container_id: 0, state_id: 78, slot: 40, item_stack: stone() });
    assert_eq!(s.got(SlotRef::Inv(4)), st("stone", 64));
}

// net-inventory / 开着的容器经包同步：一串动作里每一刻、每次点击的当场都相同（箱子）
#[test]
fn 箱子里点来点去每一刻相同() {
    let mut s = Stage::new();
    s.c.game.inv.items[0] = st("dirt", 9);
    s.chest(&[(0, st("stone", 64)), (1, st("coal", 5))]);
    s.click(SlotRef::Box(0), 1, ContainerInput::Pickup);
    assert_eq!((s.got(SlotRef::Box(0)), s.c.replica.inventory.inv.carried.clone()), (st("stone", 32), st("stone", 32)), "右键拿一半");
    s.left(SlotRef::Box(5));
    s.click(SlotRef::Box(1), 0, ContainerInput::QuickMove);
    s.click(SlotRef::Box(0), 3, ContainerInput::Swap);
    assert_eq!(s.got(SlotRef::Inv(3)), st("stone", 32), "数字键换到快捷栏第 3 格");
    s.click(SlotRef::Inv(0), 0, ContainerInput::Throw);
    assert_eq!(s.got(SlotRef::Inv(0)), st("dirt", 8), "丢一个");
    s.tick("丢了以后");
    // 拿在手上关掉：回到背包
    s.left(SlotRef::Box(5));
    s.close();
    assert_eq!((s.c.replica.inventory.menu.id, s.c.replica.inventory.inv.carried.clone()), (0, None));

    // 单人的界面直接调 `Game::act` 关掉的，副本下一刻也关上
    s.open(Menu::Chest(AT, None));
    let container_id = s.c.game.menu.id;
    s.c.game.act(Action::ContainerClose { container_id }, &mut s.w);
    s.tick("直接关掉以后的一刻");
    assert_eq!(s.c.replica.inventory.menu.id, 0);
}

// net-inventory / 开着的容器经包同步：工作台合成，每一刻相同
#[test]
fn 工作台合成每一刻相同() {
    let mut s = Stage::new();
    s.c.game.inv.items[0] = st("oak_log", 2);
    s.place("crafting_table", &[], Name::default());
    s.open(Menu::Craft(AT));
    s.left(SlotRef::Inv(0));
    s.left(SlotRef::Craft(8));
    assert_eq!(s.got(SlotRef::Result), st("oak_planks", 4), "结果格有东西");
    s.click(SlotRef::Result, 0, ContainerInput::Pickup);
    assert_eq!(s.c.replica.inventory.inv.carried, st("oak_planks", 4));
    assert_eq!(s.got(SlotRef::Craft(8)), st("oak_log", 1), "用掉一个");
    s.tick("拿走以后");
    // 剩一个在格子里、鼠标上还有：关掉都回到背包
    s.close();
    let have: u32 = s.c.replica.inventory.inv.items.iter().flatten().map(|s| s.count as u32).sum();
    assert_eq!(have, 5, "1 个原木、4 个木板");
}

// net-inventory / 开着的容器经包同步：铁砧改名，每一刻相同
#[test]
fn 铁砧改名每一刻相同() {
    let mut s = Stage::new();
    s.c.game.inv.items[0] = st("diamond_pickaxe", 1);
    s.place("anvil", &[], Name::default());
    s.open(Menu::Anvil(AT));
    s.left(SlotRef::Inv(0));
    s.left(SlotRef::Craft(0));
    assert_eq!(s.got(SlotRef::Result), None, "前提：没改名就没有结果");
    s.act(Action::RenameItem { name: "老伙计".into() });
    let named = Some(Stack { title: Name::new("老伙计"), ..st("diamond_pickaxe", 1).unwrap() });
    assert_eq!(s.got(SlotRef::Result), named, "当场就有改了名的结果");
    s.tick("改名以后");
    s.left(SlotRef::Result);
    assert_eq!((s.c.replica.inventory.inv.carried.clone(), s.got(SlotRef::Craft(0))), (named, None));
}

// net-inventory / 开着的容器经包同步：对不上、越界、读不懂的包不改副本，也不崩
#[test]
fn 坏的包不改副本() {
    let mut s = Stage::new();
    s.c.game.inv.items[0] = st("dirt", 9);
    s.chest(&[(0, st("stone", 64))]);
    let id = s.c.replica.inventory.menu.id;
    let state = world::id_of("chest").unwrap();
    let before = snap(&s.c.replica.inventory);
    let count = s.c.replica.inventory.inv.extra.slots.len();
    assert!(count > 0, "前提：有饰品栏");
    let stone = || ItemStack::new(st("stone", 1).unwrap().id, 1);

    // 打开时带的数据：少一截的、没有这种容器的、不是方块的、格子编号越界的
    let menu = Menu::Chest(AT, None);
    let good = write_menu(&menu, state, &[SlotRef::Box(0), SlotRef::Inv(0)]).expect("箱子应写得出来");
    let mut bad: Vec<(String, Vec<u8>)> = (0..good.len()).map(|n| (format!("只有前 {n} 个字节"), good[..n].to_vec())).collect();
    let mut odd = good.clone();
    odd[0] = 200;
    bad.push(("第 200 种容器".into(), odd));
    bad.push(("没有的方块".into(), write_menu(&menu, world::BlockId::MAX, &[]).unwrap()));
    for r in [SlotRef::Inv(36), SlotRef::Armor(4), SlotRef::Craft(9), SlotRef::Box(MAX_CONTAINER_SLOTS), SlotRef::Extra(count)] {
        bad.push((format!("{r:?}"), write_menu(&menu, state, &[r]).unwrap()));
    }
    for (what, data) in bad {
        s.deliver(ClientboundAdvancedOpenScreen { container_id: id + 1, title: Component::literal(""), data: data.into() });
        assert_eq!(snap(&s.c.replica.inventory), before, "打开的数据：{what}");
    }

    // 编号越界的格子、数值、快捷栏
    for slot in [63, i16::MAX, -1, -999] {
        s.deliver(ClientboundContainerSetSlot { container_id: id, state_id: 999, slot, item_stack: stone() });
        assert_eq!(snap(&s.c.replica.inventory), before, "容器第 {slot} 格");
    }
    for k in [4, i16::MAX, -1] {
        s.deliver(ClientboundContainerSetData { container_id: id, id: k, value: 7 });
        assert_eq!(snap(&s.c.replica.inventory), before, "第 {k} 个数值");
    }
    for slot in [41, 63, 64 + count as i32, -1, i32::MAX, i32::MIN] {
        s.deliver(ClientboundSetPlayerInventory { slot, contents: stone() });
        assert_eq!(snap(&s.c.replica.inventory), before, "背包第 {slot} 格");
    }
    for slot in [9, -1, i32::MAX] {
        s.deliver(ClientboundSetHeldSlot { slot });
        assert_eq!(snap(&s.c.replica.inventory), before, "快捷栏第 {slot} 格");
    }

    // 比自己的格子多的内容：多出来的不要
    let mut items: Vec<ItemStack> = before.slots.iter().map(|s| s.clone().map_or(ItemStack::EMPTY, |s| ItemStack::new(s.id, s.count as i32))).collect();
    items.extend(vec![stone(); 5]);
    s.deliver(ClientboundContainerSetContent { container_id: id, state_id: before.state_id, items, carried_item: ItemStack::EMPTY });
    assert_eq!(snap(&s.c.replica.inventory), before, "多了 5 格的内容");
    s.check("收完坏的包");
    assert!(s.c.local.connection.closed().is_none(), "连接还在");
}

// ---------------- 点击由服务端结算 ----------------

// net-inventory / 点击由服务端结算 / 当场看得到
#[test]
fn 点击当场看得到() {
    let mut s = Stage::new();
    s.chest(&[(7, st("stone", 64))]);
    assert_eq!((s.got(SlotRef::Box(7)), s.c.replica.inventory.inv.carried.clone()), (st("stone", 64), None), "前提：点之前");
    // `act` 不走刻：发出去、`receive`、`sync`，返回时就该是新的
    s.click(SlotRef::Box(7), 0, ContainerInput::Pickup);
    assert_eq!((s.got(SlotRef::Box(7)), s.c.replica.inventory.inv.carried), (None, st("stone", 64)));
    assert_eq!(s.c.game.lv.entities[&AT].items[7], None, "世界里的箱子也空了");
}

// net-inventory / 点击由服务端结算：关界面、换快捷栏格子不等服务端（design.md D3，`Items::sent`）
#[test]
fn 关界面和换快捷栏不等服务端() {
    let mut s = Stage::new();
    s.chest(&[]);
    let r = &mut s.c.replica.inventory;
    let id = r.menu.id;
    r.sent(&Action::SetCarriedItem { slot: 5 });
    assert_eq!(r.inv.selected, 5);
    for slot in [-1, 9, i16::MAX] {
        r.sent(&Action::SetCarriedItem { slot });
        assert_eq!(r.inv.selected, 5, "没有第 {slot} 格");
    }
    r.sent(&Action::ContainerClick { container_id: id, slot_num: 0, button_num: 0, input: ContainerInput::Pickup });
    assert_eq!(r.menu.id, id, "点击不预测");
    r.sent(&Action::ContainerClose { container_id: id });
    assert_eq!((r.menu.id, r.menu.menu), (0, None), "当场就关上");
    assert_eq!(s.c.game.menu.id, id, "前提：服务端还不知道");

    // 真的发出去：服务端照办，两边相同
    let mut s = Stage::new();
    s.chest(&[]);
    s.act(Action::SetCarriedItem { slot: 5 });
    assert_eq!(s.c.game.inv.selected, 5);
    s.close();
    assert_eq!(s.c.game.menu.id, 0);
}
