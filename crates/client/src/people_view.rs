//! 测试视图 `people`：面前站一排别的玩家，姿势、手里和身上的东西各不相同（openspec 变更 player-sync）。

use crate::camera::Controller;
use game::Someone;
use glam::DVec3;
use protocol::{GameProfile, Uuid};
use sim::commands::Me;
use sim::item::Stack;
use sim::player::{GameMode, Player};

pub fn scene(c: &mut Controller) {
    let st = |n: &str| Stack::named(n, 1);
    let looks = [
        ("Alice", "iron_sword", [None, None, None, None]),
        ("Bob", "oak_log", [None, st("ghillie_legs_jungle"), st("nato_wood_chestplate"), st("nato_wood_helmet")]),
        ("Carol", "poppy", [None, None, st("elytra"), None]),
        ("Dave", "torch", [None, None, None, None]),
        ("Erin", "bread", [None, None, None, None]),
    ];
    let (at, yaw) = (c.game.player.pos, c.game.player.y_rot);
    let turn = glam::DQuat::from_rotation_y(-(yaw as f64).to_radians());
    for (i, (name, held, armor)) in looks.into_iter().enumerate() {
        let id = Uuid::offline_player(name);
        let mut s = Someone::new(Me::new(name, id.0), GameMode::Survival);
        s.player = Player::new(at + turn * DVec3::new(3.0 - i as f64 * 1.5, 0.0, 4.5), GameMode::Survival);
        (s.player.y_rot, s.player.y_body_rot, s.player.y_head_rot) = (yaw + 180.0, yaw + 180.0, yaw + 180.0);
        s.spawned = true;
        s.inv.items[s.inv.selected] = st(held);
        s.inv.armor = armor;
        // 潜行、着火
        s.hands_on.keys.shift = i == 3;
        s.player.vitals.fire = if i == 4 { 100_000 } else { 0 };
        c.game.join(s);
        // 单人的服务端不知道他们，名单这里补上
        c.replica.chat.players.push((id, name.into()));
        c.replica.chat.profiles.insert(id, GameProfile::offline(name));
    }
}
