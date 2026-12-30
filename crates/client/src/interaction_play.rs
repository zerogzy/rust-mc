//! 交互试玩（`--ui-test interaction-play:<carry|hit|toss>`，openspec 变更 mod-interaction-events 2.3）：走玩家真实的输入
//! （`Controller::act` 按键、`App::do_act` 丢弃键），端到端验"不装模组时行为不变"：
//!
//! - `carry`（要带 `--mods carryon`，默认不装）：潜行空手右键箱子搬起来，转身，右键放下；放下后打印那个箱子里的东西。潜行和 Carry On 的按键经
//!   `App::bind_event` 按下松开，和真实键盘一样。
//! - `hit`：生存模式空手打一只羊一下，打印羊挨打前后的血量和位置。
//! - `toss`：主手 5 个圆石，按一次丢弃键，等捡起延迟过了往前走，把它捡回来；打印物品栏里的圆石数和地上的掉落物。
//!
//! `--ui-test config-commands:<hint|place|clear>`（mod-config-commands 8.2，要带 `--mods carryon`）也走这里，字逐个打进聊天框：
//! - `hint`：打开聊天栏输入 `/carryon `，留着补全截图。
//! - `place`、`clear`：照 `carry` 搬起箱子，再发 `/carryon place`（箱子和里面的东西放在身边）、`/carryon clear`（东西没了）。
//!
//! 每一步之间等几刻；做完打印结果、截一张图。配 `--out` 时截完退出，出过错（步骤名不认得、没搬起来、羊没掉血、没捡回来）
//! 退出码是 1。写法照窗户试玩（`main.rs` 的 `windows_play_start`）。

use crate::App;
use crate::camera::Controller;
use crate::options::Act;
use glam::{DVec3, IVec3};
use sim::player::GameMode;

/// 交互试玩的进度。
pub(crate) struct Play {
    what: What,
    /// 第几步（每步之间等 `WAIT` 刻）。
    step: u32,
    /// 上次走的是第几刻（一刻只走一次）。
    last: u64,
    /// 下一步在第几刻走。
    next: u64,
    /// 羊的编号和挨打前的 (血量, 位置)。
    sheep: Option<(u32, f32, DVec3)>,
    /// 已经要过截图了。
    shot: bool,
    /// 出了几处错；配 `--out` 截完图时不是 0 就以退出码 1 退出。
    pub(crate) errors: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum What {
    Carry,
    Hit,
    Toss,
    Hint,
    Place,
    Clear,
    /// 步骤名不认得：第一步就截图（退出码 1）。
    Bad,
}

/// 两步之间等几刻。
const WAIT: u64 = 10;
/// 箱子放在哪、放下时对着哪一格的顶面。搬运够得着的距离是 Carry On 配置里的 `maxDistance`（默认 2.5 格，从玩家脚下量到方块中心），
/// 玩家站在 (0.5, 64, 0.5)，箱子中心离它 2.06 格。
const CHEST: IVec3 = IVec3::new(0, 64, 2);
const DOWN_ON: IVec3 = IVec3::new(0, 63, -2);

/// 玩家站到 `stand`，看向 `target`（原版约定：yaw 0 朝 +z、-90 朝 +x，pitch 正数往下）。
fn aim(c: &mut Controller, stand: DVec3, target: DVec3) {
    c.game.player.pos = stand;
    c.game.player.old_pos = stand;
    look(c, target);
}

/// 原地看向 `target`。
fn look(c: &mut Controller, target: DVec3) {
    let d = target - (c.game.player.pos + DVec3::Y * c.game.player.eye_height_target() as f64);
    c.game.player.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
    c.game.player.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
}

impl App {
    /// 开始交互试玩（见模块说明）。
    pub(crate) fn interaction_play_start(&mut self, step: &str) {
        let what = match step {
            "carry" => What::Carry,
            "hit" => What::Hit,
            "toss" => What::Toss,
            "hint" => What::Hint,
            "place" => What::Place,
            "clear" => What::Clear,
            _ => {
                eprintln!("交互试玩：不认得步骤 {step}（只有 carry、hit、toss、hint、place、clear）");
                self.inter_play = Some(Play { what: What::Bad, step: 0, last: u64::MAX, next: 0, sheep: None, shot: false, errors: 1 });
                return;
            }
        };
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Survival);
        c.game.player.flying = false;
        // 通用准备给的东西、地上的掉落都清掉：要空手
        c.game.inv.items = [const { None }; 36];
        c.game.inv.offhand = None;
        c.game.inv.selected = 0;
        c.game.drops.list.clear();
        aim(c, DVec3::new(0.5, 64.0, 0.5), DVec3::new(0.5, 64.5, 3.5));
        self.inter_play = Some(Play { what, step: 0, last: u64::MAX, next: 0, sheep: None, shot: false, errors: 0 });
    }

    /// 交互试玩每刻走一步。
    pub(crate) fn interaction_play(&mut self) {
        let Some(mut p) = self.inter_play.take() else { return };
        let t = self.camera.game.ticks;
        if t != p.last {
            p.last = t;
            if t >= p.next {
                p.next = t + WAIT;
                self.interaction_play_step(&mut p);
                p.step = p.step.saturating_add(1);
            }
        }
        self.inter_play = Some(p);
    }

    /// 按住 / 松开搬起要用的键，走真实键盘同一条路（`App::bind_event`：先 `modkeys::on_input` 改模组按键按没按着，
    /// 再 `Controller::act`）。按的是潜行键的绑定，加上 Carry On 的按键 `key.carry.desc` 的绑定（默认都是左 Shift，
    /// 同一个键只按一次）。搬起时看的是 Carry On 的键（mod-client-render D7），解绑了才看潜行。
    fn hold_carry_keys(&mut self, down: bool) {
        let mut binds = vec![self.options.bind(Act::Sneak)];
        let carry = modapi::client::ClientContent::of(&self.camera.game.lv.hooks).keys().iter().find(|k| k.name() == "key.carry.desc").map(|k| crate::modkeys::bind_of(&self.options, k));
        if let Some(b) = carry
            && b != crate::options::Bind::None
            && !binds.contains(&b)
        {
            binds.push(b);
        }
        for b in binds {
            self.bind_event(b, down, false);
        }
    }

    /// 按指令键打开聊天栏，把 `text` 逐个字打进去（开头的 `/` 指令键已经打好）；`send` 时按回车发出去。
    pub(crate) fn type_command(&mut self, text: &str, send: bool) {
        self.type_line(Act::Command, text, send);
    }

    /// 按聊天键打开聊天栏，把 `text` 打进去发出去。
    pub(crate) fn type_chat(&mut self, text: &str) {
        self.type_line(Act::Chat, text, true);
    }

    fn type_line(&mut self, open: Act, text: &str, send: bool) {
        use winit::keyboard::KeyCode;
        self.do_act(open);
        let Some(g) = self.gui.as_mut() else { return };
        let c = &self.camera;
        let names = |b: &str| crate::commands::hints(b, c);
        for ch in text.chars() {
            g.chat.key(KeyCode::KeyA, Some(ch.encode_utf8(&mut [0; 4])), false, false, &mut || None, &names);
        }
        if send && let crate::gui::chat::Said::Send(line) = g.chat.key(KeyCode::Enter, None, false, false, &mut || None, &names) {
            self.say_line(&line);
        }
    }

    fn interaction_play_step(&mut self, p: &mut Play) {
        let r = world::blocks::reg();
        match (p.what, p.step) {
            // ---- 指令 ----
            (What::Hint, 0) => {
                self.type_command("carryon ", false);
                let h = crate::commands::hints("carryon", &self.camera);
                println!("交互试玩 /carryon 的补全 {h:?}");
                if h != ["clear", "debug", "place"] {
                    eprintln!("交互试玩：/carryon 的补全不对");
                    p.errors += 1;
                }
            }
            (What::Hint, 1) => self.inter_play_finish(p),
            (What::Place, 4) => self.type_command("carryon place", true),
            (What::Clear, 4) => self.type_command("carryon clear", true),
            (What::Place | What::Clear, 5) => {
                let chests: Vec<_> = self.camera.game.lv.entities.iter().filter(|(_, b)| b.items.first().cloned().flatten().is_some_and(|s| s.name() == "cobblestone" && s.count == 3)).map(|(q, _)| *q).collect();
                println!("交互试玩 {:?} 以后手上{}，装着圆石的箱子在 {chests:?}", p.what, if self.camera.game.inv.hands.busy { "还搬着" } else { "空了" });
                if self.camera.game.inv.hands.busy || chests.len() != (p.what == What::Place) as usize {
                    eprintln!("交互试玩：指令的结果不对");
                    p.errors += 1;
                }
                self.inter_play_finish(p);
            }
            // ---- 搬箱子 ----
            (What::Carry | What::Place | What::Clear, 0) => {
                let chest = r.default_of("chest").unwrap_or(world::STONE);
                self.streamer.set_blocks(&[(CHEST.to_array(), chest)]);
                let mut be = sim::level::BlockEntity::default();
                be.items = vec![None; 27];
                be.items[0] = sim::item::Stack::named("cobblestone", 3);
                be.items[5] = sim::item::Stack::named("iron_sword", 1);
                self.camera.game.lv.restore(CHEST, sim::level::Kind::Chest, be);
            }
            (What::Carry | What::Place | What::Clear, 1) => {
                look(&mut self.camera, CHEST.as_dvec3() + DVec3::new(0.5, 0.5, 0.0));
                self.hold_carry_keys(true);
            }
            (What::Carry | What::Place | What::Clear, 2) => {
                let c = &mut self.camera;
                c.act(Act::Use, true);
                c.act(Act::Use, false);
            }
            (What::Carry | What::Place | What::Clear, 3) => {
                self.hold_carry_keys(false);
                let c = &mut self.camera;
                if !c.game.inv.hands.busy {
                    eprintln!("交互试玩：潜行空手右键箱子没搬起来");
                    p.errors += 1;
                }
                println!("交互试玩 搬起来以后 {CHEST} 是 {}", self.streamer.block(CHEST.x, CHEST.y, CHEST.z).map_or("没加载".into(), |id| r.full_id(id).to_string()));
            }
            (What::Carry, 4) => {
                // 转身对着身后那格的顶面
                look(&mut self.camera, DOWN_ON.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
            }
            (What::Carry, 5) => {
                let c = &mut self.camera;
                c.act(Act::Use, true);
                c.act(Act::Use, false);
            }
            (What::Carry, 6) => {
                if self.camera.game.inv.hands.busy {
                    eprintln!("交互试玩：右键没放下");
                    p.errors += 1;
                }
                let at = DOWN_ON + IVec3::Y;
                let id = self.streamer.block(at.x, at.y, at.z).unwrap_or(world::AIR);
                println!("交互试玩 放下的 {at} 是 {}", r.full_id(id));
                match self.camera.game.lv.entities.get(&at) {
                    Some(be) => {
                        let items: Vec<String> = be.items.iter().enumerate().filter_map(|(i, s)| s.clone().map(|s| format!("第 {i} 格 {} ×{}", s.name(), s.count))).collect();
                        println!("交互试玩 箱子里 {}", items.join("，"));
                        let ok = be.items.first().cloned().flatten().is_some_and(|s| s.name() == "cobblestone" && s.count == 3) && be.items.get(5).cloned().flatten().is_some_and(|s| s.name() == "iron_sword");
                        if !ok {
                            eprintln!("交互试玩：放下后箱子里的东西不对");
                            p.errors += 1;
                        }
                    }
                    None => {
                        eprintln!("交互试玩：放下的地方没有方块实体");
                        p.errors += 1;
                    }
                }
                look(&mut self.camera, at.as_dvec3() + 0.5);
                self.inter_play_finish(p);
            }
            // ---- 打羊 ----
            (What::Hit, 0) => {
                let c = &mut self.camera;
                let id = c.game.mobs.spawn(sim::mob::Kind::Sheep, DVec3::new(0.5, 64.0, 3.0), false, false);
                if let Some(i) = c.game.mobs.find(id) {
                    p.sheep = Some((id, c.game.mobs.list[i].health, c.game.mobs.list[i].pos));
                }
            }
            (What::Hit, 1) => {
                let c = &mut self.camera;
                if let Some((id, ..)) = p.sheep
                    && let Some(i) = c.game.mobs.find(id)
                {
                    let m = &c.game.mobs.list[i];
                    let center = m.pos + DVec3::Y * (m.height() / 2.0);
                    // 打之前重记一次：羊这几刻可能走了两步；玩家站到羊北边 1.5 格再打（攻击够得着 3 格）
                    p.sheep = Some((id, m.health, m.pos));
                    let stand = DVec3::new(m.pos.x, 64.0, m.pos.z - 1.5);
                    aim(c, stand, center);
                    c.act(Act::Attack, true);
                    c.act(Act::Attack, false);
                }
            }
            (What::Hit, 2) => {
                let c = &self.camera;
                match p.sheep.and_then(|(id, hp, pos)| c.game.mobs.find(id).map(|i| (&c.game.mobs.list[i], hp, pos))) {
                    Some((m, hp, pos)) => {
                        println!("交互试玩 羊 打之前 {hp} 血 在 ({:.2},{:.2},{:.2})，现在 {} 血 在 ({:.2},{:.2},{:.2})", pos.x, pos.y, pos.z, m.health, m.pos.x, m.pos.y, m.pos.z);
                        if m.health >= hp {
                            eprintln!("交互试玩：羊没掉血");
                            p.errors += 1;
                        }
                        if m.pos.with_y(0.0).distance(pos.with_y(0.0)) < 0.05 {
                            eprintln!("交互试玩：羊没被击退");
                            p.errors += 1;
                        }
                    }
                    None => {
                        eprintln!("交互试玩：找不到那只羊");
                        p.errors += 1;
                    }
                }
                self.inter_play_finish(p);
            }
            // ---- 丢和捡 ----
            (What::Toss, 0) => {
                let c = &mut self.camera;
                c.game.inv.items[0] = sim::item::Stack::named("cobblestone", 5);
                look(c, DVec3::new(0.5, 64.0, 4.5));
            }
            (What::Toss, 1) => {
                self.do_act(Act::Drop);
                let n = self.camera.game.inv.items[0].clone().map_or(0, |s| s.count);
                println!("交互试玩 丢完主手剩 {n} 个，地上 {} 个掉落物", self.camera.game.drops.list.len());
                if n != 4 || self.camera.game.drops.list.is_empty() {
                    eprintln!("交互试玩：丢弃键没丢出 1 个");
                    p.errors += 1;
                }
            }
            // 捡起延迟 40 刻：等 4 步再走过去
            (What::Toss, 2..=5) => {}
            (What::Toss, 6) => {
                let c = &mut self.camera;
                if let Some(it) = c.game.drops.list.first() {
                    let target = it.pos;
                    look(c, target);
                    c.game.player.x_rot = 0.0;
                }
                c.act(Act::Forward, true);
            }
            (What::Toss, 7) => {
                self.camera.act(Act::Forward, false);
            }
            (What::Toss, 8) => {
                let n: u32 = self.camera.game.inv.items.iter().flatten().filter(|s| s.name() == "cobblestone").map(|s| s.count as u32).sum();
                println!("交互试玩 走过去以后物品栏里 {n} 个圆石，地上 {} 个掉落物", self.camera.game.drops.list.iter().filter(|it| it.picked.is_none()).count());
                if n != 5 {
                    eprintln!("交互试玩：没捡回来");
                    p.errors += 1;
                }
                self.inter_play_finish(p);
            }
            (What::Bad, _) => self.inter_play_finish(p),
            _ => {}
        }
    }

    /// 做完：打印、截图（只截一次）。
    fn inter_play_finish(&mut self, p: &mut Play) {
        if p.shot {
            return;
        }
        p.shot = true;
        println!("交互试玩 {:?} 做完，出错 {} 处", p.what, p.errors);
        self.renderer.as_mut().unwrap().want_shot();
    }
}
