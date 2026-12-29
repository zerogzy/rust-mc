# 原版扩展模组：史莱姆、蝙蝠

## 为什么

原版里晚上的沼泽、地底下的史莱姆区块刷史莱姆，洞里飞着蝙蝠。群系名单里有它们，引擎不认识，刷不出来。

## 改什么

- `vanilla_extra` 加两种，照 26.3：史莱姆（一跳一跳，大的碰着人就打，死了裂成小的，掉黏液球）、蝙蝠（倒挂着，有人靠近就飞）。
- 模组接口：自己写移动的生物（`EntityClass::custom_server_ai_step`、`GoalCtx::set_travel` 等）、大小会变的（`dimensions_scale`）、死透时自己做的事（`on_removed`、`GoalCtx::split_on_death`）、照自己样子换的声音（`sounds_by`、`ambient_sound`）、`check_mob_spawn_rules`；`SpawnCtx` 多了种子、时刻、群系和亮度。
- 战利品表认得 `type_specific/cube_mob`、只写了 `source_entity` 的 `damage_source_properties`。

## 不做

见 `debt.md`。

## 影响

- 能力：新增 `vanilla-extra-slime-bat`；`biome-spawns` 的例外从装上模组后的 37 种减到 35 种。
- 代码：`mods/vanilla_extra`、`crates/sim`、`crates/game`、`crates/modapi`。
- 联机：包不变。存档：多两种生物，旧存档照读。
