//! 原版命令接到客户端上（openspec 变更 vanilla-commands）：存档、测试视图。宿主和每刻跑函数在 `game::command`。
//! 引擎在 `sim::commands`；聊天栏里一行归谁执行看 `commands.rs`；标题的画面在 `gui/titles.rs`。

use crate::camera::Controller;
#[cfg(test)]
use crate::interact::EditWorld;
use glam::DVec3;
use serde_json::Value;
use sim::commands::Commands;
use sim::commands::packs::Packs;
#[cfg(test)]
use sim::commands::Outcome;
#[cfg(test)]
use sim::hooks::command::PermissionLevel;

/// 玩家执行一行（不带 `/`）。`say`、`tellraw` 的话留在 `game::cmd::State::chat` 里。只给测试用。
#[cfg(test)]
pub fn execute(cmd: &str, level: PermissionLevel, c: &mut Controller, w: &mut impl EditWorld) -> Outcome {
    c.game.execute(cmd, level, w)
}

/// 存进 `world.json` 的命令数据。生物的次序同 `WorldData::capture`：活着的，照 `Mobs::list`。
pub fn save(c: &Controller) -> Value {
    let mobs: Vec<u32> = c.game.mobs.list.iter().filter(|m| m.alive()).map(|m| m.id).collect();
    c.game.cmd.engine.save(&mobs, &saved_drops(&c.game.drops), c.game.lv.time)
}

/// 会存进存档的掉落物的编号，次序同 `WorldData::capture`、`WorldData::restore_drops`。
pub fn saved_drops(drops: &game::drops::Drops) -> Vec<u32> {
    drops.list.iter().filter(|i| i.picked.is_none() && crate::save::pack(Some(i.stack)).is_some()).map(|i| i.id).collect()
}

/// `--ui-test commands:show` 在第几刻截图：那时数据包已经跑完，标题还在。
pub const SHOW_TICKS: u64 = 200;

impl crate::App {
    /// 装上仓库里的测试数据包，玩家浮在平地上朝前看。数据包自己搭台子、放羊毛、出标题。
    pub(crate) fn commands_show(&mut self) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/datapacks");
        let c = &mut self.camera;
        c.game.cmd.engine = Commands::with_packs(Packs::open(Some(dir), None).with_jar(crate::paths::jar()), &c.game.lv.hooks);
        for (id, why) in c.game.cmd.engine.failed() {
            eprintln!("测试数据包的函数 {id} 没有载入：{why}");
        }
        for (id, what) in c.game.cmd.engine.gaps() {
            eprintln!("测试数据包的函数 {id} 用到了还没有的：{}", what.join("、"));
        }
        c.game.player.set_mode(sim::player::GameMode::Creative);
        c.game.place(DVec3::new(0.5, 66.0, 0.5), 0.0, 8.0);
    }

    /// 命令视图在第几刻截图；不是这两个视图是 None。
    pub(crate) fn commands_shot(&self) -> Option<u64> {
        match self.args.ui_test.as_deref()? {
            "commands:show" => Some(SHOW_TICKS),
            "commands:spectate" => Some(SHOW_TICKS + 100),
            _ => None,
        }
    }

    /// 同 [`Self::commands_show`]，搭完以后附到猪身上（函数 `demo:watch`）。
    pub(crate) fn commands_spectate(&mut self) {
        self.commands_show();
        let mut w = crate::WorldEdit(&mut self.streamer, &self.lod);
        let o = self.camera.game.execute("schedule function demo:watch 150t", sim::hooks::command::PermissionLevel::Gamemasters, &mut w);
        if let Some(e) = o.error {
            eprintln!("排不上 demo:watch：{e:?}");
        }
    }
}
