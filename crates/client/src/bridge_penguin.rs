//! Waddles 原 jar 走兼容桥的试玩视图（openspec 变更 compat-bridge-4，specs/compat-bridge-waddles/spec.md「试玩」）。
//! 要 `run/mods/` 里有 Waddles 的 jar，`--mods` 里不写 `waddles`。
//!
//! - `--ui-test bridge-play:penguin-egg`：创造模式拿刷怪蛋对着地面右键放一只；
//! - `--ui-test bridge-play:penguin-tempt`：生存模式拿鳕鱼，两只企鹅跟过来；
//! - `--ui-test bridge-play:penguin-hit`：拿铁剑打一下看它逃，再打死，地上没有掉落物；
//! - `--ui-test bridge-play:penguin-breed`：两只跟过来以后各喂一条，等小企鹅出生。
//!
//! 走的是 `entities_view.rs` 里移植版用的同一套真实输入（`Act::Use`、`Act::Attack`），这里只多一件事：先确认
//! `waddles:adelie_penguin` 是走桥装上的，装的是移植版就算出错。

use crate::App;

const PENGUIN: &str = "waddles:adelie_penguin";

/// `bridge-play:` 后面的步骤归不归这里。
pub(crate) fn mine(step: &str) -> bool {
    ["penguin-egg", "penguin-tempt", "penguin-hit", "penguin-breed"].contains(&step)
}

impl App {
    pub(crate) fn bridge_penguin_start(&mut self, step: &str) {
        // `entities-play` 的步骤名：tempt 走到喂鱼生小的为止，follow 只到跟过来
        let mode = match step {
            "penguin-egg" => "egg",
            "penguin-tempt" => "follow",
            "penguin-hit" => "hit",
            _ => "tempt",
        };
        self.entities_play_start(mode);
        if !jvmbridge::bridged_mob(PENGUIN) {
            eprintln!("企鹅试玩（走桥）：{PENGUIN} 不是走桥装上的（run/mods 里要有 Waddles 的 jar，--mods 里不写 waddles）");
            if let Some(p) = self.ent_play.as_mut() {
                p.errors += 1;
            }
        }
    }
}
