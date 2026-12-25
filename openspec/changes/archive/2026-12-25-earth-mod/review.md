# earth-mod 审查记录

## 搬家前后的哈希（任务 3.1）

搬家前是合进 `2491802`、第 2 组提交之后的代码，用本机缓存的地球数据，跑两遍一样。

`cargo run -p world --example earth_digest`：每个地方 36 列（没挖开、全挖开、补矿）、气候和蜂巢、颜色图、远景 1～5 级（有没有玩家改动各一遍）。这个程序不读官方 jar，颜色图里的草、树叶是平原色，只有水色按气候变；带真颜色的由下面的地图图块守。

| 地方 | 列 | 气候等 | 颜色图 | 远景 1～5 级 |
|---|---|---|---|---|
| 杭州 | e71c934538e32f46 | e2e5f7329ba2fd56 | 89f7007b38875818 | b4d1a1e312ffc37a 6ea939186b7eeef1 b4e185d85d1b71fd ae653a17396d7dbd 9955c9fa78cdc667 |
| 阿尔卑斯 | db59776f02622ac7 | 9ddff9a1dbf4991c | a87f09ef595d877f | cb671ebd28660da2 939e36e3cbea486c c290a2ab84d5c3b8 afd9de5bf1d9556c 9506ff2629c93588 |
| 珠峰 | 7b18c2b9f3e7af50 | 37e60f0a7b46ecd6 | 797839e666bde6a0 | 339fef86833c1227 054ed1e1c85c5fe1 01053320bcd58b49 e8b113ed9cd05ed3 bf43b20fea2eb867 |
| 桂林 | 143c5ac4d13a0e40 | 7e16b8b3338124b5 | 31e2930357eb8111 | 6a308d0a66788889 04af53fe2146964f 6116abb37634fe17 27376c8fe6155ab4 b3b90004374fc15f |

`client --map-bake <地方> <级> 2 2 出图.png`，图的 SHA-256 前 16 位：

| 级 | 30.25,120.15 | 46.5,8.0 |
|---|---|---|
| 0 | B18477C5AFD5E969 | 93D4873ADDD5C6D3 |
| 2 | 1285FC41FCF4CF50 | 2AA2B2A7F9FB0859 |
| 3 | 5D940C7F3FF2AE7C | 25D01E41F2FC23A7 |
| 5 | E9DCD45728465206 | 19152E2F909E2B99 |
| 7 | 9CD76BA0ABDAF9E3 | E45A49DA03102B29 |

合进 `terrain-features` 以后先原样再跑一遍，和这张表比；有不同先查是不是那边改的，再开始搬。

## 搬完以后的哈希

4.1（拆进自己的目录）、4.4（搬进模组、`world` 和 `client` 去掉依赖）之后各跑一遍，14 行和上面两张表逐行相同。换默认预设不碰真实地球的代码，没有再跑。

## 场景对照（任务 6.2）

| 规格里的场景 | 测试 |
|---|---|
| 真实地球是模组 / 登记的预设 | `mods/real_earth/tests/scenario_earth_mod.rs` `registered_presets` |
| 真实地球是模组 / 逐方块不变 | 同上 `blocks_unchanged`，`terrain_unchanged.rs`，加上面的哈希 |
| 底层不依赖真实地球 / 依赖里没有 | `crates/modlist/tests/scenario_earth_mod_deps.rs` |
| 底层不依赖真实地球 / 不装也能玩 | `crates/client/src/scenario_earth_mod.rs` `playable_without_the_mod`，加 `terrain-play:vanilla`（见端到端） |
| 老世界 / 打开再存 | 同上 `old_world_opens_and_saves_as_before` |
| 老世界 / 没装模组 | 同上 `old_world_needs_the_mod` |
| 新建世界的选项 四个 | 同上 `pick_a_place`、`out_of_range_refuses_to_create`、`preset_without_editor`、`recreate_keeps_the_place` |
| 地图的数据来源 / 经纬度 | `mods/real_earth/tests/scenario_earth_map.rs` |
| 地图的数据来源 / 找地名、出处 | `crates/client/src/scenario_earth_map.rs` |
| world-generator / 自带的预设 | `crates/world/tests/scenario_world_generator.rs` |
| world-generator / 模组加一个预设、登记两次、没登记的生成器 | `crates/sim/tests/scenario_world_generator.rs`（没动） |
| world-generator / 轮换、按选的预设建 | `crates/client/src/scenario_world_generator.rs` |
| world-generator / 别名四个 | `crates/sim/tests/scenario_world_generator.rs` |

## 变异检查（任务 5.4）

一次只改一处，改完 `git diff` 确认生效再跑，跑完换回。

| 去掉的 | 失败的测试 |
|---|---|
| 别名的解析（`Aliases::resolve` 直接返回原名） | `alias_chain_resolves`、`alias_loop_fails_startup`（sim），`registered_presets`（real_earth） |
| 缺模组的检查（`GeneratorData::check` 总是通过） | `old_world_needs_the_mod` |
| 写回时认旧写法（`set_terrain` 里不再当成真实地球） | `old_world_opens_and_saves_as_before`（earth_mod），`earth_and_flat_saves_have_no_generator`、`old_saves_open_as_before`（world_generator） |

## 自查查出来的

- 改断言的地方都是规格变了的：三份 `scenario_world_generator` 里默认预设和次序（规格增量 world-generator）、预设名 `rmc:earth` 换成 `real_earth:earth`。`o.earth` 的断言换成看 `terrain.stem().settings`，比原来多查了比例尺；`world.json` 里选地的断言从"有没有"改成比内容。没有删测试、没有 `#[ignore]`。
- `world` 里依赖替身的单元测试挪成了 `crates/world/tests/band_features.rs`，内容没变；`assets` 的 `koppen_plants`、`world` 的 `terrain_unchanged` 跟着搬进模组，只改引用。
- 没有 `lock` 的存档在打不开时会多出一个 `lock` 文件：写「没装模组」场景的子代理指出的，已经把检查提到上锁之前，测试比的是整个目录的文件。
- `client`、`world`、`sim`、`game` 的 `dev-dependencies` 里有 `real_earth`（测试用它的平地替身）。「依赖里没有」的测试查的是正式依赖，游戏本体只经 `modlist` 装它。
- 合进 `vanilla-spawn` 时它的两份场景测试用了去掉的 `Terrain::stub`、`NewWorld::earth`，改成模组的替身和写明预设，断言没动。

## 端到端（任务 6.3）

release 客户端，分支 `24b3048`，对照 main `8419575`。

- 展示清单 16 个视图（`rust-mc-wt\demo\run.ps1`）：两边都是全部退出码 0、有截图。逐像素比不会完全一样（云在动、生物在走），差得最多的 `4-eat`、`7-penguin-tempt` 两对看了图，内容一样；其余差别在 0.01%～5%。
- 不装 `real_earth`（`--mods` 里去掉它）跑 `terrain-play:vanilla`：默认种子和 `--seed 777` 各一遍，都是"做完，出错 0 处"。
- 不装 `real_earth` 带 `--earth 30.25,120.15`：退出码 1，"世界打不开：没有世界预设 rmc:earth"，没有崩。
- 真实地球的截图没有和 main 的比成：只带 `--earth` 不带视图不会自己截图，两边都跑到超时被我按 PID 结束。真实地球有没有变由哈希和 `--bench` 的面数守着。
