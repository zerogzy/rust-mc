//! 场景测试：compat-bridge-players（openspec 变更 bridge-players，specs/compat-bridge-players/spec.md）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的是 `rmc_test_players`，和别的 `scenario_compat_bridge*` 不同。
//!
//! 桥只从引擎的 `Game` 知道现在办的是谁的事，所以这里是真的 `game::Game`：甲坐 0 号位，乙后进来，右键、起来、点格子、关界面都走
//! `Game::act`，走刻是没有宿主的 `Game::tick_all`（和专用服务器一样）。打开界面照 `server::action::opened`（[`Party::tick`]）。
//! 不经过网络，"谁的客户端收到"看消息写的收件人。
//!
//! 最后几条是两条线程的（openspec 变更 bridge-threads）：每条线程一局自己的 `Game`，各在一个子进程里跑（[`both`]）。
//!
//! 测试模组说的话的写法见它的 `PlayersMod.java`：玩家对象写成 `p3`、菜单写成 `m2`，同一个对象总是同一个号。

mod common;

use common::{Started, TURN, in_child, said, shared};
use game::access::{EditWorld, Sight, edit};
use game::interact::Event;
use game::menu::{ContainerInput, SlotRef};
use game::{Action, Game, NoHost, PlayerAct, Someone};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::hooks::{But, LevelLoad, LevelUnload, PayloadTarget};
use sim::item::{Slot, Stack};
use sim::mob::PLAYER;
use sim::player::{GameMode, Keys, Player};
use sim::vitals::Effect;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use world::blocks::reg;
use world::log::Capture;
use world::{AIR, BlockId, STONE};

/// 测试模组的 modId。
const MOD: &str = "rmc_test_players";

/// 甲、乙站的地方，隔得远，不互相挤。
const JIA: DVec3 = DVec3::new(0.5, 64.0, 0.5);
const YI: DVec3 = DVec3::new(8.5, 64.0, 0.5);

/// 测试方块放的格子，两个人都够得着的在中间。
const MIDDLE: IVec3 = IVec3::new(4, 64, 3);
const NEAR_JIA: IVec3 = IVec3::new(1, 64, -2);
const NEAR_YI: IVec3 = IVec3::new(7, 64, -2);
const STOOL_JIA: IVec3 = IVec3::new(0, 64, 3);
const STOOL_YI: IVec3 = IVec3::new(8, 64, 3);

// ---------------- 世界和人 ----------------

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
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

fn stack(name: &str, n: u8) -> Slot {
    Some(Stack::named(name, n).unwrap_or_else(|| panic!("注册表里没有物品 {name}")))
}

/// 一局游戏，甲、乙都在场，已经一起走过一刻。建的时候触发世界打开，丢掉时触发世界关闭，一个测试留下的东西不带进下一个。
struct Party {
    g: Game,
    w: Flat,
    yi: u32,
}

impl Party {
    fn new(s: &Started) -> Self {
        s.hooks.clear_payloads();
        let mut g = Game::new(JIA, GameMode::Survival);
        g.lv.set_hooks(s.hooks.clone());
        g.mobs.set_hooks(s.hooks.clone());
        g.player.on_ground = true;
        g.spawned = true;
        g.inv = Default::default();
        g.set_me(Me::new("甲", 1));
        let w = Flat::default();
        g.lv.fire_world::<LevelLoad>(&Sight(&w), |level| LevelLoad { level });
        let mut p = Self { g, w, yi: 0 };
        p.yi = p.join("乙", 2, YI);
        p.tick();
        p
    }

    /// 进来一个人，已经落了脚。
    fn join(&mut self, name: &str, uuid: u128, pos: DVec3) -> u32 {
        let mut s = Someone::new(Me::new(name, uuid), GameMode::Survival);
        s.player = Player::new(pos, GameMode::Survival);
        s.player.on_ground = true;
        s.spawned = true;
        self.g.join(s)
    }

    /// 换到这个人身上做点什么；他得在场。
    #[track_caller]
    fn on<R>(&mut self, id: u32, f: impl FnOnce(&mut Game, &mut Flat) -> R) -> R {
        let Self { g, w, .. } = self;
        g.as_player(id, |g| f(g, w)).unwrap_or_else(|| panic!("{id} 应在场"))
    }

    /// 所有人一起走一刻，再照 `server::action::opened` 打开这一刻里点开的界面。
    fn tick(&mut self) {
        let round = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        for (id, t) in &round.people {
            for e in &t.events {
                let Event::Open(menu) = e else { continue };
                self.on(*id, |g, w| {
                    let p = menu.pos();
                    let state = w.block(p.x, p.y, p.z);
                    if g.menu.id != 0 {
                        g.close_container(w);
                    }
                    g.open_menu(*menu, state, w);
                });
            }
        }
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.tick();
        }
    }

    /// 在 `p` 放上测试模组的方块 `name`。
    fn set(&mut self, p: IVec3, name: &str) {
        let b = reg().parse(&format!("{MOD}:{name}")).unwrap_or_else(|| panic!("注册表里没有方块 {name}"));
        edit(&mut self.w, &mut self.g.lv, |e| e.set(p, b));
        assert_eq!(self.w.block(p.x, p.y, p.z), b, "前提：{p} 应已放上 {name}");
    }

    /// 主手换成 `held`（None 是空手），对着 `p` 的顶面右键一次。
    fn click(&mut self, id: u32, p: IVec3, held: Option<&str>) {
        self.on(id, |g, w| {
            let k = g.inv.selected;
            g.inv.items[k] = held.and_then(|n| stack(n, 1));
            let hit = BlockHit { pos: p, normal: IVec3::Y, point: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
            g.act(Action::UseItemOn { hit }, w);
        });
    }

    /// 点一次，返回模组说的话。
    fn ask(&mut self, id: u32, p: IVec3, held: Option<&str>) -> Vec<String> {
        let log = Capture::start();
        self.click(id, p, held);
        said(&log.lines())
    }

    /// 坐着的人按着、松开潜行键。坐着时按潜行是下来，不算潜行。
    fn sneak(&mut self, id: u32, shift: bool) {
        let keys = Keys { shift, ..Default::default() };
        self.on(id, |g, w| g.act(Action::PlayerInput { keys, aim: None, shift: false, look: None }, w));
    }

    /// 他坐着哪个模组实体。
    fn vehicle(&mut self, id: u32) -> Option<i32> {
        self.on(id, |g, _| g.seat.and_then(|s| s.entity))
    }

    /// 空手右键 `p` 的柜子，过一刻应开着它。返回模组说的菜单和玩家对象，像 `m2 p3`。
    #[track_caller]
    fn open(&mut self, id: u32, p: IVec3) -> String {
        let log = Capture::start();
        self.click(id, p, None);
        self.tick();
        let at = self.on(id, |g, _| g.menu.menu.filter(|_| g.menu.logic().is_some()).map(|m| m.pos()));
        assert_eq!(at, Some(p), "应开着 {p} 的柜子，模组说：{:?}，日志：{:#?}", said(&log.lines()), log.lines());
        let lines = said(&log.lines());
        assert_eq!(lines.len(), 1, "只该造一个菜单：{lines:?}");
        lines[0].strip_prefix("open ").unwrap_or_else(|| panic!("应说打开了：{lines:?}")).to_string()
    }

    fn is_open(&mut self, id: u32) -> bool {
        self.on(id, |g, _| g.menu.menu.is_some())
    }

    fn close(&mut self, id: u32) {
        self.on(id, |g, w| {
            let container_id = g.menu.id;
            g.act(Action::ContainerClose { container_id }, w);
        });
    }

    /// 点他开着的柜子的第 `k` 格。
    fn slot(&mut self, id: u32, k: usize, input: ContainerInput) {
        self.on(id, |g, w| {
            let slot_num = g.menu.slots.iter().position(|&s| s == SlotRef::Box(k)).unwrap_or_else(|| panic!("界面里应有柜子的第 {k} 格")) as i16;
            let container_id = g.menu.id;
            g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input }, w);
        });
    }

    /// 柜子 `p` 的第 `i` 格换成 `s`。
    fn put(&mut self, p: IVec3, i: usize, s: Slot) {
        edit(&mut self.w, &mut self.g.lv, |e| {
            e.entity(p).items[i] = s;
            e.inventory_changed(p);
        });
    }

    /// 柜子 `p` 里的东西。
    fn cabinet(&self, p: IVec3) -> Vec<Stack> {
        self.g.lv.entities.get(&p).unwrap_or_else(|| panic!("{p} 应有方块实体")).items.iter().flatten().copied().collect()
    }

    /// 他物品栏里的东西。
    fn bag(&mut self, id: u32) -> Vec<Stack> {
        self.on(id, |g, _| g.inv.items.iter().flatten().copied().collect())
    }

    /// 取走发往客户端的：给谁，客户端的处理器说了什么。
    fn sent(&mut self) -> Vec<(PayloadTarget, Vec<String>)> {
        let hooks = self.g.lv.hooks.clone();
        let mut out = Vec::new();
        for (kind, to, value) in hooks.take_payloads_to_client() {
            let log = Capture::start();
            hooks.handle_client_payload(kind, &value);
            out.push((to, said(&log.lines())));
        }
        out
    }
}

impl Drop for Party {
    fn drop(&mut self) {
        let Self { g, w, .. } = self;
        g.lv.fire_world::<LevelUnload>(&Sight(&*w), |level| LevelUnload { level });
        g.lv.hooks.clear_payloads();
    }
}

/// 右键 marker 时监听、方块回调说的。
#[derive(Debug, PartialEq)]
struct Clicked {
    /// 监听拿到的玩家对象。
    who: String,
    pos: DVec3,
    held: String,
    riding: bool,
    menu: bool,
    /// 方块回调拿到的玩家对象和手上的东西。
    block: String,
}

/// 右键 [`MIDDLE`] 的 marker。
#[track_caller]
fn mark(p: &mut Party, id: u32, held: &str) -> Clicked {
    let lines = p.ask(id, MIDDLE, Some(held));
    let [listener, block] = &lines[..] else { panic!("监听、方块回调应各说一句：{lines:?}") };
    let v: Vec<&str> = listener.split(' ').collect();
    let &["click", who, x, y, z, held, riding, menu] = &v[..] else { panic!("看不懂：{listener}") };
    let num = |s: &str| s.parse::<f64>().unwrap_or_else(|_| panic!("不是数：{listener}"));
    Clicked {
        who: who.to_string(),
        pos: DVec3::new(num(x), num(y), num(z)),
        held: held.to_string(),
        riding: riding == "riding=true",
        menu: menu == "menu=true",
        block: block.strip_prefix("block ").unwrap_or_else(|| panic!("看不懂：{block}")).to_string(),
    }
}

/// 没坐着、没开着菜单的人在 `pos` 手拿 `held` 点一下应看到的。
fn plain(who: &str, pos: DVec3, held: &str) -> Clicked {
    let held = format!("minecraft:{held}");
    Clicked { who: who.to_string(), pos, block: format!("{who} {held}"), held, riding: false, menu: false }
}

// ---------------- 各是各的玩家对象 ----------------

// compat-bridge-players / 各是各的玩家对象 / 两个人各点一次
#[test]
fn everyone_keeps_their_own_player_object() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "marker");
    let first = [mark(&mut p, PLAYER, "stick"), mark(&mut p, yi, "bowl")];
    let (a, b) = (first[0].who.clone(), first[1].who.clone());
    assert_ne!(a, b, "两个人不是同一个对象");
    let want = [plain(&a, JIA, "stick"), plain(&b, YI, "bowl")];
    assert_eq!(first, want, "位置、手上的东西各是各的");
    assert_eq!([mark(&mut p, PLAYER, "stick"), mark(&mut p, yi, "bowl")], want, "再各点一次，还是原来的对象");
    // 走过几刻也不换
    p.ticks(3);
    assert_eq!([mark(&mut p, yi, "bowl"), mark(&mut p, PLAYER, "stick")], [plain(&b, YI, "bowl"), plain(&a, JIA, "stick")]);
}

// compat-bridge-players / 各是各的玩家对象（没有单独的场景，需求里写着"网络包拿到的 SHALL 是谁的对象，读到的位置、手上的东西是他的"）
#[test]
fn a_payload_handler_gets_the_sender() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "marker");
    let (a, b) = (mark(&mut p, PLAYER, "stick").who, mark(&mut p, yi, "bowl").who);
    let kind = s.hooks.payload_types().iter().position(|t| t.name.to_string() == "rmc_test_players:poke").expect("消息表里应有 poke");
    // 从字节解出来，像联机时收到的
    let poke = (s.hooks.payload_types()[kind].decode)(&[5]).unwrap_or_else(|e| panic!("poke 解不开：{e}"));
    for (id, name, want) in [(yi, "乙", format!("poke {b} 5 8.5 minecraft:bowl")), (PLAYER, "甲", format!("poke {a} 5 0.5 minecraft:stick"))] {
        let log = Capture::start();
        p.on(id, |g, w| g.payload(kind, &poke, name, w));
        assert_eq!(said(&log.lines()), [want]);
        assert_eq!(p.sent(), [(PayloadTarget::Player(name.into()), vec!["note 6".to_string()])], "回的给发来的 {name}");
    }
}

// compat-bridge-players / 各是各的玩家对象 / 走了再来
//
// 乙走的时候坐着、开着柜子，都没来得及收拾（服务器的 `leave` 会先关界面，这里直接走）。
#[test]
fn a_newcomer_with_the_same_id_is_someone_else() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "marker");
    let (a, b) = (mark(&mut p, PLAYER, "stick").who, mark(&mut p, yi, "stick").who);
    p.set(STOOL_YI, "stool");
    p.set(NEAR_YI, "cabinet");
    p.click(yi, STOOL_YI, None);
    p.tick();
    p.open(yi, NEAR_YI);
    let busy = mark(&mut p, yi, "stick");
    assert_eq!((busy.who.as_str(), busy.riding, busy.menu), (b.as_str(), true, true), "前提：乙坐着、开着柜子");

    p.g.leave(yi).expect("乙应在场");
    let bing = p.join("丙", 3, YI);
    assert_eq!(bing, yi, "前提：丙用了乙的编号");
    let c = mark(&mut p, bing, "bowl");
    assert!(c.who != a && c.who != b, "丙是新的对象，拿到的是 {}，甲 {a}、乙 {b}", c.who);
    assert_eq!(c, plain(&c.who, YI, "bowl"), "丙没坐着、没开着菜单，位置是自己的");
    assert_eq!((p.vehicle(bing), p.is_open(bing)), (None, false));
    p.ticks(3);
    assert_eq!(mark(&mut p, bing, "bowl"), plain(&c.who, YI, "bowl"), "过几刻也是");
    assert_eq!(mark(&mut p, PLAYER, "stick"), plain(&a, JIA, "stick"), "甲没变");
    assert_eq!(p.ask(PLAYER, STOOL_YI, Some("stick")), ["seats=0 passengers=0"], "乙坐的椅子空了，没有留下实体");
}

// compat-bridge-players / 各是各的玩家对象（没有单独的场景，需求里写着"人离开以后他的对象 SHALL 不再用"：发给旧对象的不给后来的人）
#[test]
fn nothing_goes_to_someone_who_left() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "bell");
    assert_eq!(p.ask(yi, MIDDLE, Some("stick")).len(), 1, "前提：记下了乙");
    p.g.leave(yi).expect("乙应在场");
    let bing = p.join("丙", 3, YI);
    assert_eq!(bing, yi, "前提：丙用了乙的编号");
    p.tick();
    for id in [PLAYER, bing] {
        p.click(id, MIDDLE, Some("bowl"));
        let sent = p.sent();
        assert!(sent.is_empty(), "{id} 点的，乙走了就不发：{sent:?}");
    }
}

// ---------------- 各坐各的 ----------------

/// 甲、乙各坐一把，过 5 刻，`up` 起来，再过 2 刻。
fn two_stools(p: &mut Party, up: u32, other: u32) {
    let stool = |id| if id == PLAYER { STOOL_JIA } else { STOOL_YI };
    p.set(STOOL_JIA, "stool");
    p.set(STOOL_YI, "stool");
    p.click(PLAYER, STOOL_JIA, None);
    p.click(p.yi, STOOL_YI, None);
    p.ticks(5);
    let (his, others) = (p.vehicle(up), p.vehicle(other));
    assert!(his.is_some() && others.is_some() && his != others, "过 5 刻都还坐着，各坐各的：{his:?}、{others:?}");

    p.sneak(up, true);
    p.tick();
    p.sneak(up, false);
    assert_eq!((p.vehicle(up), p.vehicle(other)), (None, others), "起来的只有一个");
    p.ticks(2);
    assert_eq!((p.vehicle(up), p.vehicle(other)), (None, others), "另一个还坐着原来的");
    assert_eq!(p.ask(up, stool(up), Some("stick")), ["seats=0 passengers=0"], "起来的那把，实体没了");
    assert_eq!(p.ask(up, stool(other), Some("stick")), ["seats=1 passengers=1"], "另一把的实体还在，坐着一个人");
}

// compat-bridge-players / 各坐各的 / 两把椅子
#[test]
fn getting_up_leaves_the_other_one_seated() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    two_stools(&mut p, PLAYER, yi);
}

// compat-bridge-players / 各坐各的 / 两把椅子（后进来的那个起来）
#[test]
fn the_second_player_getting_up_leaves_the_first_seated() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    two_stools(&mut p, yi, PLAYER);
}

// ---------------- 各开各的菜单 ----------------

/// `first` 开着 `at.0` 的柜子，`second` 开着 `at.1` 的（可以是同一个），`first` 关上他的；`second` 的那个里有 7 根木棍。
fn close_one(p: &mut Party, (first, second): (u32, u32), at: (IVec3, IVec3)) {
    p.put(at.1, 0, stack("stick", 7));
    let mine = p.open(first, at.0);
    let theirs = p.open(second, at.1);
    let word = |s: &str, k: usize| s.split(' ').nth(k).unwrap_or_else(|| panic!("看不懂：{s}")).to_string();
    assert!(word(&mine, 0) != word(&theirs, 0) && word(&mine, 1) != word(&theirs, 1), "各有各的菜单和玩家对象：{mine}、{theirs}");

    let log = Capture::start();
    p.close(first);
    p.ticks(3);
    assert_eq!(said(&log.lines()), [format!("removed {mine}")], "关上的收到一次，给的是他自己；另一个没收到");
    assert_eq!((p.is_open(first), p.is_open(second)), (false, true));

    let others = if at.0 == at.1 { Vec::new() } else { p.cabinet(at.0) };
    p.slot(second, 0, ContainerInput::QuickMove);
    assert_eq!((p.cabinet(at.1), p.bag(second)), (vec![], vec![stack("stick", 7).unwrap()]), "Shift 点击照常搬到自己身上");
    assert!(p.bag(first).is_empty(), "没有搬到关上的人身上");
    if at.0 != at.1 {
        assert_eq!(p.cabinet(at.0), others, "关上的那个柜子没动");
    }

    p.close(second);
    p.tick();
    assert_eq!(said(&log.lines()), [format!("removed {mine}"), format!("removed {theirs}")], "另一个关上时也收到一次");
}

// compat-bridge-players / 各开各的菜单 / 两个人开着两个柜子
#[test]
fn closing_one_cabinet_leaves_the_other_menu_alone() {
    let (s, _g) = shared(MOD);
    // 后打开的、先打开的先关，各来一遍
    for turn in [false, true] {
        let mut p = Party::new(s);
        let yi = p.yi;
        p.set(NEAR_JIA, "cabinet");
        p.set(NEAR_YI, "cabinet");
        let (who, at) = if turn { ((yi, PLAYER), (NEAR_YI, NEAR_JIA)) } else { ((PLAYER, yi), (NEAR_JIA, NEAR_YI)) };
        p.put(at.0, 0, stack("cobblestone", 5));
        close_one(&mut p, who, at);
    }
}

// compat-bridge-players / 各开各的菜单（没有单独的场景：两个人开着同一个柜子，先关的那个不影响另一个）
#[test]
fn two_people_share_one_cabinet() {
    let (s, _g) = shared(MOD);
    for turn in [false, true] {
        let mut p = Party::new(s);
        let yi = p.yi;
        p.set(MIDDLE, "cabinet");
        close_one(&mut p, if turn { (yi, PLAYER) } else { (PLAYER, yi) }, (MIDDLE, MIDDLE));
    }
}

// compat-bridge-players / 各开各的菜单（没有单独的场景，需求里写着"每格的规则用他自己的那个菜单"）
#[test]
fn slot_rules_come_from_ones_own_menu() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(NEAR_JIA, "cabinet");
    // 只收小麦
    p.set(NEAR_YI, "pantry");
    p.open(PLAYER, NEAR_JIA);
    p.open(yi, NEAR_YI);
    let mut place = |id: u32, name: &str| {
        p.on(id, |g, _| g.inv.carried = stack(name, 4));
        p.slot(id, 0, ContainerInput::Pickup);
        p.on(id, |g, _| g.inv.carried.take())
    };
    assert_eq!(place(PLAYER, "cobblestone"), None, "甲的柜子什么都收，后开的是乙的");
    assert_eq!(place(yi, "cobblestone"), stack("cobblestone", 4), "乙的只收小麦");
    assert_eq!(place(yi, "wheat"), None, "小麦放得进");
    assert_eq!((p.cabinet(NEAR_JIA), p.cabinet(NEAR_YI)), (vec![stack("cobblestone", 4).unwrap()], vec![stack("wheat", 4).unwrap()]));
}

// compat-bridge-players / 各开各的菜单（没有单独的场景，需求里写着"stillValid 用他自己的那个菜单"）
#[test]
fn still_valid_asks_ones_own_menu() {
    let (s, _g) = shared(MOD);
    for turn in [false, true] {
        let mut p = Party::new(s);
        let yi = p.yi;
        p.set(NEAR_JIA, "cabinet");
        p.set(NEAR_YI, "cabinet");
        let menus = [p.open(PLAYER, NEAR_JIA), p.open(yi, NEAR_YI)];
        p.ticks(2);
        assert_eq!((p.is_open(PLAYER), p.is_open(yi)), (true, true), "前提：都开得住");
        let log = Capture::start();
        // 第 8 格放着剪刀的，它的菜单说开不住了
        p.put(if turn { NEAR_YI } else { NEAR_JIA }, 8, stack("shears", 1));
        p.ticks(2);
        assert_eq!((p.is_open(PLAYER), p.is_open(yi)), (turn, !turn), "只关开不住的那个");
        assert_eq!(said(&log.lines()), [format!("removed {}", menus[turn as usize])]);
    }
}

// ---------------- 世界的一刻只走一次 ----------------

/// 计数归零，走 3 刻，看计数。`id` 去点。
fn three_ticks(p: &mut Party, id: u32) -> Vec<String> {
    p.click(id, MIDDLE, Some("bowl"));
    p.ticks(3);
    p.ask(id, MIDDLE, Some("diamond"))
}

// compat-bridge-players / 世界的一刻只走一次 / 两个人过三刻
#[test]
fn the_world_ticks_once_and_everyone_ticks() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "marker");
    // 甲先见到，号小，排在前面
    let (a, b) = (mark(&mut p, PLAYER, "stick").who, mark(&mut p, yi, "stick").who);
    p.set(MIDDLE, "meter");
    assert_eq!(p.ask(PLAYER, MIDDLE, Some("stick")), ["probe true"], "前提：场上有一个走桥的实体");
    let mut got = three_ticks(&mut p, PLAYER);
    let mut want = vec!["server 3 3 level 3 3 probe 3".to_string(), format!("player {a} 3 3"), format!("player {b} 3 3")];
    got[1..].sort();
    want[1..].sort();
    assert_eq!(got, want, "Pre、Post 各几次");
}

// compat-bridge-players / 世界的一刻只走一次（没有单独的场景：头一个人走了，剩下的两个人在场，也还是一刻一次）
#[test]
fn the_world_still_ticks_once_after_the_first_player_leaves() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    let bing = p.join("丙", 3, DVec3::new(4.5, 64.0, 7.5));
    p.set(MIDDLE, "marker");
    let (b, c) = (mark(&mut p, yi, "stick").who, mark(&mut p, bing, "stick").who);
    p.set(MIDDLE, "meter");
    assert_eq!(p.ask(PLAYER, MIDDLE, Some("stick")), ["probe true"], "前提：场上有一个走桥的实体");
    p.tick();
    p.g.leave(PLAYER).expect("甲应在场");
    let mut got = three_ticks(&mut p, bing);
    let mut want = vec!["server 3 3 level 3 3 probe 3".to_string(), format!("player {b} 3 3"), format!("player {c} 3 3")];
    got[1..].sort();
    want[1..].sort();
    assert_eq!(got, want, "Pre、Post 各几次");
}

// ---------------- 发给指定的玩家 ----------------

fn to(name: &str) -> PayloadTarget {
    PayloadTarget::Player(name.into())
}

fn note(n: i32) -> Vec<String> {
    vec![format!("note {n}")]
}

// compat-bridge-players / 发给指定的玩家 / 处理甲时发给乙
#[test]
fn a_payload_goes_to_the_given_player() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "bell");
    p.click(yi, MIDDLE, Some("stick"));
    p.click(PLAYER, MIDDLE, Some("bowl"));
    assert_eq!(p.sent(), [(to("乙"), note(1))], "处理甲时发给乙，只有乙收到");
    p.click(yi, MIDDLE, Some("bowl"));
    assert_eq!(p.sent(), [(to("乙"), note(1))], "处理乙自己时也是乙");
    // 反过来，过一刻再发
    p.click(PLAYER, MIDDLE, Some("stick"));
    p.tick();
    p.click(yi, MIDDLE, Some("bowl"));
    assert_eq!(p.sent(), [(to("甲"), note(1))], "处理乙时发给甲，只有甲收到");
}

// compat-bridge-players / 别的线程发给指定的玩家 / 办着乙的事时发给甲
#[test]
fn a_mod_thread_sends_to_the_given_player() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "bell");
    p.click(PLAYER, MIDDLE, Some("stick"));
    p.click(yi, MIDDLE, Some("bucket"));
    assert_eq!(p.sent(), [(to("甲"), note(4))], "办着乙的事，只有甲收到");
    // 反过来
    p.click(yi, MIDDLE, Some("stick"));
    p.click(PLAYER, MIDDLE, Some("bucket"));
    assert_eq!(p.sent(), [(to("乙"), note(4))], "办着甲的事，只有乙收到");
}

// ---------------- 改不在处理的玩家 ----------------

/// 身上有没有速度效果。
fn speedy(p: &Party, id: u32) -> bool {
    p.g.body_of(id).expect("应在场").vitals.effects.iter().any(|e| e.0 == Effect::Speed)
}

// compat-bridge-players / 改不在处理的玩家 / 延后给两个人加效果
#[test]
fn a_delayed_effect_reaches_both_players() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "marker");
    let (a, b) = (mark(&mut p, PLAYER, "stick").who, mark(&mut p, yi, "stick").who);
    p.set(MIDDLE, "bell");
    p.click(PLAYER, MIDDLE, Some("cod"));
    p.click(yi, MIDDLE, Some("cod"));
    let log = Capture::start();
    p.ticks(4);
    assert!(said(&log.lines()).is_empty() && !speedy(&p, PLAYER) && !speedy(&p, yi), "还没到时候");
    p.ticks(2);
    assert_eq!(said(&log.lines()), [format!("later {a} true"), format!("later {b} true")]);
    assert_eq!((speedy(&p, PLAYER), speedy(&p, yi)), (true, true), "第 6 刻两个人身上都有");
}

// compat-bridge-players / 改不在处理的玩家 / 处理甲时读乙
#[test]
fn reading_someone_else() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "marker");
    let b = mark(&mut p, yi, "stick").who;
    p.set(MIDDLE, "bell");
    p.click(yi, MIDDLE, Some("stick"));
    // 记下以后手上才换成碗
    p.on(yi, |g, _| {
        let k = g.inv.selected;
        g.inv.items[k] = stack("bowl", 1);
    });
    assert_eq!(p.ask(PLAYER, MIDDLE, Some("salmon")), [format!("read {b} 8.5 64.0 0.5 minecraft:bowl health=20.0 speed=false")]);
}

// compat-bridge-players / 改不在处理的玩家（没有单独的场景，需求里写着"伤害、给物品"、"已经离开的旧对象照原来的规矩不作用"）
#[test]
fn changing_someone_else() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "marker");
    let b = mark(&mut p, yi, "stick").who;
    p.set(MIDDLE, "bell");
    p.click(yi, MIDDLE, Some("stick"));
    let before = p.bag(PLAYER);
    assert_eq!(p.ask(PLAYER, MIDDLE, Some("shears")), ["change true true true"]);
    p.tick();
    let body = |p: &Party, id: u32| p.g.body_of(id).expect("应在场").vitals.clone();
    let (jia, him) = (body(&p, PLAYER), body(&p, yi));
    assert_eq!((him.health, speedy(&p, yi)), (17.0, true), "乙扣了血、加了效果");
    assert!(him.frozen > 0, "乙冻着，{}", him.frozen);
    assert!(p.bag(yi).iter().any(|s| s.name() == "bowl" && s.count == 2), "碗给了乙：{:?}", p.bag(yi));
    assert_eq!((jia.health, jia.frozen, speedy(&p, PLAYER)), (20.0, 0, false), "甲什么都没变");
    assert!(before.is_empty() && p.bag(PLAYER).iter().all(|s| s.name() == "shears"), "碗没给甲：{:?}", p.bag(PLAYER));
    assert_eq!(p.ask(PLAYER, MIDDLE, Some("salmon")), [format!("read {b} 8.5 64.0 0.5 minecraft:stick health=17.0 speed=true")], "读得到改过的");

    // 乙走了、丙用了他的编号：旧对象改不动丙
    p.g.leave(yi).expect("乙应在场");
    let bing = p.join("丙", 3, YI);
    assert_eq!(bing, yi, "前提：丙用了乙的编号");
    p.tick();
    assert_eq!(p.ask(PLAYER, MIDDLE, Some("shears")), ["change false false false"]);
    p.tick();
    let bing_now = body(&p, bing);
    assert_eq!((bing_now.health, bing_now.frozen, speedy(&p, bing)), (20.0, 0, false), "丙什么都没变");
}

// ---------------- 客户端先做一遍 ----------------

/// 甲做一次 `f`，模组说的话排好序；`client` = 当成客户端的预测。
fn sided(p: &mut Party, client: bool, f: impl FnOnce(&mut Party)) -> Vec<String> {
    let _side = client.then(jvmbridge::predicting);
    let log = Capture::start();
    f(p);
    let mut said = said(&log.lines());
    said.sort();
    said
}

// compat-bridge-players / 客户端先做一遍时说自己是客户端 / 每个回调都知道是哪一边
#[test]
fn a_prediction_is_the_client_side() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let floor = MIDDLE - IVec3::Y;
    let wand = |p: &mut Party| {
        p.on(PLAYER, |g, w| {
            let k = g.inv.selected;
            g.inv.items[k] = stack("rmc_test_players:wand", 1);
            g.act(Action::UseItem, w);
        });
    };
    // 预测里说的是客户端，结束以后又是服务端
    for client in [true, false, true, false] {
        let on = |what: &str| format!("{what} {}", if client { "client" } else { "server" });
        // 放下：onPlace 和放下的事件原版只在服务端有
        let placed = sided(&mut p, client, |p| p.click(PLAYER, floor, Some("rmc_test_players:side")));
        let mut want = vec![on("placedBy"), on("placement")];
        if !client {
            want.extend(["event place".to_string(), on("onPlace")]);
        }
        want.sort();
        assert_eq!(placed, want, "放下，client={client}");

        assert_eq!(sided(&mut p, client, |p| p.click(PLAYER, MIDDLE, None)), [on("click"), on("use")], "右键方块");
        assert_eq!(sided(&mut p, client, |p| p.click(PLAYER, floor, Some("rmc_test_players:wand"))), [on("wandOn")], "拿物品右键方块");
        assert_eq!(sided(&mut p, client, wand), [on("event use"), on("wand")], "对空右键");

        let removed = sided(&mut p, client, |p| edit(&mut p.w, &mut p.g.lv, |e| e.set(MIDDLE, AIR)));
        assert_eq!(removed, if client { vec![] } else { vec![on("removed")] }, "拿掉");
    }
}

// compat-bridge-players / 客户端先做一遍时说自己是客户端 / 预测里不动服务端的东西
#[test]
fn a_prediction_leaves_the_server_alone() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    p.set(MIDDLE, "side");
    let click = |p: &mut Party| p.click(PLAYER, MIDDLE, Some("stick"));
    assert_eq!(sided(&mut p, true, click), ["add=false ride=false", "click client"]);
    // 坐下要到下一刻才算
    p.tick();
    assert_eq!((p.sent(), p.vehicle(PLAYER)), (vec![], None), "没有发包，没有坐下");
    assert_eq!(sided(&mut p, false, click), ["add=true ride=true", "click server"], "服务端照做");
    p.tick();
    assert_eq!(p.sent().into_iter().map(|s| s.1).collect::<Vec<_>>(), [note(9)]);
    assert!(p.vehicle(PLAYER).is_some(), "服务端那一遍坐下了");
}

// compat-bridge-players / 客户端先做一遍时说自己是客户端（没有单独的场景，需求里写着"原版只在服务端调的不调"：邻居变了、计划刻、
// 随机刻、挖掉的事件、掉落的事件）
#[test]
fn a_prediction_skips_what_only_the_server_does() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    for client in [true, false] {
        let want = |what: &[&str]| if client { Vec::new() } else { what.iter().map(|s| s.to_string()).collect::<Vec<_>>() };
        p.set(MIDDLE, "hush");
        let id = p.w.block(MIDDLE.x, MIDDLE.y, MIDDLE.z);

        let mut near = sided(&mut p, client, |p| edit(&mut p.w, &mut p.g.lv, |e| e.set(MIDDLE + IVec3::X, STONE)));
        near.dedup();
        assert_eq!(near, want(&["neighbor"]), "旁边放石头，client={client}");
        edit(&mut p.w, &mut p.g.lv, |e| e.set(MIDDLE + IVec3::X, AIR));

        assert_eq!(sided(&mut p, client, |p| edit(&mut p.w, &mut p.g.lv, |e| e.random_tick(MIDDLE, id))), want(&["random"]), "随机刻");

        // 排是服务端排的，只看到点时说不说
        p.click(PLAYER, MIDDLE, Some("stick"));
        assert_eq!(sided(&mut p, client, |p| p.ticks(3)), want(&["tick"]), "计划刻");

        // 硬度是 0，一下就碎；碎了就松开，不然下一轮放上的接着挖
        let act = |p: &mut Party, action| {
            p.on(PLAYER, |g, w| g.act(Action::PlayerAction { action, pos: MIDDLE, direction: IVec3::Y }, w));
        };
        let dug = sided(&mut p, client, |p| act(p, PlayerAct::StartDestroyBlock));
        act(&mut p, PlayerAct::AbortDestroyBlock);
        assert_eq!(p.w.block(MIDDLE.x, MIDDLE.y, MIDDLE.z), AIR, "前提：挖掉了");
        assert_eq!(dug, want(&["event break", "event drops"]), "挖掉");
    }
}

// compat-bridge-players / 客户端先做一遍时说自己是客户端 / 预测里不动服务端的东西（下来、开菜单）
#[test]
fn a_prediction_neither_stands_up_nor_opens_a_menu() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    p.set(STOOL_JIA, "stool");
    p.click(PLAYER, STOOL_JIA, None);
    p.ticks(2);
    assert!(p.vehicle(PLAYER).is_some(), "前提：坐着");
    p.set(MIDDLE, "hush");
    let off = |p: &mut Party| p.click(PLAYER, MIDDLE, None);
    assert_eq!(sided(&mut p, true, off), ["off riding=true"], "预测里还坐着");
    p.ticks(2);
    assert!(p.vehicle(PLAYER).is_some(), "服务端那一份没动");
    assert_eq!(sided(&mut p, false, off), ["off riding=false"], "服务端照做");

    p.set(MIDDLE, "cabinet");
    let open = |p: &mut Party| p.click(PLAYER, MIDDLE, None);
    assert_eq!(sided(&mut p, true, open), Vec::<String>::new(), "预测里没有造菜单");
    let opened = sided(&mut p, false, open);
    assert!(matches!(&opened[..], [one] if one.starts_with("open m")), "服务端造了一个：{opened:?}");
}

// 同上。预测里没有方块实体，柜子走不到 openMenu；这个菜单不靠方块实体，看的是有没有叫模组造菜单
#[test]
fn a_prediction_never_asks_for_a_menu() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    p.set(MIDDLE, "hush");
    let open = |p: &mut Party| p.click(PLAYER, MIDDLE, Some("bowl"));
    assert_eq!(sided(&mut p, true, open), ["menu false"], "预测里不造");
    assert_eq!(sided(&mut p, false, open), ["made", "menu false"], "服务端叫它造了");
}

// compat-bridge-players / 发给指定的玩家（没有单独的场景，需求里写着"sendToPlayersNear 的除外、sendToPlayersTrackingEntity 的不发给自己
// 也按给的那个对象"；「各是各的玩家对象」里写着"读别人的对象得到的 SHALL 是别人的位置（最多晚一刻）"）
//
// 模组记下对象时没读过他的位置，所以中心对了就是真的问到了别人现在在哪。
#[test]
fn the_excluded_player_is_the_given_one() {
    let (s, _g) = shared(MOD);
    let mut p = Party::new(s);
    let yi = p.yi;
    p.set(MIDDLE, "bell");
    // 换到的地方离原来的、离另一个人都远
    let (yi_to, jia_to) = (DVec3::new(12.5, 64.0, 9.5), DVec3::new(-5.5, 64.0, 9.5));
    for (him, name, pos, new_pos, other) in [(yi, "乙", YI, yi_to, PLAYER), (PLAYER, "甲", JIA, jia_to, yi)] {
        p.click(him, MIDDLE, Some("stick"));
        let but = Some(But::Player(name.to_string()));
        p.click(other, MIDDLE, Some("diamond"));
        let near = PayloadTarget::Around { at: MIDDLE.as_dvec3(), radius: Some(32.0), but: but.clone() };
        assert_eq!(p.sent(), [(near, note(2))], "附近的，除了 {name}");
        let tracking =|p: &mut Party, pos: DVec3| {
            p.click(other, MIDDLE, Some("gold_ingot"));
            let sent = p.sent();
            let [(PayloadTarget::Around { at, radius: None, but: got }, what)] = &sent[..] else { panic!("应发给看得到 {name} 的人：{sent:?}") };
            assert_eq!((got, what), (&but, &note(3)), "看得到 {name} 的，除了他自己");
            assert!(at.distance(pos) < 1e-6, "应以 {name} 站的 {pos} 为准，在 {at}");
        };
        tracking(&mut p, pos);
        // 他换个地方，过两刻：跟着换。模组还拿着原来那个对象
        p.on(him, |g, _| g.teleport(new_pos.x, Some(new_pos.y), new_pos.z));
        p.ticks(2);
        let now = p.g.body_of(him).expect("应在场").pos;
        assert!(now.distance(new_pos) < 1e-6, "前提：{name} 应在 {new_pos}，在 {now}");
        tracking(&mut p, new_pos);
    }
}

// ---------------- 两条线程 ----------------

/// 两条线程的一条测试最多跑多久。比子进程的上限（`common::in_child`）短，互相等住时先由这里说清楚。
const LIMIT: Duration = Duration::from_secs(60);

/// 一条线程手里的，用来和另一条碰头。
struct Peer {
    tx: Sender<()>,
    rx: Receiver<()>,
}

impl Peer {
    /// 两条都走到这里才往下走。另一条 panic 了就不会来，这边马上跟着失败。
    #[track_caller]
    fn meet(&self, what: &str) {
        let _ = self.tx.send(());
        self.rx.recv_timeout(LIMIT).unwrap_or_else(|e| panic!("另一条线程没有走到「{what}」：{e}"));
    }
}

/// 各在一条线程上跑，都做完才返回；有一条 panic 就失败，到时候没做完（互相等住了）也失败。
///
/// 等住的线程结束不了，还会拿着进 Java 的锁，所以只在 [`in_child`] 里用：子进程退出，它们跟着没。
fn both<R: Send + 'static>(one: impl FnOnce(&Peer) -> R + Send + 'static, two: impl FnOnce(&Peer) -> R + Send + 'static) -> [R; 2] {
    let ((one_tx, two_rx), (two_tx, one_rx)) = (channel(), channel());
    let one = std::thread::spawn(move || one(&Peer { tx: one_tx, rx: one_rx }));
    let two = std::thread::spawn(move || two(&Peer { tx: two_tx, rx: two_rx }));
    let end = Instant::now() + LIMIT;
    while !(one.is_finished() && two.is_finished()) {
        assert!(Instant::now() < end, "{LIMIT:?} 还没做完，是不是互相等住了：第一条做完 {}，第二条做完 {}", one.is_finished(), two.is_finished());
        std::thread::sleep(Duration::from_millis(5));
    }
    [one.join(), two.join()].map(|r| r.unwrap_or_else(|e| std::panic::resume_unwind(e)))
}

/// 每条线程至少点几次。
const CLICKS: u32 = 500;
/// 两条线程至少轮换几次，才算真的同时在点。
const SWITCHES: u32 = 100;

/// 两条线程共用的：上一次点的是谁，换了几次人。
#[derive(Default)]
struct Turns {
    last: AtomicU32,
    switches: AtomicU32,
}

impl Turns {
    /// `id` 反复点 `at`，直到自己点够了、两边也轮换够了。返回点了几次。
    fn click(&self, p: &mut Party, id: u32, at: IVec3, held: &str) -> usize {
        let end = Instant::now() + LIMIT / 2;
        let mut n = 0;
        while n < CLICKS || self.switches.load(Ordering::Relaxed) < SWITCHES {
            assert!(Instant::now() < end, "{id} 点了 {n} 次，两条线程只轮换了 {} 次，没有真的同时在点", self.switches.load(Ordering::Relaxed));
            p.click(id, at, Some(held));
            n += 1;
            if self.last.swap(id, Ordering::Relaxed) == id {
                // 锁不保证先来先得：连着两次都是自己，就让一让
                std::thread::sleep(Duration::from_micros(100));
            } else {
                self.switches.fetch_add(1, Ordering::Relaxed);
            }
        }
        n as usize
    }
}

// compat-bridge-players / 两条线程各办各的 / 同时处理两个人
//
// 点 lens 时，监听和方块回调各在开头、磨蹭一下以后看一次是谁、开着哪个菜单、手里是什么。方块回调中间还换了一格方块，
// 引出 echo 的 onPlace：同一条线程在回调里又进了一次 Java，出来以后外面那次也不能被插队。
#[test]
fn two_threads_each_see_their_own_player() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    in_child("two_threads_each_see_their_own_player", |_| {
        let (s, _g) = shared(MOD);
        let log = Capture::start();
        let turns = Arc::new(Turns::default());
        let theirs = turns.clone();
        // 后开的世界会清掉先开的那边的菜单，所以两边都开好了再开柜子；柜子一个一个开，才分得清话是谁的
        let done = both(
            move |peer| {
                let mut p = Party::new(s);
                peer.meet("甲的世界开了");
                peer.meet("乙的世界开了");
                p.set(STOOL_JIA, "lens");
                p.set(NEAR_JIA, "cabinet");
                let seen = p.open(PLAYER, NEAR_JIA);
                peer.meet("甲开了柜子");
                peer.meet("乙开了柜子");
                let n = turns.click(&mut p, PLAYER, STOOL_JIA, "stick");
                peer.meet("都点完了");
                (seen, n)
            },
            move |peer| {
                peer.meet("甲的世界开了");
                let mut p = Party::new(s);
                peer.meet("乙的世界开了");
                peer.meet("甲开了柜子");
                let yi = p.yi;
                p.set(STOOL_YI, "lens");
                p.set(NEAR_YI, "cabinet");
                let seen = p.open(yi, NEAR_YI);
                peer.meet("乙开了柜子");
                let n = theirs.click(&mut p, yi, STOOL_YI, "bowl");
                peer.meet("都点完了");
                (seen, n)
            },
        );
        let lines = said(&log.lines());
        let mut people = Vec::new();
        for ((seen, n), x, held) in done.iter().zip([(STOOL_JIA.x, "stick"), (STOOL_YI.x, "bowl")]).map(|(d, (x, held))| (d, x, held)) {
            let (menu, who) = seen.split_once(' ').unwrap_or_else(|| panic!("看不懂：{seen}"));
            people.push((menu, who));
            let look = format!("{who} {menu} minecraft:{held}");
            for word in ["peek", "lens"] {
                let head = format!("{word} {x} ");
                let want = format!("{head}{look} {look}");
                let got: Vec<&String> = lines.iter().filter(|l| l.starts_with(&head)).collect();
                let wrong: Vec<&&String> = got.iter().filter(|l| ***l != want).collect();
                assert!(wrong.is_empty(), "{} 次里有 {} 次看到的不是点的那个人，应是「{want}」，头一次是「{}」", got.len(), wrong.len(), wrong[0]);
                assert_eq!(got.len(), *n, "{word} {x}：每次点击说一句");
            }
            let echo = format!("echo {x}");
            assert_eq!(lines.iter().filter(|l| **l == echo).count(), *n, "{x}：每次方块回调里都又进来一次");
        }
        assert!(people[0].0 != people[1].0 && people[0].1 != people[1].1, "前提：两个人、两个菜单：{people:?}");
    });
}

// compat-bridge-players / 同一个进程里跟着服务端的客户端 / 一刻只走一次
//
// 跟着的那条不知道甲坐着，像客户端的世界里没有这个实体。它的每刻事件不交给模组，所以走没走看它那局自己的刻数。
#[test]
fn a_following_thread_does_not_tick_the_world_again() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    in_child("a_following_thread_does_not_tick_the_world_again", |_| {
        let (s, _g) = shared(MOD);
        let [got, _] = both(
            move |peer| {
                let mut p = Party::new(s);
                p.set(MIDDLE, "meter");
                assert_eq!(p.ask(PLAYER, MIDDLE, Some("stick")), ["probe true"], "前提：场上有一个走桥的实体");
                p.set(STOOL_JIA, "stool");
                p.click(PLAYER, STOOL_JIA, None);
                p.tick();
                let seat = p.vehicle(PLAYER);
                assert!(seat.is_some(), "前提：甲坐下了");
                peer.meet("服务端的世界开了");
                peer.meet("客户端的世界开了");
                p.click(PLAYER, MIDDLE, Some("bowl"));
                peer.meet("计数归零了");
                p.ticks(5);
                peer.meet("都走完了");
                let got = p.ask(PLAYER, MIDDLE, Some("diamond"));
                assert_eq!(p.vehicle(PLAYER), seat, "甲还坐着");
                assert_eq!(p.ask(PLAYER, STOOL_JIA, Some("stick")), ["seats=1 passengers=1"], "椅子的实体还在，甲在上面");
                // 跟着的那条最后才走的话，服务端要再走一刻才对得出来
                p.tick();
                assert_eq!(p.vehicle(PLAYER), seat, "再过一刻甲也还坐着");
                got
            },
            move |peer| {
                peer.meet("服务端的世界开了");
                jvmbridge::set_role(jvmbridge::Role::Client { beside: true });
                let mut p = Party::new(s);
                peer.meet("客户端的世界开了");
                peer.meet("计数归零了");
                let before = p.g.ticks;
                p.ticks(5);
                assert_eq!((p.g.ticks - before, p.g.ids().len()), (5, 2), "前提：跟着的那条真的走了 5 刻，甲、乙都在");
                peer.meet("都走完了");
                Vec::new()
            },
        );
        assert_eq!(got[0], "server 5 5 level 5 5 probe 5", "世界和实体只跟着服务端那条走");
        let people = &got[1..];
        assert!(people.len() == 2 && people.iter().all(|l| l.ends_with(" 5 5")), "甲、乙的每刻事件 Pre、Post 各 5 次，跟着的那条的不算：{people:?}");
    });
}

// compat-bridge-players / 同一个进程里跟着服务端的客户端 / 客户端那边换世界
//
// 需求里还写着重生、有人离开，一起查。甲开着柜子：换了世界的话菜单也会没。
#[test]
fn a_following_thread_does_not_replace_the_players() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    in_child("a_following_thread_does_not_replace_the_players", |_| {
        let (s, _g) = shared(MOD);
        let [jia, clones] = both(
            move |peer| {
                let mut p = Party::new(s);
                let yi = p.yi;
                p.set(MIDDLE, "marker");
                p.set(NEAR_JIA, "cabinet");
                p.open(PLAYER, NEAR_JIA);
                let first = [mark(&mut p, PLAYER, "stick"), mark(&mut p, yi, "bowl")];
                assert_eq!((first[0].menu, first[1].menu), (true, false), "前提：甲开着柜子");
                for what in ["换了世界", "重生了", "有人走了"] {
                    peer.meet("该客户端了");
                    peer.meet(what);
                    let again = [mark(&mut p, PLAYER, "stick"), mark(&mut p, yi, "bowl")];
                    assert_eq!(again, first, "跟着的线程{what}以后，还是原来的玩家对象和菜单");
                }
                vec![first[0].who.clone()]
            },
            move |peer| {
                jvmbridge::set_role(jvmbridge::Role::Client { beside: true });
                peer.meet("该客户端了");
                // 触发载入世界，再走一刻：要换的话这时就换了
                let mut p = Party::new(s);
                let yi = p.yi;
                peer.meet("换了世界");

                peer.meet("该客户端了");
                let log = Capture::start();
                p.on(PLAYER, |g, _| {
                    g.respawn();
                    (g.spawned, g.respawning) = (true, false);
                });
                p.ticks(2);
                let clones = said(&log.lines());
                peer.meet("重生了");

                peer.meet("该客户端了");
                p.g.leave(yi).expect("乙应在场");
                p.tick();
                peer.meet("有人走了");
                clones
            },
        );
        assert!(clones.len() == 1 && clones[0].starts_with("clone p"), "前提：客户端那边真的触发了重生：{clones:?}");
        assert_ne!(clones[0], format!("clone {}", jia[0]), "客户端的甲是它自己的对象，不是服务端的（bridge-threading design.md D9）");
    });
}
