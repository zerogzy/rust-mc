# 自查记录：shaderpack-pipeline

没派审查子代理（`docs/冲刺.md`「临时例外」第 2 条），主代理任务做完后自查一次。

## 场景对照表

文件简写：pl = `shaderpack/tests/scenario_shaderpack_pipeline.rs`，me = `world/tests/scenario_shaderpack_mesh.rs`，ch = `client/src/scenario_shaderpack_choose.rs`，va = `shaderpack/src/values.rs`，sc = `shaderpack/src/shaderc.rs`。

| 需求 | 场景 | 测试 |
|---|---|---|
| 选光影包 | 列出包 | ch `列出包` |
| | 命令行选的包不存在 | ch `命令行选的包不存在` |
| 没选光影包时一切照旧 | 网格数据不变 | me `网格数据不变` |
| 阶段和渲染目标 | 全屏阶段来回交换 | pl `neighbouring_passes_swap_the_two_images`、`swapping_carries_over_between_stages` |
| | 不清除的目标留到下一帧 | pl `kept_target_flipped_once_is_copied_back`、`kept_target_flipped_twice_needs_no_copy` |
| | 一个程序写尺寸不同的目标 | pl `different_target_sizes_in_one_pass_are_an_error`、`size_check_covers_declared_but_unassigned_targets` |
| 几何体走各自的程序 | 程序缺了走回退链 | pl `missing_programs_fall_back` |
| | 程序翻不过也走回退链 | pl `broken_programs_fall_back_with_a_note` |
| | 粒子的先后照包的声明 | pl `packs_choose_what_is_drawn_after_deferred` |
| 地形的顶点数据 | 大面拆成一格一格 | me `大面拆成一格一格` |
| | 方块编号照 block.properties | ch `方块编号照_block_properties` |
| 标准 uniform 的值 | 太阳的位置 | va `the_noon_sun_is_overhead` |
| | 上一帧的矩阵 | va `previous_values_are_last_frames` |
| 编译不卡住画面 | 坏包 | ch `坏包`；视图 `shaderpack:switch` 里真的换过一次坏包 |
| 官方 shaderc | 哈希对不上 | sc `a_library_with_the_wrong_hash_is_not_unpacked` |
| 看得出是光影包画的 | 测试包的画面 | 视图 `shaderpack:test`，九处像素断言（要显卡，不在 `cargo test` 里） |

前五行到「官方 shaderc」的测试不用显卡，CI 能跑。读本机文件的只有 `jar_shaderpack_pilots`（两个试点包，加载官方 shaderc）。

## 自查找出来、改掉的

| 现象 | 原因 | 怎么发现的 |
|---|---|---|
| 源码里有非 ASCII 的名字时翻译器崩 | 词法器按字节切片 | `shaderpack:switch` 换到坏包 |
| 「太阳的位置」「上一帧的矩阵」没有直接的测试，任务却勾了 | 只有相近的测试 | 填场景对照表 |
| 光影包也填树冠空腔，没有测试抓得到 | 少一条断言 | 变异检查 |
| 半透明的实体、粒子不管包怎么声明，一律在水之后画 | 没用上包的设置 | 写和 Iris 的出入清单时逐项查；中间改成过全照 26.3，拍图发现 Derivative 的选中框和裂纹没了，才照包的声明做（D11） |
| 半透明实体往翻过的目标写，却从没翻的那张读 | 同一个判断写了三份，有一份只认水 | 同上；现在只有 `FramePlan::flips` 一处，有断言 |
| 室内视图一进去就崩 | 用了引擎没有的 `glowstone` | 拍图 |

## 变异检查

`mesh.rs` 逐处改、每次只改一处，跑 `scenario_shaderpack_mesh`：

| 改动 | 抓到它的 |
|---|---|
| 打开时 u、v 方向仍合并（两处） | `大面拆成一格一格` |
| 叠加层的面不带标记 | `打开后叠加层单独出面` |
| 树叶不进镂空、仍出树叶片、仍当实心（三处） | `打开后树叶进镂空` |
| 水面仍合并 | `打开后水面不合并` |
| 仍填树冠空腔 | `打开后树冠的空腔留着`（补的） |
| 开关关不回去 | 五条都失败 |
| 关着也出叠加层 | `网格数据不变`、`打开后叠加层单独出面` |
| 关着也不合并 | `网格数据不变`、`大面拆成一格一格`、`打开后叠加层单独出面` |

## 没选包时走到的改动

逐处看过 `gfx`、`client`、`world` 的差异，没选包时多出来的只有：

- 设备打开几何着色器特性；方块贴图数组和生物皮肤图集多一个 `TRANSFER_SRC` 用途，生物顶点缓冲多一个 `STORAGE_BUFFER` 用途。不多占显存。
- 每帧看一次有没有选包（一个空的 `Option`）；`MobDraw` 多一个静态字符串。
- 地形的绘制多一个「换掉管线」的参数，没给时录的命令和以前一样。

画面和帧时间的对照在 `bench.md`。
