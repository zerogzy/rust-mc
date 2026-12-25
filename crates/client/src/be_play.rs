//! 柜台试玩（`--ui-test item-be-play:<place|open|dig>`，openspec 变更 mod-item-blockentity 任务 5.4）：创造模式拿着
//! `mcwfurnitures:oak_drawer_counter`，走玩家真实的放置、右键（`Act::Use` 同一次里按下松开），界面开着时按住 Shift 左键点
//! 物品栏里的圆石（`Screen::mouse_down` / `mouse_up`，之后和 `screen_input` 一样 `update`、`store`）。
//! - `place`：站在南边面朝北放下，退到南边 6 格外截图（看朝向，日志打 facing）。
//! - `open`：放下、右键打开、放进 5 个圆石，界面开着截图（应是 3 排的家具界面，圆石在第一格）。
//! - `dig`：再关上界面（`close_screen`，和按 E 同一条路），换生存模式拿铁斧挖掉，等掉落物落地后截图。
//!
//! - `hopper`（`mod-menus-play:hopper`，变更 mod-menus 6.1）：再潜行着在柜台顶上放一个漏斗，右键漏斗、放进 5 个圆石、关上，
//!   等漏斗搬空，右键打开柜台截图（应是 5 个圆石在第一格）。
//! - `menu`（`mod-menus-play:menu`）：放下柜台，在柜台这一格打开家具模组自己注册的菜单 `mcwfurnitures:example_chest`，界面开着
//!   截图。jar 里没有方块打开这种菜单，所以直接调 `open_block`；前 27 格照 jar 显示的是玩家物品栏第 0 到 26 格。
//!
//! 每一步打印做了什么；做完打印柜台这一格的方块、方块实体里的东西和地上的掉落物。出过错（缺物品、没打开界面、
//! 挖不掉、步骤名不认得）时配 `--out` 截完图以退出码 1 退出。

use crate::{Act, App, GameMode, WorldEdit, interact, menu_block};
use glam::{DVec3, IVec3};

/// 柜台放在哪一格。
const AT: IVec3 = IVec3::new(0, 64, 0);
/// 漏斗放在柜台顶上。
const TOP: IVec3 = IVec3::new(0, 65, 0);
const COUNTER: &str = "mcwfurnitures:oak_drawer_counter";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// 拿第 1 格的柜台点 `AT` 下面那格的顶面。
    Place,
    /// 按下、放开潜行。
    Sneak(bool),
    /// 拿第 4 格的漏斗点柜台的顶面。
    PlaceHopper,
    /// 等漏斗里的东西搬空。
    WaitHopper,
    /// 直接打开家具模组注册的菜单。
    OpenMenu,
    /// 空手（第 9 格）右键这一格（柜台或漏斗）。
    Use(IVec3),
    /// 等这一格的界面打开（右键排到下一刻处理）。
    WaitOpen(IVec3),
    /// 按住 Shift 左键点物品栏里的圆石，放进这一格。
    Put(IVec3),
    /// 关上界面。
    Close,
    /// 生存模式拿铁斧挖。
    Dig,
}

/// 试玩的进度。
pub(crate) struct BePlay {
    script: Vec<Step>,
    at: usize,
    last: u64,
    /// 这一步从第几刻开始（等界面、挖掘的超时）。
    since: u64,
    /// 正按着左键挖。
    held: bool,
    done: Option<u64>,
    shot: bool,
    pub(crate) errors: u32,
}

impl App {
    pub(crate) fn be_play_start(&mut self, step: &str) {
        use Step::*;
        let mut errors = 0;
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        c.game.inv.items = [None; 36];
        c.game.inv.offhand = None;
        c.game.drops.list.clear();
        for (i, (n, k)) in [(COUNTER, 16), ("cobblestone", 5), ("iron_axe", 1)].into_iter().enumerate() {
            c.game.inv.items[i] = sim::item::Stack::named(n, k);
            if c.game.inv.items[i].is_none() {
                eprintln!("柜台试玩：没有物品 {n}（家具模组没装？）");
                errors += 1;
            }
        }
        if step == "hopper" {
            c.game.inv.items[3] = sim::item::Stack::named("hopper", 1);
        }
        let script = match step {
            "place" => vec![Place],
            "open" => vec![Place, Use(AT), WaitOpen(AT), Put(AT)],
            "dig" => vec![Place, Use(AT), WaitOpen(AT), Put(AT), Close, Dig],
            "hopper" => vec![Place, Sneak(true), PlaceHopper, Sneak(false), Use(TOP), WaitOpen(TOP), Put(TOP), Close, WaitHopper, Use(AT), WaitOpen(AT)],
            "menu" => vec![Place, OpenMenu],
            _ => {
                eprintln!("柜台试玩：不认得步骤 {step}（只有 place、open、dig、hopper、menu）");
                errors += 1;
                Vec::new()
            }
        };
        self.be_play = Some(BePlay { script, at: 0, last: u64::MAX, since: 0, held: false, done: None, shot: false, errors });
    }

    /// 柜台试玩每刻走一步（见 [`Self::be_play_start`]）。
    pub(crate) fn be_play(&mut self) {
        let Some(mut p) = self.be_play.take() else { return };
        let t = self.camera.game.ticks;
        if t != p.last {
            p.last = t;
            self.be_play_tick(&mut p, t);
        }
        self.be_play = Some(p);
    }

    fn be_play_tick(&mut self, p: &mut BePlay, t: u64) {
        // 玩家站到 `stand`，看向 `target`（原版约定：yaw 0 朝 +z、-90 朝 +x，pitch 正数往下）。
        fn aim(c: &mut crate::Controller, stand: DVec3, target: DVec3) {
            c.game.player.pos = stand;
            let d = target - (stand + DVec3::Y * c.game.player.eye_height_target() as f64);
            c.game.player.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
            c.game.player.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
        }
        let f = AT.as_dvec3();
        if p.held {
            let gone = self.streamer.block(AT.x, AT.y, AT.z).is_none_or(|b| b == world::AIR);
            if gone || t > p.since + 300 {
                self.camera.act(Act::Attack, false);
                if !gone {
                    eprintln!("柜台试玩：挖了 300 刻没挖掉");
                    p.errors += 1;
                }
                println!("柜台试玩 挖掉 {gone}");
                p.held = false;
                p.at += 1;
            }
            return;
        }
        if let Some(&s) = p.script.get(p.at) {
            let c = &mut self.camera;
            match s {
                // 站在南边点下面那格的顶面：玩家面朝北，柜台 facing=north
                Step::Place => {
                    c.game.inv.selected = 0;
                    aim(c, f + DVec3::new(0.5, 0.0, 3.0), f + DVec3::new(0.5, -0.01, 0.5));
                    c.act(Act::Use, true);
                    c.act(Act::Use, false);
                    p.at += 1;
                }
                Step::Sneak(on) => {
                    c.act(Act::Sneak, on);
                    p.since = t;
                    p.at += 1;
                }
                Step::PlaceHopper => {
                    // 等潜行的姿势生效
                    if t < p.since + 5 {
                        return;
                    }
                    c.game.inv.selected = 3;
                    aim(c, f + DVec3::new(0.5, 0.5, 2.5), f + DVec3::new(0.5, 0.99, 0.5));
                    c.act(Act::Use, true);
                    c.act(Act::Use, false);
                    p.at += 1;
                }
                Step::WaitHopper => {
                    let left = c.game.lv.entities.get(&TOP).map(|b| b.items.iter().flatten().map(|s| s.count as u32).sum::<u32>());
                    if left == Some(0) {
                        println!("柜台试玩 漏斗搬空了，用了 {} 刻", t - p.since);
                        p.at += 1;
                    } else if t > p.since + 200 {
                        eprintln!("柜台试玩：200 刻后漏斗里还剩 {left:?}");
                        p.errors += 1;
                        p.at = p.script.len();
                    }
                }
                Step::OpenMenu => {
                    c.game.inv.items[1] = sim::item::Stack::named("cobblestone", 5);
                    let key = modapi::MenuTypes::of(&self.camera.game.lv.hooks).by_name("mcwfurnitures:example_chest");
                    match key {
                        Some(k) => self.open_block(sim::uses::Menu::Mod(AT, k)),
                        None => eprintln!("柜台试玩：没有菜单类型 mcwfurnitures:example_chest"),
                    }
                    let open = self.gui.as_ref().and_then(|g| g.screen.as_ref()).and_then(|s| s.menu).is_some_and(|m| matches!(m, sim::uses::Menu::Mod(..)));
                    println!("柜台试玩 打开模组菜单 {open}");
                    if !open {
                        p.errors += 1;
                    }
                    p.at += 1;
                }
                Step::Use(q) => {
                    c.game.inv.selected = 8;
                    // 漏斗的碰撞是上沿那一圈，瞄高一点
                    let y = if q == TOP { 0.8 } else { 0.5 };
                    aim(c, f + DVec3::new(0.5, 0.0, 2.5), q.as_dvec3() + DVec3::new(0.5, y, 0.95));
                    let id = self.streamer.block(q.x, q.y, q.z).unwrap_or(world::AIR);
                    println!("柜台试玩 放下 {}", world::blocks::reg().full_id(id));
                    let c = &mut self.camera;
                    c.act(Act::Use, true);
                    c.act(Act::Use, false);
                    p.since = t;
                    p.at += 1;
                }
                Step::WaitOpen(q) => {
                    let open = self.gui.as_ref().and_then(|g| g.screen.as_ref()).and_then(|s| s.menu).is_some_and(|m| m.pos() == q);
                    if open {
                        let sc = self.gui.as_ref().and_then(|g| g.screen.as_ref()).unwrap();
                        println!("柜台试玩 打开界面 {} 排，标题键 {:?}", sc.chest_rows(), sc.mod_title());
                        p.at += 1;
                    } else if t > p.since + 40 {
                        eprintln!("柜台试玩：右键 40 刻后还没打开 {q} 的界面");
                        p.errors += 1;
                        p.at = p.script.len();
                    }
                }
                Step::Put(q) => {
                    if !self.shift_click_cobblestone(q) {
                        eprintln!("柜台试玩：界面里找不到物品栏的圆石");
                        p.errors += 1;
                    }
                    let n: u32 = self.camera.game.lv.entities.get(&q).map_or(0, |b| b.items.iter().flatten().map(|s| s.count as u32).sum());
                    println!("柜台试玩 放进去以后方块实体里有 {n} 个物品");
                    p.at += 1;
                }
                Step::Close => {
                    self.close_screen();
                    p.since = t;
                    p.at += 1;
                }
                Step::Dig => {
                    let c = &mut self.camera;
                    c.game.player.set_mode(GameMode::Survival);
                    c.game.player.flying = false;
                    c.game.inv.selected = 2;
                    aim(c, f + DVec3::new(0.5, 0.0, 2.5), f + DVec3::new(0.5, 0.5, 0.95));
                    c.act(Act::Attack, true);
                    p.held = true;
                    p.since = t;
                }
            }
            return;
        }
        // 做完：开着界面的直接截；挖掉的退到看得见地上掉落物的地方（离得远，捡不到），等落地
        let done = *p.done.get_or_insert_with(|| {
            if self.gui.as_ref().is_none_or(|g| g.screen.is_none()) {
                aim(&mut self.camera, f + DVec3::new(0.5, 0.0, 6.5), f + DVec3::new(0.5, 0.0, 0.5));
            }
            t
        });
        if t >= done + 40 && !p.shot {
            p.shot = true;
            let r = world::blocks::reg();
            let id = self.streamer.block(AT.x, AT.y, AT.z).unwrap_or(world::AIR);
            println!("柜台试玩 方块 {AT} {} facing={}", r.full_id(id), r.get(id, "facing").unwrap_or("-"));
            if let Some(b) = self.camera.game.lv.entities.get(&AT) {
                for (i, s) in b.items.iter().enumerate() {
                    if let Some(s) = s {
                        println!("柜台试玩 方块实体 格 {i} {} ×{}", r.full_id(s.id), s.count);
                    }
                }
            }
            for it in &self.camera.game.drops.list {
                println!("柜台试玩 掉落 {} ×{} 在 ({:.1},{:.1},{:.1})", r.full_id(it.stack.id), it.stack.count, it.pos.x, it.pos.y, it.pos.z);
            }
            println!("柜台试玩 做完 {} 步（共 {} 步），出错 {} 处", p.at.min(p.script.len()), p.script.len(), p.errors);
            self.renderer.as_mut().unwrap().want_shot();
        }
    }

    /// 界面开着时按住 Shift 左键点物品栏里的圆石（逐像素找它的格子），之后和 `screen_input` 一样 `update`、`store`、
    /// 通知方块实体改了。找不到圆石返回 false。
    pub(crate) fn shift_click_cobblestone(&mut self, at: IVec3) -> bool {
        let Some(g) = self.gui.as_mut() else { return false };
        let Some(mut sc) = g.screen.take() else { return false };
        let Some(want) = sim::item::Stack::named("cobblestone", 5) else {
            g.screen = Some(sc);
            return false;
        };
        let inv = &mut self.camera.game.inv;
        let (w, h) = g.size;
        let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        let mut y = 0.0;
        while y < h {
            let mut x = 0.0;
            while x < w {
                if sc.under(inv, x, y) == Some(want) {
                    lo = (lo.0.min(x), lo.1.min(y));
                    hi = (hi.0.max(x), hi.1.max(y));
                }
                x += 1.0;
            }
            y += 1.0;
        }
        let found = lo.0 <= hi.0;
        if found {
            let (x, y) = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
            let block = menu_block(&crate::WorldView(&self.streamer), at);
            g.mouse = (x, y);
            sc.mouse_down(g, inv, x, y, 0, true, false);
            sc.mouse_up(g, inv, x, y, 0, true);
            sc.update(g, inv);
            let changed = sc.store(&mut self.camera.game.lv, block);
            if !changed.is_empty() {
                interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| changed.iter().for_each(|&p| e.inventory_changed(p)));
            }
        }
        g.screen = Some(sc);
        found
    }
}
