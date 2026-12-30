//! 模组生物的测试视图（openspec 变更 mod-entities，design.md D14，任务 10.3）：
//!
//! - `--mods waddles --ui-test entities:show`：一排按住不动的企鹅——成体站着、幼体站着、成体走到一半、幼体走到一半、成体头扭向一边、
//!   成体正在倒下。配 `--out` 时第 60 刻截图（和别的测试视图一样）。
//! - `--ui-test entities:animals`：牛猪羊鸡狼狐猫的成体、幼体各一排，前面一排是染色、剪毛吃草的羊，坐着、睡着、躺着的狼狐猫
//!   （openspec 变更 vanilla-animal-models）。不带 `--mods` 时是原版的模型。
//! - `--mods waddles --ui-test entities-play:<tab|egg|tempt|hit>`：走玩家真实的输入（`Act::Use`、`Act::Attack`），做完打印结果、截一张图。
//!   `tab` 打开创造物品栏的刷怪蛋页、鼠标停在企鹅蛋上；`egg` 创造模式拿蛋对着地面右键放一只；`tempt` 生存模式拿鳕鱼，
//!   两只企鹅跟过来，各喂一条，等小企鹅出生；`hit` 生存模式拿铁剑打一下看它逃，再打死，看它倒下、地上没有掉落物。
//!   配 `--out` 时截完退出，出过错（缺物品、没跟过来、没生出小的、打不死……）退出码是 1。

use crate::{Act, App, Controller, GameMode};
use glam::DVec3;
use sim::mob::Kind;

const PENGUIN: &str = "waddles:adelie_penguin";

/// 试玩走到哪一步（[`App::entities_play_tick`]）。
pub(crate) struct EntPlay {
    mode: String,
    /// 开始的那一刻（第一次走到时记下）。
    start: Option<u64>,
    last: u64,
    /// 放出来的企鹅编号。
    ids: Vec<u32>,
    /// 下一步是第几步、下一步不早于哪一刻。
    step: u32,
    next: u64,
    /// 打印用：最近离玩家多远、被打以后跑了多远。
    note: Vec<String>,
    pub(crate) errors: u32,
    shot: bool,
}

/// 玩家站到 `stand`，看向 `target`（原版约定：yaw 0 朝 +z、-90 朝 +x，pitch 正数往下）。
fn aim(c: &mut Controller, stand: DVec3, target: DVec3) {
    c.game.player.pos = stand;
    c.game.player.old_pos = stand;
    let d = target - (stand + DVec3::Y * c.game.player.eye_height_target() as f64);
    c.game.player.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
    c.game.player.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
}

/// 按下松开一次（点击排进下一刻处理，不留按住的状态）。
fn click(c: &mut Controller, a: Act) {
    c.act(a, true);
    c.act(a, false);
}

impl App {
    /// `entities:show`。
    pub(crate) fn entities_show(&mut self) {
        let Some(k) = Kind::named(PENGUIN) else {
            eprintln!("模组生物测试视图：没有 {PENGUIN}（waddles 没装？）");
            return;
        };
        let c = &mut self.camera;
        c.game.mobs = sim::mob::Mobs::new(5);
        c.game.mobs.set_hooks(crate::hooks::shared());
        c.game.mobs.freeze = true;
        // (幼体, 走路位置, 幅度, 头比身子多转几度, 倒下了几刻)
        let poses = [(false, 0.0, 0.0, 0.0, 0), (true, 0.0, 0.0, 0.0, 0), (false, 2.0, 0.8, 0.0, 0), (true, 2.0, 0.8, 0.0, 0), (false, 0.0, 0.0, 40.0, 0), (false, 0.0, 0.0, 0.0, 10)];
        for (i, (baby, walk, stride, head, death)) in poses.into_iter().enumerate() {
            let at = DVec3::new(i as f64 * 1.2 - 3.0, 64.0, 5.0);
            let id = c.game.mobs.spawn(k, at, baby, false);
            let n = c.game.mobs.find(id).unwrap();
            let m = &mut c.game.mobs.list[n];
            m.on_ground = true;
            (m.yaw, m.yaw_o, m.head, m.head_o) = (150.0, 150.0, 150.0 + head, 150.0 + head);
            (m.walk, m.stride, m.stride_o, m.death) = (walk, stride, stride, death);
        }
        aim(c, DVec3::new(0.0, 64.0, 1.0), DVec3::new(0.0, 64.4, 5.0));
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
    }

    /// `entities:animals`：高处搭一块石头台子，后排是七种动物的成体，中排是幼体，前排是特别的样子。
    pub(crate) fn entities_animals(&mut self) {
        use sim::mob::flag::{LIE, SHEARED, SIT, SLEEP, TAME};
        let stone = world::blocks::reg().default_of("stone").expect("原版的方块都有");
        let at = self.camera.game.player.pos.floor().with_y(200.0);
        let floor: Vec<_> = (-9..=9).flat_map(|x| (-2..=9).map(move |z| ((at.as_ivec3() + glam::IVec3::new(x, -1, z)).to_array(), stone))).collect();
        self.streamer.set_blocks(&floor);
        let c = &mut self.camera;
        c.game.mobs = sim::mob::Mobs::new(5);
        c.game.mobs.set_hooks(crate::hooks::shared());
        c.game.mobs.freeze = true;
        // (种类, 幼体, 哪一排, 标记, 颜色, 低头吃草)；颜色 14 是红，11 是蓝
        let mut list: Vec<(Kind, bool, f64, u32, u8, u8)> = Vec::new();
        for (z, baby) in [(8.0, false), (5.5, true)] {
            list.extend(crate::vanilla_mobs::KINDS.map(|k| (k, baby, z, 0, 0, 0)));
        }
        list.extend([
            (Kind::Sheep, false, 3.0, 0, 14, 0),
            (Kind::Sheep, false, 3.0, SHEARED, 11, 20),
            (Kind::Wolf, false, 3.0, TAME | SIT, 14, 0),
            (Kind::Fox, false, 3.0, SIT, 0, 0),
            (Kind::Fox, false, 3.0, SLEEP, 0, 0),
            (Kind::Cat, false, 3.0, TAME | SIT, 11, 0),
            (Kind::Cat, false, 3.0, TAME | LIE, 14, 0),
        ]);
        for (i, (k, baby, z, flags, color, eat)) in list.into_iter().enumerate() {
            let id = c.game.mobs.spawn(k, at + DVec3::new(4.8 - (i % 7) as f64 * 1.6, 0.0, z), baby, false);
            let n = c.game.mobs.find(id).expect("刚放的");
            let m = &mut c.game.mobs.list[n];
            (m.on_ground, m.color, m.eat) = (true, color, eat);
            m.flags |= flags;
            (m.yaw, m.yaw_o, m.head, m.head_o) = (150.0, 150.0, 150.0, 150.0);
        }
        aim(c, at + DVec3::new(0.0, 1.5, -1.5), at + DVec3::new(0.0, 0.4, 5.0));
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
    }

    /// `entities-play:<tab|egg|tempt|hit>` 开头：清空物品栏，放好要用的东西。
    pub(crate) fn entities_play_start(&mut self, mode: &str) {
        let mut errors = 0;
        let c = &mut self.camera;
        c.game.inv.items = [const { None }; 36];
        c.game.inv.offhand = None;
        c.game.drops.list.clear();
        let give: &[(&str, u8)] = match mode {
            "tab" | "egg" => &[("waddles:adelie_penguin_spawn_egg", 2)],
            // follow：只到跟过来为止（`bridge-play:penguin-tempt`，见 bridge_penguin.rs）
            "tempt" | "follow" => &[("cod", 8)],
            "hit" => &[("iron_sword", 1)],
            _ => {
                eprintln!("企鹅试玩：不认得步骤 {mode}（只有 tab、egg、tempt、hit）");
                errors += 1;
                &[]
            }
        };
        for (i, &(n, k)) in give.iter().enumerate() {
            c.game.inv.items[i] = sim::item::Stack::named(n, k);
            if c.game.inv.items[i].is_none() {
                eprintln!("企鹅试玩：没有物品 {n}（waddles 没装？）");
                errors += 1;
            }
        }
        if Kind::named(PENGUIN).is_none() {
            eprintln!("企鹅试玩：没有生物种类 {PENGUIN}（waddles 没装？）");
            errors += 1;
        }
        c.game.inv.selected = 0;
        c.game.player.set_mode(if matches!(mode, "tab" | "egg") { GameMode::Creative } else { GameMode::Survival });
        c.game.player.flying = false;
        self.ent_play = Some(EntPlay { mode: mode.to_string(), start: None, last: u64::MAX, ids: Vec::new(), step: 0, next: 0, note: Vec::new(), errors, shot: false });
    }

    /// 每帧调：刻数变了就走一步。
    pub(crate) fn entities_play(&mut self) {
        let Some(mut p) = self.ent_play.take() else { return };
        let t = self.camera.game.ticks;
        if t != p.last && self.load_done.is_some() {
            p.last = t;
            self.entities_play_tick(&mut p, t);
        }
        self.ent_play = Some(p);
    }

    fn penguins(&self) -> Vec<(u32, DVec3, bool, f32, u8)> {
        let k = Kind::named(PENGUIN);
        self.camera.game.mobs.list.iter().filter(|m| Some(m.kind) == k).map(|m| (m.id, m.pos, m.baby(), m.health, m.death)).collect()
    }

    fn penguin(&self, id: u32) -> Option<(DVec3, bool, f32, u8)> {
        self.penguins().into_iter().find(|q| q.0 == id).map(|q| (q.1, q.2, q.3, q.4))
    }

    fn entities_play_tick(&mut self, p: &mut EntPlay, t: u64) {
        let start = *p.start.get_or_insert(t);
        if p.shot || t < p.next {
            return;
        }
        let Some(k) = Kind::named(PENGUIN) else { return self.entities_finish(p) };
        let ground = DVec3::new(0.5, 64.0, 0.5);
        match (p.mode.as_str(), p.step) {
            // 刷怪蛋页：和 `--ui-test creative9` 一样打开，鼠标停在企鹅蛋那一格（看提示框里的名字）
            ("tab", 0) => {
                self.open_inventory();
                if let Some(g) = self.gui.as_mut()
                    && let Some(sc) = g.screen.as_mut()
                {
                    let all = crate::gui::screen::Tab::all();
                    sc.tab = all[9.min(all.len() - 1)];
                    sc.page = 0;
                    let tab = &world::blocks::reg().tabs[9];
                    let items = &world::blocks::reg().items;
                    match tab.iter().position(|&i| items.get(i as usize).is_some_and(|it| it.name == "waddles:adelie_penguin_spawn_egg")) {
                        Some(i) => {
                            let (gw, gh) = g.size;
                            g.mouse = ((gw - 195.0) / 2.0 + 9.0 + (i % 9) as f32 * 18.0 + 8.0, (gh - 136.0) / 2.0 + 18.0 + (i / 9) as f32 * 18.0 + 8.0);
                            p.note.push(format!("企鹅蛋在刷怪蛋页第 {} 格（共 {} 格）", i + 1, tab.len()));
                        }
                        None => {
                            eprintln!("企鹅试玩：刷怪蛋页里没有企鹅蛋");
                            p.errors += 1;
                        }
                    }
                }
                (p.step, p.next) = (1, t + 20);
            }
            ("tab", _) => self.entities_finish(p),
            // 对着草方块的顶面正中右键
            ("egg", 0) => {
                aim(&mut self.camera, ground + DVec3::new(0.0, 0.0, -3.0), ground + DVec3::new(0.0, -0.01, 0.0));
                click(&mut self.camera, Act::Use);
                (p.step, p.next) = (1, t + 40);
            }
            ("egg", _) => {
                let all = self.penguins();
                p.note.push(format!("放出来的企鹅 {} 只：{:?}", all.len(), all.iter().map(|q| format!("({:.1},{:.1},{:.1}) 幼体 {} 血 {}", q.1.x, q.1.y, q.1.z, q.2, q.3)).collect::<Vec<_>>()));
                if all.len() != 1 || all[0].2 || all[0].3 != 8.0 {
                    eprintln!("企鹅试玩：右键以后应该正好有一只血量 8 的成体企鹅");
                    p.errors += 1;
                }
                aim(&mut self.camera, ground + DVec3::new(2.0, 0.0, -2.5), ground + DVec3::new(0.0, 0.4, 0.0));
                self.entities_finish(p);
            }
            // 两只企鹅在 7 格外，玩家拿着鳕鱼站着等它们过来
            ("tempt" | "follow", 0) => {
                aim(&mut self.camera, ground, ground + DVec3::new(0.0, 0.0, 7.0));
                for x in [-1.0, 1.0] {
                    p.ids.push(self.camera.game.mobs.spawn(k, ground + DVec3::new(x, 0.0, 7.0), false, false));
                }
                (p.step, p.next) = (1, t + 200);
            }
            ("tempt" | "follow", 1) => {
                let me = self.camera.game.player.pos;
                let d: Vec<f64> = p.ids.iter().filter_map(|&id| self.penguin(id)).map(|q| q.0.distance(me)).collect();
                p.note.push(format!("拿着鳕鱼等 200 刻后两只企鹅离玩家 {:?} 格", d.iter().map(|x| format!("{x:.1}")).collect::<Vec<_>>()));
                if d.len() != 2 || d.iter().any(|&x| x > 3.5) {
                    eprintln!("企鹅试玩：企鹅没跟过来");
                    p.errors += 1;
                }
                if p.mode == "follow" {
                    return self.entities_finish(p);
                }
                (p.step, p.next) = (2, t);
            }
            // 对准一只喂一条（站在它南边 1.5 格）
            ("tempt", s @ (2 | 3)) => {
                if let Some((at, ..)) = self.penguin(p.ids[s as usize - 2]) {
                    aim(&mut self.camera, at + DVec3::new(0.0, 0.0, -1.5), at + DVec3::new(0.0, 0.4, 0.0));
                    click(&mut self.camera, Act::Use);
                }
                (p.step, p.next) = (s + 1, t + 5);
            }
            // 等小企鹅出生（最多 600 刻）
            ("tempt", 4) => {
                let babies = self.penguins().iter().filter(|q| q.2).count();
                if babies > 0 || t > start + 900 {
                    p.note.push(format!("小企鹅 {babies} 只，鳕鱼剩 {}", self.camera.game.inv.items[0].clone().map_or(0, |s| s.count)));
                    if babies == 0 {
                        eprintln!("企鹅试玩：喂了两只，没生出小企鹅");
                        p.errors += 1;
                    }
                    // 刚生出来在亲代脚下、整个藏在大的身子里，拿着鳕鱼的人又站在旁边，谁都不动：
                    // 玩家退开 5 格，它们跟过来的路上互相挤开，再截图
                    if let Some(b) = self.penguins().into_iter().find(|q| q.2) {
                        aim(&mut self.camera, b.1 + DVec3::new(0.0, 0.0, -5.0), b.1 + DVec3::new(0.0, 0.3, 0.0));
                    }
                    (p.step, p.next) = (5, t + 120);
                }
            }
            // 截图前对准小企鹅和两只大的之间：从侧面看，小的和大的并排、谁也挡不住谁
            ("tempt", 5) => {
                let all = self.penguins();
                if let Some(b) = all.iter().find(|q| q.2) {
                    let adults: Vec<DVec3> = all.iter().filter(|q| !q.2).map(|q| q.1).collect();
                    let mid = adults.iter().copied().sum::<DVec3>() / adults.len().max(1) as f64;
                    let mut away = DVec3::new(b.1.x - mid.x, 0.0, b.1.z - mid.z);
                    away = if adults.is_empty() || away.length() < 0.1 { DVec3::new(0.0, 0.0, -1.0) } else { away.normalize() };
                    p.note.push(format!("截图时小企鹅在 ({:.1},{:.1})，大的在 {:?}", b.1.x, b.1.z, adults.iter().map(|a| format!("({:.1},{:.1})", a.x, a.z)).collect::<Vec<_>>()));
                    let side = DVec3::new(-away.z, 0.0, away.x);
                    let center = (b.1 + mid) * 0.5;
                    // 刚生出来的小企鹅贴着大的，平着看会被挡住：站高 2.5 格往下看（截图就在下一帧，来不及掉下去）
                    aim(&mut self.camera, center + side * 3.0 + DVec3::Y * 2.5, center + DVec3::new(0.0, 0.3, 0.0));
                }
                self.entities_finish(p);
            }
            ("tempt", _) => self.entities_finish(p),
            // 打一下，看它跑多远
            ("hit", 0) => {
                p.ids.push(self.camera.game.mobs.spawn(k, ground + DVec3::new(0.0, 0.0, 2.0), false, false));
                (p.step, p.next) = (1, t + 20);
            }
            ("hit", 1) => {
                if let Some((at, ..)) = self.penguin(p.ids[0]) {
                    aim(&mut self.camera, at + DVec3::new(0.0, 0.0, -2.0), at + DVec3::new(0.0, 0.4, 0.0));
                    p.note.push(format!("打之前在 ({:.1},{:.1})", at.x, at.z));
                    click(&mut self.camera, Act::Attack);
                }
                (p.step, p.next) = (2, t + 40);
            }
            ("hit", 2) => {
                if let Some((at, _, hp, _)) = self.penguin(p.ids[0]) {
                    p.note.push(format!("打一下 40 刻后在 ({:.1},{:.1})，血 {hp}", at.x, at.z));
                }
                (p.step, p.next) = (3, t);
            }
            // 每刻看一眼，每 15 刻追上去打一下，直到它倒下（倒下 20 刻后就变成烟了，要每刻看才赶得上）
            ("hit", 3) => match self.penguin(p.ids[0]) {
                // 倒下了：对准它现在的位置（挨打以后还在跑），过几刻正倒着时截图
                Some((at, _, _, d)) if d > 0 => {
                    aim(&mut self.camera, at + DVec3::new(1.5, 0.0, -2.0), at + DVec3::new(0.0, 0.2, 0.0));
                    p.note.push(format!("倒下了，在 ({:.1},{:.1})", at.x, at.z));
                    (p.step, p.next) = (4, t + 3);
                }
                Some((at, ..)) if t < start + 600 => {
                    if (t - start) % 15 == 0 {
                        aim(&mut self.camera, at + DVec3::new(0.0, 0.0, -2.0), at + DVec3::new(0.0, 0.4, 0.0));
                        click(&mut self.camera, Act::Attack);
                    }
                    p.next = t + 1;
                }
                _ => {
                    eprintln!("企鹅试玩：打了 600 刻没打死（或者企鹅不见了）");
                    p.errors += 1;
                    (p.step, p.next) = (4, t);
                }
            },
            ("hit", 4) => {
                // 正在倒下时截图；掉落物这时已经掉出来了
                let r = world::blocks::reg();
                p.note.push(format!("地上的掉落物 {} 个：{:?}", self.camera.game.drops.list.len(), self.camera.game.drops.list.iter().map(|it| r.full_id(it.stack.id)).collect::<Vec<_>>()));
                if !self.camera.game.drops.list.is_empty() {
                    eprintln!("企鹅试玩：企鹅死了不该掉东西");
                    p.errors += 1;
                }
                self.entities_finish(p);
            }
            _ => self.entities_finish(p),
        }
    }

    fn entities_finish(&mut self, p: &mut EntPlay) {
        for n in &p.note {
            println!("企鹅试玩 {}：{n}", p.mode);
        }
        println!("企鹅试玩 {} 做完，出错 {} 处", p.mode, p.errors);
        p.shot = true;
        self.renderer.as_mut().unwrap().want_shot();
    }
}
