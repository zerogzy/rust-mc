//! 模组指令的宿主（openspec 变更 ftb-essentials-mod，design.md D2）：给指令看的服务端视图、执行一行、落实传送和开菜单。

use crate::Game;
use crate::access::{EditWorld, Sight, edit};
use crate::command::{RED, Tr, WHITE};
use crate::menu::HERE;
use crate::state::Out;
use glam::IVec3;
use sim::hooks::command::{CommandSource, Feedback, PermissionLevel};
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
            0..36 => self.inv.items[slot],
            36..40 => self.inv.armor[slot - 36],
            40 => self.inv.offhand,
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

    /// 执行一行模组指令（不带 `/`）。交出的命令、改世界的几步都当场做完才返回。
    pub(crate) fn run_mod(&mut self, cmd: &str, w: &mut impl EditWorld, tr: Tr) -> Vec<Feedback> {
        let hooks = self.lv.hooks.clone();
        let Some(d) = hooks.commands() else { return Vec::new() };
        let level = self.command_level();
        let (mut out, cmds) = {
            let server = Server { inv: &self.inv, w: &*w, spawn: self.shared_spawn(w), respawn: self.spawn, view_distance: self.client.view_distance };
            let actor = crate::bus::actor(&self.player, &self.inv);
            let source = CommandSource { actor: &actor, name: &self.cmd.me.name, level, server: &server, level_data: None };
            self.lv.with_ctx(&Sight(&*w), &actor, |ctx: &mut Ctx| d.execute(cmd, &source, ctx, self.inv.carry.as_deref()))
        };
        self.run_cmds(cmds, w, tr);
        for step in std::mem::take(&mut out.steps) {
            let (r, cmds) = edit(w, &mut self.lv, |e| step.run(e));
            match r {
                Ok(lines) => out.feedback.extend(lines.into_iter().map(Feedback::Success)),
                Err(e) => out.feedback.push(Feedback::Failure(e.message)),
            }
            self.run_cmds(cmds, w, tr);
        }
        out.feedback
    }

    fn run_cmds(&mut self, cmds: Vec<Cmd>, w: &mut impl EditWorld, tr: Tr) {
        crate::bus::apply(cmds, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        self.answer_with(w, tr);
    }

    /// 同 [`Self::answer_with`]，标题用权威一侧自己的语言表翻译（每刻里用）。
    pub(crate) fn answer(&mut self, w: &mut impl EditWorld) {
        if self.lv.asks.is_empty() {
            return;
        }
        let words = self.cmd.words.clone();
        self.answer_with(w, &|key, args| crate::command::fill(words.get(key).cloned().unwrap_or_else(|| key.to_string()), args));
    }

    /// 落实模组要的传送和菜单（`Level::asks`）。
    fn answer_with(&mut self, w: &mut impl EditWorld, tr: Tr) {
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
                    self.out.push(Out::Open { menu, state, label: title.map(|t| t.render(tr)) });
                }
                Cmd::Overlay(t) => self.hands_on.note = Some(t.render(tr)),
                _ => {}
            }
        }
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
        Some(f(d, &CommandSource { name: &self.cmd.me.name, level_data: Some(&self.lv.attachments), ..CommandSource::new(&actor, self.command_level()) }))
    }

    /// 模组指令的用法：(名字, 用法)。
    pub(crate) fn mod_usage(&self, level: PermissionLevel) -> Vec<(String, String)> {
        let Some(d) = self.lv.hooks.commands() else { return Vec::new() };
        let actor = crate::bus::actor(&self.player, &self.inv);
        d.usage(&CommandSource { name: &self.cmd.me.name, ..CommandSource::new(&actor, level) })
    }
}

/// 反馈在聊天栏里的颜色：文字自己有颜色就用它的，没有时成功白、失败红。
pub(crate) fn line(f: &Feedback, tr: Tr) -> (String, u32) {
    let (t, plain) = match f {
        Feedback::Success(t) => (t, WHITE),
        Feedback::Failure(t) => (t, RED),
    };
    (t.render(tr), t.outer_color().map_or(plain, |c| 0xFF00_0000 | c))
}
