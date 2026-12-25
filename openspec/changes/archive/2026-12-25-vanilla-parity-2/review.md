# vanilla-parity-2 自查记录

照 `docs/冲刺.md`「2026-12-25 当天的做法」：不派审查子代理，主代理自查一次。2026-12-25 22:30，对着合进 main（`menu-actions`、`earth-mod`）以后的代码。

## 场景对照

每个场景一个测试，名字后面是测试函数。

### mod-client-events（`crates/client/src/`）

| 场景 | 测试 |
|---|---|
| HUD 层画之前和之后的事件 / 取消快捷栏 | `scenario_mod_gui_layers.rs` 原有，没动 |
| 同上 / 取消准星 | 原有，没动 |
| 同上 / 每一层都发 | 原有，没动 |
| 同上 / 隐藏界面 | `events_when_hidden`（断言照原版改了，见下） |
| 同上 / 隐藏界面时的模组层 | `mod_layers_when_hidden`（新） |
| 同上 / 隐藏界面时的相机叠加 | `camera_overlays_when_hidden`（新） |
| 同上 / 没有人订阅 | 原有，没动 |
| 按键的上下文和重复标记 / 上下文不重叠也算重复 | `scenario_mod_key_modifiers.rs` `separate_contexts_still_clash`（原来的 `separate_contexts_do_not_clash` 反过来） |
| 同上 / 上下文不重叠时不看修饰键 | `separate_contexts_ignore_modifiers`（新） |
| 同上 / 不重叠时修饰键和键撞上不算 | `separate_contexts_modifier_key_does_not_clash`（新） |
| 同上 / 到处的和别的都重叠 | `universal_context_clashes`，原有，没动 |
| 同上 / 界面里对上按键 | 原有，没动 |

### commands-core（`crates/client/src/scenario_allow_commands.rs`，新文件）

| 场景 | 测试 |
|---|---|
| 允许作弊 / 不允许时执行 | `denied_command_is_unknown` |
| 允许作弊 / 不允许时的补全 | `denied_commands_are_not_suggested` |
| 允许作弊 / 不允许时的模组指令 | `denied_mod_command_is_unknown` |
| 允许作弊 / 生存世界允许作弊 | `survival_world_with_cheats_runs_commands` |
| 允许作弊 / 存了再读 | `allow_commands_survives_reopen` |
| 允许作弊 / 旧存档 | `old_save_follows_game_mode` |
| 新建世界的作弊开关 / 没动过时跟着游戏模式 | `switch_follows_game_mode_until_touched` |
| 同上 / 动过以后不跟 | `touched_switch_stays` |
| 同上 / 建出来的世界 | `created_world_keeps_switch` |
| 同上 / 重新创建 | `recreate_keeps_switch` |
| 同上 / 世界列表 | `world_list_marks_allowed_worlds` |

### world-height

| 场景 | 测试 |
|---|---|
| 负高度和别的高度一样用 / 列里读写负高度、负高度的光、负高度的网格 | `crates/world/tests/scenario_world_height.rs` 原有，没动 |
| 同上 / 范围外改不了 | 同上 `out_of_range_cannot_be_changed`（y = −65 的断言照原版改了，见下） |
| 最低高度以下是虚空 / 超平坦的最底下 | 同上 `flat_bottom_is_bedrock_over_void` |
| 同上 / 挖穿以后掉下去 | `crates/sim/tests/scenario_world_height.rs` `falls_through_the_dug_bottom` |
| 同上 / 朝下的面 | `crates/world/tests/scenario_world_height.rs` `bottom_faces_are_drawn` |
| 同上 / 洞下面的光 | 同上 `light_below_a_shaft` |
| 掉出世界 / 创造模式的玩家 | `crates/sim/tests/scenario_world_height.rs` `void_kills_creative_player` |
| 同上 / 刚好在线上 | 同上 `void_starts_below_the_line` |
| 同上 / 生物 | 同上 `void_hurts_then_kills_pig` |
| 同上 / 掉落物 | `crates/game/tests/scenario_world_void.rs` 两个（线以下的没了、线以上的还在） |
| 同上 / 没加载的列 | 同上「没加载的列里掉落物不动」 |

### world-seed

| 场景 | 测试 |
|---|---|
| 种子框的字怎么变成种子 / 整数 | `crates/world/tests/scenario_world_seed.rs` `integers` |
| 同上 / 一串字 | 同上 `text_is_hashed` |
| 同上 / 和原版逐个对照 | 同上 `same_as_vanilla`（对照表 `tests/data/seed/`，由 `tools/种子导出/` 从原版导出） |
| 同上 / 空的 | 同上 `empty_is_random` |
| 种子从界面到生成器都是 64 位 / 大种子的地形 | `crates/client/src/scenario_world_seed.rs` `jar_big_seed_terrain_matches_vanilla`（读官方 jar，在 `tools/ci/test.ps1` 的本机清单里，找不到 jar 会失败） |
| 同上 / 存了再读 | 同上 `big_seed_survives_reopen` |
| 同上 / 重新创建 | 同上 `recreate_fills_big_seed` |
| 老存档的种子 / 读旧的种子 | 同上 `old_seed_reads_as_same_number` |

## 测试没被削弱

`git diff origin/main HEAD` 里测试文件删掉或改掉的断言只有下面四条，都是这五件明确要反过来的；没有加 `#[ignore]`，没有删测试，没有放宽容差、加大超时、加重试。

1. `scenario_mod_key_modifiers.rs`：`separate_contexts_do_not_clash`（两行都不标重复）换成 `separate_contexts_still_clash`（两行都标重复）。原版 `KeyMapping.same` 只比键，NeoForge 的 `hasKeyCodeModifierConflict` 在上下文不重叠时不参与。
2. `scenario_mod_gui_layers.rs` `events_when_hidden`：原来断言隐藏时只发相机叠加和睡觉两层的事件，改成 24 层每层都发画之前和画之后。NeoForge `GuiLayerManager.render` 不看 `hideGui`，是各层自己不画。
3. `crates/world/tests/scenario_world_height.rs` `out_of_range_cannot_be_changed`：y = −65 读到的从基岩改成空气。
4. `save.rs` 单元测试 `seeds_like_java`：`seed_of("-1")` 从 `u32::MAX` 改成 `-1`。

只改了准备步骤、断言没动的：

- `crates/sim/tests/scenario_world_height.rs` 的测试世界，最低高度以下从基岩换成空气。
- 十个 client 测试文件造世界时写明 `allow_commands`（靠生存世界用命令的打开，其余按原来的游戏模式），三个文件的种子常量从 `u32` 换成 `i64`。
- `scenario_mod_key_modifiers.rs` 的 `free_k` 拆成 `free(键)`，前提断言照旧。

## 变异检查

新测试是和实现同时写的，没有先看它失败。补做了变异检查：一次只改坏一处，用 Edit 改，`git diff --stat` 确认生效再跑，跑完改回。15 处都被抓住。

| 改坏的地方 | 失败的测试 |
|---|---|
| `Column::get` 最低以下读回基岩 | `out_of_range_cannot_be_changed`、`flat_bottom_is_bedrock_over_void`、`bottom_faces_are_drawn` |
| 网格最底下的区段不出朝下的面 | `bottom_faces_are_drawn` |
| `ColumnLight::get` 最低以下返回不透光 | `light_below_a_shaft` |
| 种子：一串字的哈希不带符号 | `text_is_hashed`、`same_as_vanilla` |
| 玩家：创造模式不受虚空伤害 | `void_kills_creative_player` |
| 玩家：`<` 虚空线改成 `<=` | `void_starts_below_the_line` |
| 生物：虚空伤害改成 0 | `void_hurts_then_kills_pig` |
| 掉落物：线以下不消失 | 「虚空线以下的掉落物过一刻就没了」 |
| 掉落物：列没加载照样动 | 「没加载的列里掉落物不动」 |
| `command_level` 不看开关 | `denied_command_is_unknown`、`denied_commands_are_not_suggested`、`denied_mod_command_is_unknown` |
| `clash` 上下文不重叠时返回假 | `separate_contexts_still_clash`、`separate_contexts_ignore_modifiers` |
| `clash` 去掉上下文不重叠的分支 | `separate_contexts_ignore_modifiers`、`separate_contexts_modifier_key_does_not_clash` |
| 隐藏时模组新接口插的层也不调用 | `mod_layers_when_hidden` |
| 隐藏时相机叠加照常画 | `camera_overlays_when_hidden` |
| 存档不写作弊开关 | `allow_commands_survives_reopen`、`old_save_follows_game_mode`、`recreate_keeps_switch`、`world_list_marks_allowed_worlds` |

没做变异的：落下的方块、TNT、船、蜂瓶低于虚空线消失（这几处也没有场景测试，见 `debt.md`）；种子从界面到存档的每一段。

## 通读 diff

`git diff origin/main HEAD`，58 个文件，加 2614 行、减 129 行。看到并处理的：

- 光影包的取光代码 `crates/shaderpack/src/glsl/pull.glsl` 里还有一句“世界底下当实心”，虚空那一组漏了，补了一个提交（`4ddb909a`）。原生管线的 `terrain.wgsl`、CPU 一侧的 `ColumnLight`、`stream::light_at` 三处是一样的写法。
- 未知命令的第二行原来写死英文、带 `/`，照原版 `Commands.java` 改成用 `command.context.here` 的译文、不带 `/`。
- 存档只在开关和“按游戏模式的默认”不一样时才写 `allow_commands`，所以没动过开关的世界存出来和以前逐字节一样，旧的“读进来再存不变”测试没有动。
- 合进 `earth-mod` 时 `NewWorld`、`session::Config`、`save::Info` 的形状变了（`preset` 加 `settings`，去掉 `earth`），冲突都按 main 的形状取，再补上 `allow_commands` 和 64 位种子。合并后搜过一遍，没有把种子截成 32 位的地方。

留着没改的写在 `debt.md`。

## 抽查数值

对着 `reference/原版源码-26.3`：

- 虚空线：`Entity.checkBelowWorld` 是 `getY() < level.getMinY() - 64`；引擎 `Height::void()` 是 `min_y - 64`，比较用 `<`。
- 虚空伤害：`LivingEntity.onBelowWorld` 是 `hurt(fellOutOfWorld(), 4.0F)`；玩家和生物都是每刻 4.0，死因的键是 `death.attack.outOfWorld`。
- 种子：`WorldOptions.parseSeed` 先 `trim`，空的是随机，`Long.parseLong` 不成就 `String.hashCode()`；对照表 112 行逐行相同。
- 作弊的缺省：`LevelSettings.parse` 是 `asBoolean(gameType == GameType.CREATIVE)`。
- 落下的方块：`FallingBlockEntity.tick` 里 `time > 100 && (y <= minY || y > maxY) || time > 600`。
- 大种子 −4172144997902289642 的地形：和 `crates/levelgen/tests/data/chunks.zip` 里原版导出的区块逐方块相同（`jar_big_seed_terrain_matches_vanilla`）。

## 试玩和截图

release 客户端 `--offscreen --preset 上次`，结果见 `tasks.md` 第 6、7 组和收尾说明。
