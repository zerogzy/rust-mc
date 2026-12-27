//! 记分板、血条、边界的包（openspec 变更 net-scoreboard，`specs/net-hud/spec.md`）。客户端收下以后一样不一样在 client 的
//! `scenario_net_hud.rs`。

use crate::player_state::{Stage, all};
use protocol::Received;
use protocol::game::chat::ServerboundChatCommand;
use protocol::game::scoreboard::*;
use sim::player::GameMode;

fn stage() -> Stage {
    let mut s = Stage::new(GameMode::Creative);
    s.g.allow_commands = true;
    s
}

/// 发一条命令、走一刻，返回收到的包。
fn run(s: &mut Stage, command: &str) -> Vec<Received> {
    s.c.send(ServerboundChatCommand { command: command.into() }).unwrap();
    s.tick()
}

/// 记分板的包有几个。
fn board(l: &[Received]) -> usize {
    all::<ClientboundSetObjective>(l).len()
        + all::<ClientboundSetDisplayObjective>(l).len()
        + all::<ClientboundSetScore>(l).len()
        + all::<ClientboundResetScore>(l).len()
        + all::<ClientboundSetPlayerTeam>(l).len()
}

// net-hud / 记分板发给客户端 / 不变就不发
#[test]
fn 不变就不发() {
    let mut s = stage();
    for c in ["scoreboard objectives add a dummy", "scoreboard objectives add b dummy", "scoreboard players set x a 1"] {
        assert_eq!(board(&run(&mut s, c)), 0, "没有显示位置：{c}");
    }
    let l = run(&mut s, "scoreboard objectives setdisplay sidebar a");
    assert_eq!((all::<ClientboundSetObjective>(&l).len(), all::<ClientboundSetScore>(&l).len(), all::<ClientboundSetDisplayObjective>(&l).len()), (1, 1, 1), "显示了才把这一项和它的分数发过去");
    assert_eq!(board(&s.tick()), 0, "没变");
    assert_eq!(board(&run(&mut s, "scoreboard players set x b 5")), 0, "改的是没显示的");
    let l = run(&mut s, "scoreboard players set x a 2");
    assert_eq!((board(&l), all::<ClientboundSetScore>(&l)[0].score), (1, 2), "只发改了的那一个分数");
    let l = run(&mut s, "scoreboard objectives setdisplay sidebar");
    assert_eq!(all::<ClientboundSetObjective>(&l)[0].method, ObjectiveMethod::Remove, "不显示了就去掉");
}

/// 边界的包有几个。
fn border(l: &[Received]) -> usize {
    all::<ClientboundInitializeBorder>(l).len()
        + all::<ClientboundSetBorderCenter>(l).len()
        + all::<ClientboundSetBorderSize>(l).len()
        + all::<ClientboundSetBorderLerpSize>(l).len()
        + all::<ClientboundSetBorderWarningDelay>(l).len()
        + all::<ClientboundSetBorderWarningDistance>(l).len()
}

// net-hud / 世界边界发给客户端 / 边界跟着变（慢慢变的时候不用每刻发包）
#[test]
fn 边界慢慢变只发一次() {
    let mut s = stage();
    s.g.lv.border.set_size(100.0);
    assert_eq!(border(&s.tick()), 1);
    s.g.lv.border.lerp(100.0, 37.0, 60);
    let l = s.tick();
    assert_eq!((border(&l), all::<ClientboundSetBorderLerpSize>(&l).len()), (1, 1));
    for t in 0..80 {
        // 这里世界不走，边界自己走
        s.g.lv.border.tick();
        assert_eq!(border(&s.tick()), 0, "第 {t} 刻");
    }
    assert_eq!(s.g.lv.border.size(), 37.0, "前提：变完了");
}
