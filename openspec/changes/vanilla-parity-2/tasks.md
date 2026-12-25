# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」：场景测试派子代理写，功能主代理写；不派审查子代理，做完主代理自查一次写 `review.md`；不逐组跑分。

**断言**：只有下面写明要反过来的断言能改，照查到的原版行为改；第 3 组允许在测试的准备步骤里打开作弊开关。改了的逐条记进收尾说明。别的断言一条不动。

**砍线**：来不及时先砍世界列表里的标注（3.4），再砍虚空的光（4.4）。砍了的从规格里拿掉、记进 `debt.md`。五件事本身不砍。

每组开始前：`git fetch origin`，main 有新合并就 `git merge origin/main`；C 盘空闲不到 60 GB 停下告诉用户；`e2e.lock` 第一行是 `跑分` 就等；已提交内存到上限的 90% 就等。cargo 一律 `-j 4`，一次只跑一条。

## 1. 按键的重复标记（D1）

- [ ] 1.1 派子代理写测试：`crates/client/src/scenario_mod_key_modifiers.rs` 里把 `separate_contexts_do_not_clash` 换成「上下文不重叠也算重复」，加另外两个新场景。验证：能编译，新场景现在失败。
- [ ] 1.2 改 `modkeys::clash`，单元测试跟上。验证：`cargo test -p client --bins modkeys`、`scenario_mod_key_modifiers` 全过；提交。

## 2. 隐藏界面时的层事件（D2）

- [ ] 2.1 `HudState` 分开 F1 和开镜，`ClientContent` 加“是不是旧方法插的层”。派子代理写测试：`scenario_mod_gui_layers.rs` 里改 `events_when_hidden`，加「隐藏界面时的模组层」「隐藏界面时的相机叠加」。验证：能编译，三个现在失败。
- [ ] 2.2 改 `walk_hud`、`screen_effects` 和 `main.rs` 的两处调用。验证：`cargo test -p modapi`、`cargo test -p client --bins gui_layers`、`client_extensions` 全过；提交。

## 3. 允许作弊（D3）

- [ ] 3.1 接口：`Game::allow_commands`、`NewWorld.allow_commands`、`WorldData.allow_commands`、`Info.allow_commands`、`Do::Cheats`。派子代理写测试 `crates/client/src/scenario_allow_commands.rs`，十一个场景各一个。验证：能编译，现在失败。
- [ ] 3.2 实现权限和存档；测试里靠生存世界用命令的，在准备步骤里打开开关。验证：`cargo test -p game`、`cargo test -p client --bins commands`、`save`、`allow_commands` 全过。
- [ ] 3.3 实现新建世界界面的开关和重新创建。验证：`allow_commands` 里界面的场景全过。
- [ ] 3.4 世界列表的标注。验证：「世界列表」场景过；`cargo test -p client` 全过；提交。

## 4. 虚空（D4）

- [ ] 4.1 派子代理写测试：`crates/world/tests/scenario_world_height.rs`（「范围外改不了」改 y = −65 的断言，加网格和光）、`crates/sim/tests/scenario_world_height.rs`（测试世界 −64 以下换成空气，加玩家和生物）、`crates/game/tests/scenario_world_void.rs`（掉落物）。验证：能编译，新场景现在失败。
- [ ] 4.2 `Column::get`、网格、`ships.rs` 和 D4 表里的其余地方。验证：`cargo test -p world` 全过。
- [ ] 4.3 掉出世界：生物受伤，掉落物、落下的方块、船等消失。验证：`cargo test -p sim`、`-p game` 全过。
- [ ] 4.4 最低高度以下的光。验证：「洞下面的光」过；`cargo test -p client` 全过；提交。

## 5. 种子 64 位（D5、D6）

- [ ] 5.1 先 `git merge origin/main`。改代码之前，在旧代码上记下原版预设几个种子的区块摘要。验证：摘要测试在旧代码上过。
- [ ] 5.2 `tools/种子导出/` 导出 `parseSeed` 对照和数字零点表；`tools/地形导出` 导出大种子的区块。验证：导出脚本退出码 0，给错误输入时退出码非 0。
- [ ] 5.3 接口和测试：派子代理写 `crates/world/tests/scenario_world_seed.rs`（解析）、`crates/client/src/scenario_world_seed.rs`（界面、存档、地形）。验证：能编译，现在失败。
- [ ] 5.4 实现；`save.rs` 单元测试 `seeds_like_java` 里 `-1` 的断言反过来。要读官方 jar 的测试加进 `tools/ci/test.ps1` 的清单。验证：`cargo test -p world`、`-p client` 全过；提交。

## 6. 试玩视图（D7）

- [ ] 6.1 `crates/client/src/parity_play.rs` 四个视图。验证：release 客户端 `--offscreen --preset 上次` 各跑一次，退出码 0，截图逐张看过；提交。

## 7. 收尾

- [ ] 7.1 `run.ps1` 的 16 个视图和 `extra.ps1` 的 `ui`、`commands`、`terrain` 三组，和 main 逐张比。验证：除了这五件该变的以外没变。
- [ ] 7.2 `--bench` 和 main 对照一次，写 `bench.md`。验证：没有慢到 1.5 倍；慢到了就处理。
- [ ] 7.3 自查写 `review.md`（场景对照表、测试没被削弱、通读 diff、抽查数值），没做的写 `debt.md`，踩的坑记进 `docs/lessons.md`。验证：每个场景都有对应的测试。
- [ ] 7.4 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`。验证：两半在同一个提交上通过。
- [ ] 7.5 拿 `merge.lock`，归档，合回 main，推送，删分支（2026-12-25 22:00 到次日 06:36 不合）；写收尾说明。验证：main 上有合并提交，`merge.lock` 放开了。
