//! 原版命令接到客户端上（openspec 变更 vanilla-commands）：测试视图。存档在 `server::world::session`，宿主和每刻跑函数在 `game::command`。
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

/// `--ui-test commands:show` 在第几刻截图：那时数据包已经跑完，标题还在。
pub const SHOW_TICKS: u64 = 200;

impl crate::App {
    /// 装上仓库里的测试数据包，玩家浮在平地上朝前看。数据包自己搭台子、放羊毛、出标题。
    pub(crate) fn commands_show(&mut self) {
        let dir = crate::paths::test_data("crates/client/testdata/datapacks");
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

    /// 命令视图等地形装完才开始走刻。边装边走时，每刻只给已经装好的区块放动物，哪一刻放了哪些看机器快慢，
    /// 随机数跟着错开：羊走到别处，跟着它看的镜头也就换了方向（装完用 148 毫秒和 150 毫秒拍出来是两张图）。
    pub(crate) fn commands_hold(&self) -> bool {
        self.load_done.is_none() && self.commands_shot().is_some()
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
