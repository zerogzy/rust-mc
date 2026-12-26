# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| entity-inside / 按标签去掉实体碰撞 | 没有模组时树叶站得住人 | `sim/tests/scenario_leaves_vanilla.rs` `leaves_hold_a_player` |
| | 没有模组时生物绕不进树叶 | 同上 `leaves_have_a_full_box` |
| | 标签不存在 | `sim/tests/scenario_entity_inside.rs` `unknown_tag_is_an_error` |
| entity-inside / 实体在方块里的回调 | 每一格一次 | 同上 `called_once_per_block` |
| passable-foliage / 树叶能穿过 | 人穿过树叶落到地上 | `passablefoliage/tests/scenario_passable_foliage.rs` `player_falls_through_leaves` |
| | 出生点在树下 | `spawn_is_under_the_tree` |
| passable-foliage / 在树叶里 | 走得慢 | `slower_in_leaves` |
| | 摔进树叶 | `long_fall_into_leaves` |
| | 从不高的地方摔进树叶 | `short_fall_is_cushioned` |
| | 生物摔进树叶 | `cow_is_cushioned`，没装模组的一半在 `scenario_leaves_vanilla.rs` `cow_is_hurt_on_top_of_leaves` |
| vanilla-terrain / 玩家在世界出生点附近落地 | 头顶是树叶 | `game/tests/scenario_vanilla_spawn.rs` `头顶是树叶就站在树冠上` |
| mod-loading / 测试时只装一部分模组 | 从底层搬出来的默认不装 | `modlist/tests/scenario_mod_loading.rs` `从底层搬出来的默认不装` |
| earth-mod / 真实地球是模组 | 默认不装 | 同上 `默认的世界预设里没有真实地球` |

另加：`same_blocks_as_before_the_move`（标签里的方块和搬之前按类认的一样）；`through_leaves` 从 `sim/src/player.rs` 原样搬来。

## 自查时改的

- 「每一格一次」头一次跑时抓到：没有碰撞、又会窒息的方块（羊毛）仍把人往外推 0.1 格。`Blocks::solid` 和闷伤 `in_wall` 改成看实体碰撞箱，照原版 `collidesWithSuffocatingBlock`、`isInWall`。树叶不会窒息，所以以前碰不到。

- 截图时抓到调试版崩溃：蜂箱坐标算散列时溢出（早就有，`90f731f1` 引入），改成 `wrapping_add`，测试 `sim/tests/bee_hives.rs`。

## 全量

合 main（含 embedded-server）后在 `df2a2970` 上两半都通过：CI 运行 51895340823 两项成功；本机 `tools/ci/test.ps1 -Local` 381 条全过。再前一轮 CI（51893328581）只挂了账号服务器的 `bad_request_body`（连接被系统中断，和本变更无关），已告诉账号站。

## 搬走的断言

`树下落在地面上`（底层断言人会穿过树叶）改成原版的站在树冠上，原断言搬到 `spawn_is_under_the_tree`。没有删掉的断言。
