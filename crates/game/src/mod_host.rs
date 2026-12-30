//! 模组指令的宿主（openspec 变更 ftb-essentials-mod，design.md D2）：给指令看的服务端视图、执行一行、落实传送和开菜单。

use crate::Game;
use crate::access::{EditWorld, Sight, edit};
use crate::menu::HERE;
use crate::state::Out;
use glam::IVec3;
use sim::commands::Outcome;
use sim::hooks::command::{CONSOLE_NAME, CommandError, CommandSource, Feedback, PermissionLevel, Who};
use sim::hooks::server::{ServerView, VanillaMenu};
use sim::hooks::{Cmd, Ctx};
use sim::item::Slot;
use sim::uses::Menu;
use world::blocks::{flag, reg};

/// 指令执行期间看到的服务端。
struct Server<'a, W> {
    inv: &'a crate::inventory::Inventory,
    w: &'a W,
    spawn: (IVec3, f32),
    respawn: Option<(IVec3, f32)>,
    view_distance: i32,
}

impl<W: EditWorld> ServerView for Server<'_, W> {
    fn item(&self, slot: usize) -> Slot {
        match slot {
            0..36 => self.inv.items[slot].clone(),
            36..40 => self.inv.armor[slot - 36].clone(),
            40 => self.inv.offhand.clone(),
            _ => None,
        }
    }
    fn selected(&self) -> usize {
        self.inv.selected
    }
    fn shared_spawn(&self) -> (IVec3, f32) {
        self.spawn
    }
    fn respawn_position(&self) -> Option<(IVec3, f32)> {
        self.respawn
    }
    fn view_distance(&self) -> i32 {
        self.view_distance
    }
    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        if !self.w.column_loaded(x, z) {
            let g = *self.w.terrain()?.grounds(x, z, 1, 1)?.first()?;
            return Some(g.top.max(g.water) + 1);
        }
        let blocks = |y: i32| {
            let id = self.w.block(x, y, z);
            let s = reg().state(id);
            (s.flag(flag::BLOCKS_MOTION) || s.fluid != 0) && !world::lod::is_leaf(id)
        };
        let h = self.w.height();
        let top = self.w.roof(x, z).clamp(h.min_y(), h.end());
        Some((h.min_y()..top).rev().find(|&y| blocks(y)).map_or(h.min_y(), |y| y + 1))
    }
    fn biome_is(&self, p: IVec3, name: &str) -> bool {
        self.w.is_biome(p, name).unwrap_or(false)
    }
}

impl Game {
    /// 世界出生点那一格和朝向；没定过的是原点那一列的地面（同 `Host::spawn_point`）。
    fn shared_spawn(&self, w: &impl EditWorld) -> (IVec3, f32) {
        let at = self.world_spawn.unwrap_or_else(|| IVec3::new(0, if w.column_loaded(0, 0) { w.roof(0, 0) } else { 64 }, 0));
        (at, self.world_spawn_angle[0])
    }

    /// 执行一行模组指令（不带 `/`）：`console` = 控制台发的，不然是换在上面的玩家。对选到的玩家做的逐个换成他再跑。
    pub(crate) fn run_mod(&mut self, cmd: &str, w: &mut impl EditWorld, console: bool) -> Outcome {
        let level = if console { PermissionLevel::Owners } else { self.command_level() };
        let hooks = self.lv.hooks.clone();
        let who = hooks.commands().and_then(|d| {
            let actor = crate::bus::actor(&self.player, &self.inv);
            let source = CommandSource { name: &self.cmd.me.name, dimension: self.lv.dimension, ..CommandSource::new(&actor, level) };
            d.targets(cmd, &source)
        });
        let Some(who) = who else { return self.run_mod_once(cmd, w, level, !console) };
        let mut all = Outcome::default();
        for id in self.pick(&who, console, w) {
            let Some(one) = self.as_player(id, |g| g.run_mod_once(cmd, w, level, true)) else { continue };
            all.results.extend(one.results);
            all.feedback.extend(one.feedback);
            // 原件一个人出错就整条停下，前面做了的留着
            if one.error.is_some() {
                all.error = one.error;
                break;
            }
        }
        if all.results.is_empty() && all.error.is_none() {
            let e = CommandError::no_player();
            all.feedback.push(Feedback::Failure(e.message.clone()));
            all.error = Some(e);
        }
        all
    }

    /// 玩家参数选到在场的哪几个，按进来的先后。选择器里只有 `@a` 选得到死着的（`EntitySelectorParser`）。
    fn pick(&mut self, who: &Who, console: bool, w: &impl EditWorld) -> Vec<u32> {
        let order = self.join_order();
        let alive: Vec<u32> = order.iter().copied().filter(|id| self.body_of(*id).is_some_and(|p| p.alive())).collect();
        match who {
            Who::Name(name) => self.people().filter(|p| p.me.name.eq_ignore_ascii_case(name)).map(|p| p.id).collect(),
            Who::Me => (!console).then_some(self.id).into_iter().collect(),
            Who::All => order,
            Who::Random if alive.is_empty() => Vec::new(),
            Who::Random => vec![alive[self.lv.int(alive.len() as i32) as usize]],
            Who::Nearest => {
                let from = if console { self.shared_spawn(w).0.as_dvec3() } else { self.player.pos };
                let far = |id: &u32| self.body_of(*id).map_or(f64::MAX, |p| p.pos.distance_squared(from));
                alive.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).into_iter().collect()
            }
        }
    }

    /// 换在上面的玩家跑一行；`player` 是 false 时没有执行者（控制台）。交出的命令、改世界的几步都当场做完才返回。
    fn run_mod_once(&mut self, cmd: &str, w: &mut impl EditWorld, level: PermissionLevel, player: bool) -> Outcome {
        let hooks = self.lv.hooks.clone();
        let Some(d) = hooks.commands() else { return Outcome::default() };
        let (out, cmds) = {
            let server = Server { inv: &self.inv, w: &*w, spawn: self.shared_spawn(w), respawn: self.spawn, view_distance: self.client.view_distance };
            let actor = crate::bus::actor(&self.player, &self.inv);
            let actor = player.then_some(&actor);
            let name = if player { self.cmd.me.name.as_str() } else { CONSOLE_NAME };
            let source = CommandSource { actor, name, level, server: &server, level_data: None, server_data: None, dimension: self.lv.dimension };
            self.lv.with_ctx(&Sight(&*w), actor, |ctx: &mut Ctx| d.execute(cmd, &source, ctx))
        };
        self.run_cmds(cmds, w);
        let mut feedback = out.feedback;
        for step in out.steps {
            let (r, cmds) = edit(w, &mut self.lv, |e| step.run(e));
            match r {
                Ok(lines) => feedback.extend(lines.into_iter().map(Feedback::Success)),
                Err(e) => feedback.push(Feedback::Failure(e.message)),
            }
            self.run_cmds(cmds, w);
        }
        let results = vec![out.result.as_ref().map_or((false, 0), |n| (true, *n))];
        Outcome { error: out.result.err(), results, feedback }
    }

    fn run_cmds(&mut self, cmds: Vec<Cmd>, w: &mut impl EditWorld) {
        crate::bus::apply(cmds, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        self.answer(w);
    }

    /// 落实模组要的传送和菜单（`Level::asks`）。
    pub(crate) fn answer(&mut self, w: &mut impl EditWorld) {
        if let Some(menu) = self.lv.open.take() {
            let p = menu.pos();
            let state = w.block(p.x, p.y, p.z);
            self.open_menu(menu, state, w);
            self.out.push(Out::Open { menu, state, label: None });
        }
        for c in std::mem::take(&mut self.lv.asks) {
            match c {
                Cmd::Teleport { pos, rot } => {
                    self.teleport(pos.x, Some(pos.y), pos.z);
                    // 落在说好的地方：不找空地、不往上挪
                    self.settle = false;
                    if let Some([yaw, pitch]) = rot {
                        let p = &mut self.player;
                        (p.y_rot, p.x_rot, p.y_body_rot, p.y_body_rot_o) = (yaw, pitch.clamp(-90.0, 90.0), yaw, yaw);
                    }
                }
                Cmd::OpenMenu { menu, title } => {
                    let (menu, block) = match menu {
                        VanillaMenu::Crafting => (Menu::Craft(HERE), "crafting_table"),
                        VanillaMenu::Anvil => (Menu::Anvil(HERE), "anvil"),
                        VanillaMenu::Stonecutter => (Menu::Cutter(HERE), "stonecutter"),
                        VanillaMenu::EnderChest => (Menu::Ender(HERE), "ender_chest"),
                        VanillaMenu::Generic9x4 => (Menu::Chest(HERE, None), "chest"),
                    };
                    let Some(state) = world::id_of(block) else { continue };
                    self.open_menu(menu, state, w);
                    self.menu.label.clone_from(&title);
                    self.out.push(Out::Open { menu, state, label: title });
                }
                Cmd::Overlay(t) => self.hands_on.note = Some(t),
                Cmd::EditMobs(step) => self.edit_mobs(&step, w),
                Cmd::To(who, c) => {
                    self.as_player(who, |g| g.run_cmds(vec![*c], w));
                }
                _ => {}
            }
        }
    }

    /// 模组连着生物一起改的一步（pointblank-mod）。
    fn edit_mobs(&mut self, step: &sim::hooks::MobStep, w: &mut impl EditWorld) {
        let mut items = crate::bus::items_of(&self.inv);
        let (past, who) = (&self.past, self.id);
        let past = |id: u32, seen: f64| past.seen_by(who, seen)?.of(id);
        let cmds = {
            let (id, player, mobs) = (self.id, &self.player, &mut self.mobs);
            let mut others = crate::rivals::Rivals { me: self.id, name: &self.cmd.me.name, weapon: None, others: &mut self.others };
            let (vehicle, view_distance) = (self.ride, self.client.view_distance);
            edit(w, &mut self.lv, |edits| {
                let mut cx = sim::hooks::MobsCx { edits, mobs, id, player, others: &mut others, items: &mut items, vehicle, view_distance, past: &past, cmds: Vec::new() };
                step.run(&mut cx);
                cx.cmds
            })
        };
        crate::bus::put_items(&mut self.inv, items);
        self.run_cmds(cmds, w);
    }

    /// 世界每刻的末尾，模组的那一份。
    pub(crate) fn mod_level_tick(&mut self, w: &mut impl EditWorld) {
        if !self.lv.hooks.has_level_ticks() {
            return;
        }
        let hooks = self.lv.hooks.clone();
        let mobs = &mut self.mobs;
        let mut players = crate::rivals::Everyone { me: self.present.then_some((self.id, self.cmd.me.name.as_str(), &mut self.player)), others: &mut self.others };
        edit(w, &mut self.lv, |edits| {
            let mut ev = sim::hooks::LevelTick { edits, mobs, players: &mut players, cmds: Vec::new() };
            hooks.fire_level_tick(&mut ev);
            let cmds = ev.cmds;
            edits.run(cmds);
        });
    }

    /// 走到一刻里的 `at`：告诉听着的模组，它们对玩家做的事马上执行。
    pub(crate) fn moment(&mut self, at: sim::hooks::Moment, w: &mut impl EditWorld) {
        if !self.lv.hooks.has_moments() {
            return;
        }
        self.show_people();
        let hooks = self.lv.hooks.clone();
        let mobs = &mut self.mobs;
        let mut players = crate::rivals::Everyone { me: self.present.then_some((self.id, self.cmd.me.name.as_str(), &mut self.player)), others: &mut self.others };
        let cmds = edit(w, &mut self.lv, |edits| {
            let mut cx = sim::hooks::TaskCx { edits, mobs, players: &mut players, cmds: Vec::new() };
            hooks.fire_moment(at, &mut cx);
            cx.cmds
        });
        for (who, c) in cmds {
            // 已经走了的人不作用
            self.as_player(who, |g| g.run_cmds(vec![c], w));
        }
    }

    /// 两刻之间办模组排着的事，照 `MinecraftServer.waitUntilNextTick` 里的 `runAllTasks`：一件一件办，到 `deadline` 为止；
    /// 排得太久的过了也办。返回办了没有。没有排着的时候只问一个标志。
    pub fn run_mod_tasks(&mut self, w: &mut impl EditWorld, deadline: std::time::Instant) -> bool {
        self.run_some_tasks(w, deadline, usize::MAX)
    }

    /// 刚走完一刻，排着的事办到什么时候：再忙也留一刻的时长，下一刻的点 `next` 更晚就到那时；冲刺时不留
    /// （`MinecraftServer.delayedTasksMaxNextTickTimeNanos`）。
    pub fn tasks_until(&self, next: std::time::Instant) -> std::time::Instant {
        let (now, rate) = (std::time::Instant::now(), &self.lv.tick);
        if rate.is_sprinting() { now } else { next.max(now + std::time::Duration::from_secs_f32(1.0 / rate.rate())) }
    }

    /// 要关世界了：办完这时候排着的，办的时候新排的不管（`IntegratedServer.halt` 的 `executeBlocking` 排在它们后面）。
    pub fn finish_mod_tasks(&mut self, w: &mut impl EditWorld) {
        let waiting = self.lv.hooks.tasks().map_or(0, |t| t.waiting());
        self.run_some_tasks(w, std::time::Instant::now() + std::time::Duration::from_secs(3600), waiting);
    }

    fn run_some_tasks(&mut self, w: &mut impl EditWorld, deadline: std::time::Instant, most: usize) -> bool {
        let Some(tasks) = self.lv.hooks.tasks().cloned() else { return false };
        let (mut any, mut left) = (false, most);
        while left > 0 && tasks.pending() {
            left -= 1;
            // 前一件可能刚改过谁
            self.show_people();
            let mobs = &mut self.mobs;
            let mut players = crate::rivals::Everyone { me: self.present.then_some((self.id, self.cmd.me.name.as_str(), &mut self.player)), others: &mut self.others };
            let (ran, cmds) = edit(w, &mut self.lv, |edits| {
                let mut cx = sim::hooks::TaskCx { edits, mobs, players: &mut players, cmds: Vec::new() };
                let ran = tasks.run_one(&mut cx, deadline);
                (ran, cx.cmds)
            });
            if !ran {
                break;
            }
            any = true;
            for (who, c) in cmds {
                // 已经走了的人不作用
                self.as_player(who, |g| g.run_cmds(vec![c], w));
            }
        }
        any
    }

    /// 输入一行指令时，模组指令的候选。
    pub fn suggest_mod(&self, input: &str) -> Vec<String> {
        self.with_mod_source(|d, source| d.suggest(input, source)).unwrap_or_default()
    }

    /// 把模组指令加进要发给客户端的命令树。
    pub(crate) fn share_mod(&self, out: &mut sim::commands::share::SharedTree) {
        self.with_mod_source(|d, source| d.share(source, out));
    }

    /// 没有模组指令时是 None。
    fn with_mod_source<R>(&self, f: impl FnOnce(&sim::hooks::command::CommandDispatcher, &CommandSource) -> R) -> Option<R> {
        let d = self.lv.hooks.commands()?;
        let actor = crate::bus::actor(&self.player, &self.inv);
        Some(f(d, &CommandSource { name: &self.cmd.me.name, level_data: Some(&self.lv.attachments), server_data: Some(&self.lv.shared.attachments), dimension: self.lv.dimension, ..CommandSource::new(&actor, self.command_level()) }))
    }

    /// 模组指令的用法：(名字, 用法)。
    pub(crate) fn mod_usage(&self, level: PermissionLevel) -> Vec<(String, String)> {
        let Some(d) = self.lv.hooks.commands() else { return Vec::new() };
        let actor = crate::bus::actor(&self.player, &self.inv);
        d.usage(&CommandSource { name: &self.cmd.me.name, dimension: self.lv.dimension, ..CommandSource::new(&actor, level) })
    }
}
