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
}

impl From<&WorldOptions> for Values {
    fn from(w: &WorldOptions) -> Self {
        Self { difficulty: w.difficulty, locked: w.difficulty_locked, default_mode: w.default_mode, personal_mode: w.personal_mode, allow_commands: w.allow_commands }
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
        if want.default_mode != from.default_mode {
            g.set_world_game_type(want.default_mode);
        }
        if want.personal_mode != from.personal_mode {
            g.set_personal_game_type(want.personal_mode);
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
                let key = "commands.gamerule.set";
                let words = self.cmd.words.get(key).cloned().unwrap_or_else(|| key.to_string());
                self.cmd.chat.push((fill(words, &[r.def().id.to_string(), r.text(v)]), WHITE));
            }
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

    /// 没有 2 级权限的玩家换成默认模式（`forceGameMode` 单人时一直是真）。
    fn update_game_mode_based_on_permission(&mut self) {
        if !self.is_gamemaster() {
            self.set_personal_game_type(self.lv.default_mode);
        }
    }
}
