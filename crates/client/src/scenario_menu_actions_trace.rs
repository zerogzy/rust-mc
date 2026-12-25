//! 场景测试：同一串按键乱点每种界面，每一步的结果相同（openspec 变更 menu-actions，`specs/game-authority/spec.md`）。
//!
//! 点哪、哪个键、按没按 Shift 都由种子定。每一步记一行：背包、开着的方块里的东西、丢出去的、声音。
//! 改点击规则的代码前后各写一份记录，逐行比就知道行为变没变：环境变量 `RMC_TRACE_OUT` 给一个目录，就把记录写进去。
//! 双击看真实时间（250 毫秒内），机器卡住正好落在两下中间时会不一样，重跑一次。

use crate::backpack::{self, Where};
use crate::game::Game;
use crate::gui::Gui;
use crate::gui::jei::recipes::Place;
use crate::gui::screen::{Action, Screen, SlotKey, SlotRef, Tab};
use crate::guns::ui::{In, Out};
use crate::interact::{EditWorld, edit};
use crate::testkit::Flat;
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::item::{Slot, Stack};
use sim::player::GameMode;
use sim::rules::rules;
use sim::uses::{Did, Hand, Menu};
use std::fmt::Write;
use world::BlockId;
use world::blocks::reg;

const GUI: (f32, f32) = (427.0, 240.0);
/// 界面开着的那个方块。
const AT: IVec3 = IVec3::new(0, 64, 2);

/// 脚本自己的随机数（xorshift），和游戏的分开。
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % n as u64) as usize
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn button(&mut self) -> u8 {
        [0, 0, 0, 1, 1, 2][self.below(6)]
    }
}

/// 界面上各种事发生了几次。
#[derive(Default, Debug)]
struct Seen {
    moved: u32,
    thrown: u32,
    sounds: u32,
    entity: u32,
}

/// 一局：背包、世界，开着一个界面。
struct Table {
    g: Game,
    w: Flat,
    gui: Gui,
    out: Vec<String>,
    sounds: Vec<String>,
    seen: Seen,
    creative: bool,
}

impl Table {
    fn new(creative: bool) -> Self {
        let mode = if creative { GameMode::Creative } else { GameMode::Survival };
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), mode);
        g.inv = Default::default();
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = GUI;
        Self { g, w: Flat::default(), gui, out: Vec::new(), sounds: Vec::new(), seen: Seen::default(), creative }
    }

    /// 往物品栏的空格里塞点东西，不然点不了几下就没东西可点。
    fn feed(&mut self, d: &mut Dice, pool: &[BlockId]) {
        for _ in 0..3 {
            let i = d.below(36);
            if self.g.inv.items[i].is_none() {
                let id = pool[d.below(pool.len())];
                let n = 1 + d.below(crate::inventory::max_stack(id) as usize) as u8;
                self.g.inv.items[i] = Some(Stack::new(id, n));
            }
        }
    }

    /// 记一行，丢出去的从地上清掉。
    fn log(&mut self, what: &str, more: &str) {
        let i = &self.g.inv;
        let mut s = format!("{what}\n 手上 {:?} 物品栏 {:?} 盔甲 {:?} 副手 {:?} 饰品 {:?} {:?} 合成格 {:?}", i.carried, i.items, i.armor, i.offhand, i.curios.slots, i.curios.hidden, i.craft);
        let _ = write!(s, "\n 方块 {:?}", self.g.lv.entities.get(&AT));
        let drops: Vec<Stack> = self.g.drops.list.drain(..).map(|e| e.stack).collect();
        self.seen.thrown += drops.len() as u32;
        self.seen.sounds += self.sounds.len() as u32;
        let _ = write!(s, "\n 丢 {drops:?} 声音 {:?} {more}", self.sounds);
        self.sounds.clear();
        if self.out.last().is_some_and(|l| l.split_once('\n').map(|x| x.1) != s.split_once('\n').map(|x| x.1)) {
            self.seen.moved += 1;
        }
        self.out.push(s);
    }

    /// 界面处理一次输入，照 `App::screen_input` 的次序。
    fn screen(&mut self, sc: &mut Screen, f: impl FnOnce(&mut Screen, &mut Gui, &mut crate::inventory::Inventory)) {
        let block = sc.menu.map_or(world::AIR, |m| self.w.block(m.pos().x, m.pos().y, m.pos().z));
        if sc.menu.is_some() {
            sc.load(&self.g.lv, block);
        }
        if let Some(p) = &mut sc.panel {
            let inv = &self.g.inv;
            edit(&mut self.w, &mut self.g.lv, |e| p.sync(e, inv));
        }
        sc.update(&self.gui, &self.g.inv);
        f(sc, &mut self.gui, &mut self.g.inv);
        sc.update(&self.gui, &self.g.inv);
        self.store(sc, block);
        self.actions(sc);
    }

    fn store(&mut self, sc: &Screen, block: BlockId) {
        if sc.menu.is_some() {
            let changed = sc.store(&mut self.g.lv, block);
            edit(&mut self.w, &mut self.g.lv, |e| changed.iter().for_each(|&p| e.inventory_changed(p)));
        }
    }

    fn actions(&mut self, sc: &mut Screen) {
        for a in std::mem::take(&mut sc.actions) {
            let again = matches!(a, Action::HotMerge(_) | Action::Toolbox(_) | Action::Lunch(_));
            let g = &mut self.g;
            match a {
                Action::Home(d) => {
                    let (inv, at) = (&mut g.inv, g.player.pos);
                    let _ = edit(&mut self.w, &mut g.lv, |e| game::ui::home_do(d, e, inv, at, "", &mut None));
                }
                Action::Throw(s) => {
                    crate::hooks::toss(&mut g.drops, &mut g.lv, &self.w, &g.player, &g.inv, s);
                }
                Action::Click => self.sounds.push("click".into()),
                Action::Sound(n) => self.sounds.push(n.into()),
                Action::Forged(p) => {
                    let creative = self.creative;
                    edit(&mut self.w, &mut g.lv, |e| e.wear_anvil(p, creative));
                }
                Action::HotMerge(r) => sc.hot_merge(&mut g.inv, &mut g.lv, r),
                Action::Toolbox(r) => {
                    if sc.toolbox_add(&mut g.inv, &mut g.lv, r) {
                        self.sounds.push("item.bundle.insert".into());
                    }
                }
                Action::Lunch(r) => {
                    sc.lunch(&mut g.inv, &mut g.lv, r);
                    for a in std::mem::take(&mut sc.actions) {
                        if let Action::Sound(n) = a {
                            self.sounds.push(n.into());
                        }
                    }
                }
            }
            if again && let Some(p) = sc.menu.map(|m| m.pos()) {
                let block = self.w.block(p.x, p.y, p.z);
                self.store(sc, block);
            }
        }
    }

    /// 乱点一个界面 `steps` 步，最后关掉。
    fn play(&mut self, d: &mut Dice, sc: &mut Screen, name: &str, steps: usize, pool: &[BlockId]) {
        let before = self.g.lv.entities.get(&AT).cloned();
        for n in 0..steps {
            if n % 8 == 0 {
                self.feed(d, pool);
            }
            self.gui.size = GUI;
            sc.layout(GUI);
            let creative = self.creative;
            let spot = |d: &mut Dice, sc: &Screen| {
                let k = d.below(sc.slot_count().max(1));
                if sc.slot_count() == 0 || d.chance(30) {
                    let (l, r) = sc.bounds();
                    (l + d.below((r - l) as usize) as f32, d.below(240) as f32)
                } else { sc.test_slot_center(k) }
            };
            let (x, y) = spot(d, sc);
            let (b, shift) = (d.button(), d.chance(25));
            let what = d.below(100);
            match what {
                0..=44 => self.screen(sc, |sc, g, inv| {
                    sc.mouse_down(g, inv, x, y, b, shift, creative);
                    sc.mouse_up(g, inv, x, y, b, shift);
                }),
                45..=56 => {
                    let way: Vec<_> = (0..2 + d.below(5)).map(|_| spot(d, sc)).collect();
                    self.screen(sc, |sc, g, inv| sc.mouse_down(g, inv, x, y, b, shift, creative));
                    for &(x, y) in &way {
                        self.screen(sc, |sc, _, inv| sc.mouse_move(inv, x, y, shift));
                    }
                    let (x, y) = way[way.len() - 1];
                    self.screen(sc, |sc, g, inv| sc.mouse_up(g, inv, x, y, b, shift));
                }
                57..=63 => {
                    for _ in 0..2 {
                        self.screen(sc, |sc, g, inv| {
                            sc.mouse_down(g, inv, x, y, 0, false, creative);
                            sc.mouse_up(g, inv, x, y, 0, false);
                        });
                    }
                }
                64..=77 => {
                    let key = match d.below(12) {
                        k @ 0..=8 => SlotKey::Hotbar(k),
                        9 => SlotKey::Offhand,
                        _ => SlotKey::Drop,
                    };
                    self.screen(sc, |sc, _, inv| {
                        sc.key_slot(inv, x, y, key, shift);
                    });
                }
                78..=80 => self.screen(sc, |sc, g, inv| {
                    sc.mouse_down(g, inv, 1.0, 1.0, b, false, creative);
                    sc.mouse_up(g, inv, 1.0, 1.0, b, false);
                }),
                81..=84 => {
                    let book = &rules().book;
                    let r = &book[d.below(book.len())];
                    let grid = if sc.menu.is_none() { 2 } else { 3 };
                    let small = if r.w > 0 { r.w <= grid && r.h <= grid } else { r.key.len() <= grid * grid };
                    let fits = r.cook == 0 && small && matches!(sc.menu, None | Some(Menu::Craft(_))) && !creative;
                    let p = if fits { Place::Recipe(r) } else { Place::Fuel(pool[d.below(pool.len())]) };
                    if fits || matches!(sc.menu, Some(Menu::Furnace(_))) {
                        // 料先备上一些，不然几乎都摆不成
                        if fits {
                            for (k, ids) in r.key.iter().filter(|k| !k.is_empty()).enumerate().take(9) {
                                self.g.inv.items[9 + k] = Stack::new(ids[d.below(ids.len())], 1).with(1 + d.below(16) as u8);
                            }
                        }
                        self.screen(sc, |sc, _, inv| sc.jei_place(inv, p, shift, creative));
                    }
                }
                85..=87 => self.screen(sc, |sc, _, inv| {
                    sc.wheel(inv, x, y, if shift { 1.0 } else { -1.0 });
                }),
                88..=90 => self.screen(sc, |sc, _, inv| {
                    sc.again(inv, shift, creative);
                }),
                91..=93 => {
                    let t = ["铁", "a", "盒子"][d.below(3)];
                    self.screen(sc, |sc, _, _| {
                        if let Some(f) = sc.field() {
                            f.insert(t);
                        }
                    });
                }
                94..=95 if sc.menu.is_none() => {
                    let on = d.chance(60);
                    sc.wear(on);
                }
                96..=97 if creative && sc.menu.is_none() => {
                    let all = Tab::all();
                    sc.tab = all[d.below(all.len())];
                }
                _ => {
                    crate::kgrack::CAPS.store(shift, std::sync::atomic::Ordering::Relaxed);
                }
            }
            let shown = sc.under(&self.g.inv, x, y);
            let result = sc.test_slot_of(SlotRef::Result).map(|i| sc.test_slot_center(i)).and_then(|(x, y)| sc.under(&self.g.inv, x, y));
            self.log(&format!("{name} {n} {what} {x},{y} {b} {shift}"), &format!("指着 {shown:?} 结果 {result:?}"));
        }
        crate::kgrack::CAPS.store(false, std::sync::atomic::Ordering::Relaxed);
        sc.close(&mut self.g.inv);
        self.actions(sc);
        self.log(&format!("{name} 关"), "");
        self.seen.entity += (self.g.lv.entities.get(&AT) != before.as_ref()) as u32;
    }

    /// 空手右键 `AT` 的北面，返回开出来的界面。
    fn open(&mut self) -> Option<Menu> {
        let u = sim::place::Use { pos: AT, face: sim::place::dir_of(IVec3::NEG_Z), point: AT.as_dvec3() + DVec3::new(0.5, 0.9, 0.0), inside: false, yaw: 0.0, pitch: 0.0, shift: false };
        let mut held: Slot = None;
        let mut hand = Hand {
            held: &mut held,
            creative: false,
            hungry: true,
            ate: None,
            eye: DVec3::new(0.5, 65.62, 0.5),
            give: Vec::new(),
            hotbar: Some([None; 9]),
            seated: false,
            meal: None,
            bag: None,
            shift: false,
            say: None,
            hurt: (sim::vitals::Cause::InFire, 0.0),
            sel: usize::MAX,
            effects: Vec::new(),
        };
        match edit(&mut self.w, &mut self.g.lv, |e| e.use_block(&u, &mut hand)) {
            Did::Open(m) => Some(m),
            _ => None,
        }
    }

    fn put(&mut self, id: BlockId) {
        self.g.lv = sim::level::Level::new(1);
        self.w.0.clear();
        self.w.apply(&[(AT.to_array(), id)]);
    }
}

/// 常用的东西（各种界面的格子都有几样收的），后面跟着全部物品。
fn pool() -> Vec<BlockId> {
    let all: Vec<BlockId> = Tab::all().into_iter().flat_map(|t| t.items()).collect();
    let common = [
        "coal", "oak_log", "oak_planks", "stone", "iron_ore", "bucket", "water_bucket", "iron_ingot", "wheat_seeds", "beef", "apple", "elytra", "iron_pickaxe", "stick", "shulker_box", "transmutation_lunch_bag", "toolbox", "graphite_electrode", "blueprint",
        "logic_circuit", "circuit_board", "electron_tube", "paper", "bowl", "copper_ingot", "sand", "diamond", "backpack", "red_dye",
    ];
    let mut v: Vec<BlockId> = common.iter().filter_map(|n| reg().item(n)).collect();
    assert!(v.len() > 22, "前提：常用的东西大多要有，只有 {}", v.len());
    let k = v.len();
    for i in 0..all.len() {
        v.push(all[i]);
        v.push(v[i % k]);
    }
    v
}

fn finish(t: Table, name: &str) -> (Vec<String>, Seen) {
    if let Some(d) = std::env::var_os("RMC_TRACE_OUT") {
        std::fs::write(std::path::PathBuf::from(d).join(format!("menu-{name}.txt")), t.out.join("\n")).unwrap();
    }
    (t.out, t.seen)
}

/// 每种方块界面各乱点一遍，每个各记一份。
fn blocks(pool: &[BlockId]) -> (Vec<String>, Seen, Vec<String>) {
    let mut t = Table::new(false);
    let mut d = Dice(7001);
    let mut opened: Vec<String> = Vec::new();
    for b in &reg().blocks {
        let Some(id) = reg().default_of(b.name) else { continue };
        t.put(id);
        // 大型机器要先搭好才点得开，直接开主方块的界面
        let big = sim::level::kind(id) == sim::level::Kind::IeMultiblock;
        let Some(m) = (if big { Some(Menu::Device(AT)) } else { t.open() }) else { continue };
        let at = m.pos();
        if matches!(m, Menu::Pack(_)) || at != AT {
            continue;
        }
        let books = [[d.chance(30), false]; 4];
        let Some(mut sc) = Screen::try_block(m, id, &t.g.lv, GUI, &books) else { continue };
        if !matches!(m, Menu::Chest(..) | Menu::Ender(_) | Menu::Furnace(_) | Menu::Craft(_) | Menu::Cutter(_) | Menu::Hopper(_) | Menu::Dispenser(_) | Menu::Crafter(_) | Menu::Anvil(_) | Menu::Cage(_) | Menu::Device(_) | Menu::Mod(..)) {
            continue;
        }
        opened.push(b.name.to_string());
        t.play(&mut d, &mut sc, b.name, 60, pool);
    }
    let (out, seen) = finish(t, "blocks");
    (out, seen, opened)
}

fn own(creative: bool, pool: &[BlockId]) -> (Vec<String>, Seen) {
    let mut t = Table::new(creative);
    let mut d = Dice(if creative { 7003 } else { 7002 });
    for k in 0..12 {
        let mut sc = Screen::open(creative, Tab::Inventory, GUI, &[[k % 3 == 0, false]; 4]);
        t.play(&mut d, &mut sc, "own", 120, pool);
    }
    finish(t, if creative { "creative" } else { "own" })
}

/// 精妙背包：塞满升级，乱点整个界面。
fn packs() -> (Vec<String>, Seen) {
    let mut t = Table::new(false);
    let mut d = Dice(7004);
    let all: Vec<BlockId> = Tab::all().into_iter().flat_map(|t| t.items()).collect();
    let cards: Vec<BlockId> = all.iter().copied().filter(|&i| sim::backpack::upgrade_info(i).is_some()).collect();
    assert!(cards.len() > 10, "前提：应有升级卡");
    let mut pool: Vec<BlockId> = all.iter().copied().step_by(7).chain(cards.iter().copied()).collect();
    pool.extend(["stone", "oak_log", "coal", "bucket", "iron_ingot"].iter().filter_map(|n| reg().item(n)));
    for round in 0..14 {
        t.g.lv = sim::level::Level::new(1);
        t.g.inv = Default::default();
        let name = ["backpack", "iron_backpack", "diamond_backpack", "copper_backpack"][round % 4];
        let mut s = Stack::named(name, 1).unwrap_or_else(|| panic!("应有 {name}"));
        let pack = t.g.lv.pack_of(&mut s).unwrap();
        t.g.inv.items[0] = Some(s);
        let slots = t.g.lv.backpacks[pack].upgrades.len();
        for k in 0..slots {
            t.g.lv.backpacks[pack].upgrades[k] = Some(Stack::new(cards[d.below(cards.len())], 1));
        }
        backpack::tabs::prepare(&mut t.g.lv, pack);
        t.g.lv.backpacks[pack].tab = (round % (slots + 1)) as u8;
        let mut scr = backpack::screen::Screen::new(Where::Main(0), pack, s.id, "包".into(), false, &t.g.lv);
        for n in 0..260 {
            if n % 6 == 0 {
                t.feed(&mut d, &pool);
            }
            let mut out = Vec::new();
            scr.frame(&t.g.inv, &mut t.g.lv, &mut out);
            let (b, shift) = (d.button() as u16, d.chance(30));
            let mut to = |d: &mut Dice| {
                // 九成点在界面附近
                let far = d.chance(4);
                let (l, u, w, h) = if far { (0.0, 0.0, 427.0, 240.0) } else { (scr.left - 24.0, scr.top, scr.w + 110.0, scr.h) };
                (l + d.below(w as usize) as f32, u + d.below(h as usize) as f32)
            };
            let from = to(&mut d);
            let way: Vec<_> = (0..1 + d.below(5)).map(|_| to(&mut d)).collect();
            let g = &mut t.g;
            t.gui.shift = shift;
            let mut send = |gui: &mut Gui, at: (f32, f32), e: In, out: &mut Vec<Out>| {
                gui.mouse = at;
                scr.input(gui, &mut g.inv, &mut g.lv, e, &mut || None, out);
            };
            let what = d.below(100);
            match what {
                0..=54 => {
                    send(&mut t.gui, from, In::Down(b, shift), &mut out);
                    send(&mut t.gui, from, In::Up(b), &mut out);
                }
                55..=69 => {
                    send(&mut t.gui, from, In::Down(b, shift), &mut out);
                    for &p in &way {
                        send(&mut t.gui, p, In::Move, &mut out);
                    }
                    send(&mut t.gui, way[way.len() - 1], In::Up(b), &mut out);
                }
                70..=77 => {
                    for _ in 0..2 {
                        send(&mut t.gui, from, In::Down(0, shift), &mut out);
                        send(&mut t.gui, from, In::Up(0), &mut out);
                    }
                }
                78..=84 => send(&mut t.gui, from, In::Wheel(if shift { 1.0 } else { -1.0 }), &mut out),
                85..=87 => send(&mut t.gui, from, In::Commit("石"), &mut out),
                _ => {
                    let key = match d.below(12) {
                        k @ 0..=8 => SlotKey::Hotbar(k),
                        9 => SlotKey::Offhand,
                        _ => SlotKey::Drop,
                    };
                    t.gui.mouse = from;
                    scr.key_slot(&t.gui, &mut t.g.lv, &mut t.g.inv, key, shift, &mut out);
                }
            }
            let g = &mut t.g;
            for o in out {
                match o {
                    Out::Sound(n) => t.sounds.push(n.into()),
                    Out::Throw(s) => {
                        crate::hooks::toss(&mut g.drops, &mut g.lv, &t.w, &g.player, &g.inv, s);
                    }
                    _ => {}
                }
            }
            let more = format!("背包 {:?} 升级 {:?}", t.g.lv.backpacks, t.g.lv.upgrades);
            t.log(&format!("{name} {round} {n} {what} {from:?} {b} {shift}"), &more);
        }
        let mut out = Vec::new();
        scr.close(&mut t.g.lv, &mut t.g.inv, &mut out);
        for o in out {
            if let Out::Throw(s) = o {
                let g = &mut t.g;
                crate::hooks::toss(&mut g.drops, &mut g.lv, &t.w, &g.player, &g.inv, s);
            }
        }
        let more = format!("背包 {:?} 升级 {:?}", t.g.lv.backpacks, t.g.lv.upgrades);
        t.log("关", &more);
    }
    finish(t, "packs")
}

fn same(a: &[String], b: &[String], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}：两遍步数不一样");
    for (x, y) in a.iter().zip(b) {
        assert_eq!(x, y, "{what}：两遍不一样");
    }
}

// game-authority / 界面代码不直接改背包和世界 / 同一串按键结果相同
#[test]
fn 乱点方块界面每步结果相同() {
    let p = pool();
    let (a, seen, opened) = blocks(&p);
    let (b, ..) = blocks(&p);
    same(&a, &b, "方块界面");
    println!("开了 {} 种：{opened:?}\n{seen:?}", opened.len());
    for n in ["chest", "furnace", "crafting_table", "stonecutter", "anvil", "hopper", "coke_oven", "arc_furnace", "assembler", "dispenser", "crafter", "ender_chest", "shulker_box"] {
        assert!(opened.iter().any(|o| o == n), "前提：应开到 {n}");
    }
    assert!(seen.moved > 1000 && seen.thrown > 50 && seen.sounds > 10 && seen.entity > 20, "前提：乱点应有各种结果 {seen:?}");
}

// game-authority / 界面代码不直接改背包和世界 / 同一串按键结果相同
#[test]
fn 乱点自己的物品栏每步结果相同() {
    let p = pool();
    for creative in [false, true] {
        let (a, seen) = own(creative, &p);
        same(&a, &own(creative, &p).0, "物品栏");
        println!("{seen:?}");
        assert!(seen.moved > 300 && seen.thrown > 20, "前提：乱点应有各种结果 {seen:?}");
    }
}

// game-authority / 界面代码不直接改背包和世界 / 同一串按键结果相同
#[test]
fn 乱点精妙背包每步结果相同() {
    let (a, seen) = packs();
    same(&a, &packs().0, "精妙背包");
    println!("{seen:?}");
    assert!(seen.moved > 1000 && seen.thrown > 5, "前提：乱点应有各种结果 {seen:?}");
}

/// 右键能往里装的东西（便当袋、工具箱）对着箱子和物品栏乱点，还有 Caps Lock 并热食。
fn bags() -> (Vec<String>, Seen, u32) {
    let mut t = Table::new(false);
    let mut d = Dice(7005);
    let small: Vec<BlockId> = ["transmutation_lunch_bag", "transmutation_lunch_bag", "transmutation_lunch_bag", "toolbox", "toolbox", "bread", "apple", "cooked_beef", "iron_pickaxe", "copper_wire_coil", "torch"].iter().filter_map(|n| reg().item(n)).collect();
    assert!(small.len() > 8, "前提：要用的东西大多要有，只有 {}", small.len());
    let mut packed = 0;
    for name in ["chest", "barrel", "chest"] {
        packed += t.g.lv.packs.len() as u32;
        t.put(reg().default_of(name).unwrap());
        let m = t.open().unwrap_or_else(|| panic!("{name} 应打得开"));
        let mut sc = Screen::try_block(m, t.w.block(0, 64, 2), &t.g.lv, GUI, &[[false; 2]; 4]).unwrap();
        t.play(&mut d, &mut sc, name, 1000, &small);
    }
    let mut sc = Screen::open(false, Tab::Inventory, GUI, &[[false; 2]; 4]);
    t.play(&mut d, &mut sc, "own", 1000, &small);
    packed += t.g.lv.packs.len() as u32;
    let (out, seen) = finish(t, "bags");
    (out, seen, packed)
}

// game-authority / 界面代码不直接改背包和世界 / 同一串按键结果相同
#[test]
fn 乱点装东西的物品每步结果相同() {
    let (a, seen, packed) = bags();
    same(&a, &bags().0, "便当袋、工具箱");
    println!("{seen:?} 打过 {packed} 个包");
    assert!(packed > 20 && seen.moved > 500, "前提：应往便当袋、工具箱里装过东西 {seen:?} {packed}");
}
