# 任务

每组是一个功能，组内先写场景测试，再写实现和单元测试，单项测试通过后一起提交，接着做下一组。不派审查子代理，任务做完主代理自查一次，写进 `review.md`（`docs/冲刺.md`「临时例外」）。场景测试由子代理照规格和接口写。4.3 和 5.1 的几份都短，由同一个子代理写。搬文件的提交和改内容的提交分开，一次搬一块。每组开始前 `git fetch origin`，main 有新合并就 `git merge origin/main`。编译带 `-j 8`；编译、跑测试前看 `e2e.lock` 第一行是不是 `跑分`，看一眼已提交内存。

`crates/world/src/generator.rs`、`vanilla`、`terrain_gen.rs` 在 `terrain-features` 合回 main 之前不动：第 1、2 组可以先做，第 3 组起要等。

做不完时从后往前砍：第 4 组里拆分的整齐程度；别的都是验收要的，不砍。

## 1. 新建世界的选项

- [x] 1.1 `modapi::client::preset_editor`：`PresetEditor`、`EditScreen`、控件、`register_preset_editor`。`mods/real_earth` 建起来（先依赖 `crates/earth`），进 `modlist`。
- [x] 1.2 派子代理写场景测试 `crates/client/src/scenario_earth_mod.rs`：「新建世界的选项」四个场景。预设的名字这一步还是 `rmc:earth`，第 5 组换。验证：能编译，因为没有实现而失败。
- [x] 1.3 界面改用编辑器，选地点搬进模组；`NewWorld` 换成预设加设置。验证：对应场景，`cargo test -p client --bins gui::menu`、`scenario_world_generator`。

## 2. 地图的数据来源

- [x] 2.1 `modapi::client::map_source`：`MapSource`、`register_map_source`。
- [x] 2.2 派子代理写场景测试 `mods/real_earth/tests/scenario_earth_map.rs`：「经纬度」；「找地名」「出处」要用地图界面，加在 `crates/client/src/scenario_earth_map.rs`。
- [x] 2.3 搬 `world.bin`、`places.tsv`（单独提交）；地图的边界、比例、底图、地名、出处、下载的先后改用数据来源（颜色图和树林颜色在 3.2）。验证：对应场景，`cargo test -p client --bins map::`。

## 3. 生成器的可选方法（等 `terrain-features` 合回）

先读 `docs/review-and-testing.md`「审查循环」的稳定性能审查必查项。

- [x] 3.1 合 `origin/main`。写一个临时程序，用本机缓存的地球数据记下几个地方的列、远景网格、颜色图、地图图块的哈希，写进 `review.md`。验证：跑两遍一样。
- [x] 3.2 `cover` 传改过的地表，`climate_tint`、`forest`、`loading`、`spawn_angle`；远景、染色、地图、`main.rs`、`session.rs` 不再用 `planet()`；`Visuals::tints` 去掉。验证：3.1 的哈希不变，`cargo test -p world`，单元测试对照每种气候的颜色和烘焙的一样。

不写场景测试：行为不变，由哈希和已有测试守着。

## 4. 搬进模组

- [x] 4.1 `crates/world` 里把真实地球拆进自己的文件（只搬动）；模组要用的函数开放出来，`modapi::generator` 重新导出。验证：`terrain_unchanged`、3.1 的哈希。
- [x] 4.2 `crates/earth` 搬进 `mods/real_earth`（单独提交，连带改路径）。验证：`cargo check --workspace --all-targets`。
- [x] 4.3 派子代理写场景测试 `mods/real_earth/tests/scenario_earth_mod.rs`（「登记的预设」「逐方块不变」）、`crates/modlist/tests/scenario_earth_mod_deps.rs`（「依赖里没有」）。
- [x] 4.4 拆出来的文件搬进模组，由模组登记；`world`、`client` 去掉依赖；替身搬进模组，用它的测试改引用，断言不动。验证：对应场景，`cargo test -p world -p sim -p real_earth`，3.1 的哈希。

## 5. 别名、默认预设、老世界

- [x] 5.1 别名的接口。派子代理写：`crates/sim/tests/scenario_world_generator.rs` 加「别名」四个场景；`crates/client/src/scenario_earth_mod.rs` 加「老世界」两个场景、「不装也能玩」。
- [x] 5.2 实现：别名、`real_earth:earth`、存档的读写、缺模组的提示。断言了旧 id 的测试（design.md D9）在同一个提交里按新规格改。验证：`scenario_world_generator` 三份、`scenario_earth_mod` 全部通过。
- [x] 5.3 `Config` 写明预设；`--earth` 换成预设加设置；出图工具经注册表。验证：`cargo test -p client`。
- [x] 5.4 变异检查：去掉别名的解析、把缺模组的检查去掉、写回时不认旧写法，各自有测试失败。验证：写进 `review.md`。
- [x] 5.5 换默认预设和自带的次序，单独一个提交，断言了旧默认值的测试一起按新规格改。先看 `git log --first-parent origin/main` 有没有“合并 change/vanilla-spawn”，有了合进来再换；没有就先做 6.1、6.2，最后再换。验证：三份 `scenario_world_generator`。

## 6. 收尾

- [x] 6.1 `docs/总纲/计划.md`「架构」第 3 节、`README.md` 的目录说明、`tools/地图` 的路径跟着改。
- [x] 6.2 自查，写 `review.md`（场景对照表、查出来的）、`debt.md`；真实踩到的坑记 `docs/lessons.md`。
- [x] 6.3 编 release，跑 `rust-mc-wt\demo\run.ps1` 的 16 个视图，逐张和 main 的比；`--mods` 去掉 `real_earth` 跑 `terrain-play:vanilla`；真实地球的截图和 main 的比。验证：退出码 0，画面没变。
- [x] 6.4 `--bench` 和 main 对照一次：超平坦、真实地球（`--earth 30.25,120.15`）。验证：写进 `bench.md`，没有慢到 1.5 倍。
- [ ] 6.5 合 `origin/main`，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 6.6 拿 `merge.lock`，归档，合回 main（2026-12-25 22:00 到 2026-12-26 06:36 之间不合），推送，删分支。写收尾说明 `rust-mc-wt\demo\earth-mod收尾说明.md`。
