//! 测试视图 `cracks`：面前摆石头、木板、铁块，三个别的人各挖一块，挖到第 2、5、9 阶段（openspec 变更 net-block-effects D4）。
//! 带 `--shaderpack` 时看光影包那条路。

use crate::App;
use glam::IVec3;
use protocol::game::misc::ClientboundBlockDestruction;
use world::blocks::reg;

pub fn scene(app: &mut App) {
    let p = &mut app.camera.game.player;
    (p.y_rot, p.x_rot) = (0.0, 20.0);
    let feet = p.pos.floor().as_ivec3();
    let looks = [("stone", 2), ("oak_planks", 5), ("iron_block", 9)];
    for (i, (name, progress)) in looks.into_iter().enumerate() {
        let pos = (feet + IVec3::new(2 - 2 * i as i32, 0, 3)).to_array();
        app.streamer.set_blocks(&[(pos, reg().default_of(name).expect("应有这种方块"))]);
        let sent = app.camera.local.server.players[0].connection.send(ClientboundBlockDestruction { id: 1000 + i as i32, pos, progress });
        sent.unwrap_or_else(|e| panic!("裂纹的包发不出去：{e:?}"));
    }
}
