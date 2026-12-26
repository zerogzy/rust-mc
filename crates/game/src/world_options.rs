//! 「世界选项」在权威一侧怎么生效（openspec 变更 world-options，design.md D1）。
//!
//! 照 26.3 `ServerGamePacketListenerImpl.handle{ChangeDifficulty,LockDifficulty,SetGameRule}`、
//! `IntegratedServer.{setWorldAllowCommands,setWorldGameType,setPersonalGameType,updateGameModeBasedOnPermission}`。
//! 改动：只有一个玩家，就是房主（`isSingleplayerOwner`），难度和锁不看权限；引擎没有极限模式。

use crate::access::EditWorld;
use crate::{Action, Game};
use crate::command::{WHITE, fill};
use sim::gamerules::{Difficulty, GameRules, Rule};
use sim::hooks::command::PermissionLevel;
use sim::player::GameMode;

/// 界面要的现值。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldOptions {
    pub difficulty: Difficulty,
    pub difficulty_locked: bool,
    /// 世界的默认游戏模式。
    pub default_mode: GameMode,
    /// 玩家自己的。
    pub personal_mode: GameMode,
    pub allow_commands: bool,
    /// 玩家现在有没有 2 级权限（`Permissions.COMMANDS_GAMEMASTER`）。
    pub gamemaster: bool,
    /// 对局域网开放着的端口（openspec 变更 open-to-lan）。
    pub lan: Option<u16>,
    pub guest_commands: bool,
    pub force_mode: bool,
    pub rules: GameRules,
}

/// 页面上能改的值（`WorldOptionsScreen` 的 `initial*`、`wanted*`）。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Values {
    pub difficulty: Difficulty,
    pub locked: bool,
    pub default_mode: GameMode,
    pub personal_mode: GameMode,
    pub allow_commands: bool,
    /// 对局域网开放的端口，0 是由系统分配；None 是不开放。
    pub lan: Option<u16>,
    pub guest_commands: bool,
    pub force_mode: bool,
}

impl From<&WorldOptions> for Values {
    fn from(w: &WorldOptions) -> Self {
        Self {
            difficulty: w.difficulty,
            locked: w.difficulty_locked,
            default_mode: w.default_mode,
            personal_mode: w.personal_mode,
            allow_commands: w.allow_commands,
            lan: w.lan,
            guest_commands: w.guest_commands,
            force_mode: w.force_mode,
        }
    }
}

/// 点了应用：打开页面时的值、想要的值。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WorldEdits {
    pub from: Values,
    pub want: Values,
}

impl WorldEdits {
    /// 交给世界（`WorldOptionsScreen.applyChanges`）：只交改了的，次序不能换——关掉"允许命令"会换模式，个人模式在它后面。
    pub fn apply(self, g: &mut Game, w: &mut impl EditWorld) {
        let Self { from, want } = self;
        if want.difficulty != from.difficulty {
            g.act(Action::ChangeDifficulty { difficulty: want.difficulty }, w);
        }
        if want.locked != from.locked {
            g.act(Action::LockDifficulty { locked: true }, w);
        }
        if want.allow_commands != from.allow_commands {
            g.set_world_allow_commands(want.allow_commands);
        }
        if want.force_mode != from.force_mode {
            g.set_force_mode(want.force_mode);
        }
        if want.default_mode != from.default_mode {
            g.set_world_game_type(want.default_mode);
        }
        if want.personal_mode != from.personal_mode {
            g.set_personal_game_type(want.personal_mode);
        }
        if want.guest_commands != from.guest_commands {
            g.set_guest_commands(want.guest_commands);
        }
        if want.lan != from.lan {
            g.change_lan(want.lan);
        }
    }
}

impl Game {
    pub fn world_options(&self) -> WorldOptions {
        WorldOptions {
            difficulty: self.lv.difficulty,
            difficulty_locked: self.lv.difficulty_locked,
            default_mode: self.lv.default_mode,
            personal_mode: self.player.mode,
            allow_commands: self.allow_commands,
            gamemaster: self.is_gamemaster(),
            lan: self.lan.port(),
            guest_commands: self.lan.guest_commands,
            force_mode: self.lan.force_mode,
            rules: self.lv.game_rules.clone(),
        }
    }

    fn is_gamemaster(&self) -> bool {
        self.command_level() >= PermissionLevel::Gamemasters
    }

    /// `MinecraftServer.setDifficulty(difficulty, false)`：锁着时不理。
    pub(crate) fn change_difficulty(&mut self, d: Difficulty) {
        if !self.lv.difficulty_locked {
            self.lv.difficulty = d;
        }
    }

    /// `handleSetGameRule`：没有权限的不理，读不进去的那一条跳过；改成的告诉有权限的玩家。
    pub(crate) fn set_game_rules(&mut self, entries: Vec<(Rule, i32)>) {
        if !self.is_gamemaster() {
            return;
        }
        for (r, v) in entries {
            if self.lv.game_rules.set(r, v) {
                self.say("commands.gamerule.set", &[r.def().id.to_string(), r.text(v)]);
            }
        }
    }

    /// 往聊天栏加一行。
    fn say(&mut self, key: &str, args: &[String]) {
        let words = self.cmd.words.get(key).cloned().unwrap_or_else(|| key.to_string());
        self.cmd.chat.push((fill(words, args), WHITE));
    }

    /// `WorldOptionsScreen.changeMultiplayerScope`：换端口是先关再开。
    fn change_lan(&mut self, port: Option<u16>) {
        if self.unpublish() {
            self.say("menu.multiplayerOptions.publish.stopped", &[]);
        }
        let Some(port) = port else { return };
        match self.publish(port) {
            Some(port) => self.say("menu.multiplayerOptions.publish.started.lan", &[port.to_string()]),
            None => self.say("commands.publish.failed", &[]),
        }
    }

    // ---------------- 只给房主那一侧调的 ----------------

    pub fn set_world_allow_commands(&mut self, allow: bool) {
        self.allow_commands = allow;
        self.update_game_mode_based_on_permission();
    }

    /// 改世界的默认游戏模式。
    pub fn set_world_game_type(&mut self, mode: GameMode) {
        self.lv.default_mode = mode;
        self.update_game_mode_based_on_permission();
    }

    pub fn set_personal_game_type(&mut self, mode: GameMode) {
        if self.player.mode != mode {
            self.player.set_mode(mode);
        }
    }

    /// 没有 2 级权限的玩家换成默认模式；`forceGameMode` 关着时不管。
    pub(crate) fn update_game_mode_based_on_permission(&mut self) {
        if self.lan.force_mode && !self.is_gamemaster() {
            self.set_personal_game_type(self.lv.default_mode);
        }
    }
}
