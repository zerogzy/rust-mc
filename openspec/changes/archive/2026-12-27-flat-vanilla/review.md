# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| world-generator / 超平坦照原版 | 默认的层 | `world` `scenario_world_generator` `vanilla_flat_layers`（逐层核对 −64 到 319，连远景的地面） |
| | 设置里的层 | 同上 `flat_layers_come_from_settings` |
| | 不对的层 | 同上 `bad_flat_layers_are_errors` |
| world-generator / 厚平地和真实地球不变 | 厚平地 | 同上 `flat_blocks` |
| | 真实地球的代码 | `mods/real_earth/tests/terrain_unchanged.rs` |
| world-generator / 存档记生成器 | 新的超平坦 | `client` `scenario_world_generator` `flat_saves_keep_their_layers`（存了再开，层、高度、方块都在） |
| | 旧存档 | 同上 `old_saves_open_as_before`（没改） |
| vanilla-terrain / 原版世界的世界出生点 | 超平坦 | `client`、`game` 的 `scenario_vanilla_spawn` |

## 改了的测试

- 场景搭在 y = 64 草面上的旧测试把预设换成 `rmc:thick_flat`，断言一条没动。
- 「真实地球和超平坦的存档不写 `generator`」：超平坦现在要记层的设置，拆成两条，真实地球那条断言照旧。
- 「别的预设不变」：超平坦有了世界出生点，照原版 `ChunkGenerator.getOrigin` 的默认值；没有出生区块的换成厚平地和真实地球。

## 单项测试

`cargo test -p world -p game -p sim -p modlist -p real_earth -p client`：只有 `every_recipe_is_listed` 失败，是 vanilla-basics 已经修掉的那条（本分支开出时还没有它），合 main 以后再确认。

叠到第 5 趟以后，在更上面一层（`curios-mod` 的 `1687ace1`，带着这一层）重跑：`world`、`sim`、`game`、`modapi`、`modlist` 全过；`client` 893 条只败一条，是饰品栏那层自己的存档对照测试，和这里无关。`every_recipe_is_listed` 过了。

## 变异检查

挑的两处守着这次最要紧的两条需求（层铺得对、存了再开还是那些层），一次只改坏一处：

- 层从最上面一层往下铺：`vanilla_flat_layers`、`flat_layers_come_from_settings` 失败。
- 存档不记层的设置：`flat_saves_keep_their_layers` 失败。
