# 审查记录：compat-bridge

## 场景对照表（任务 9.1）

规格增量 `specs/compat-bridge/spec.md` 的全部场景和对应的测试。文件简写：sc = `crates/jvmbridge/tests/scenario_compat_bridge.rs`（CI 和本机都跑），jar = `crates/jvmbridge/tests/jar_compat_bridge.rs`（只在本机跑，要真 jar）。

| 需求 | 场景 | 测试 |
|---|---|---|
| 哪些 jar 走兼容桥 | 没移植过的 jar 由桥加载 | sc `unported_jar_is_loaded_by_bridge` |
| | 有移植版的只读资源 | sc `ported_jar_is_resources_only` |
| | 带 Mixin 的跳过 | sc `mixin_jar_is_skipped` |
| | 没有要跑的 jar 不启动 JVM | sc `no_jar_no_jvm` |
| | 关掉 Java 模组 | sc `no_java_flag` |
| Java 运行时和 JVM 参数 | 找不到 Java 25 | sc `java_not_found` |
| | 版本太旧的不用 | sc `old_java_is_refused` |
| | 参数是收紧过的 | sc `jvm_args_are_tight` |
| Java 模组注册内容 | 方块和属性 | sc `block_and_properties` |
| | 物品和分页 | sc `items_and_tab` |
| | 复制原版方块的属性 | sc `copies_vanilla_properties` |
| | 一个模组出错不影响别的 | sc `throwing_mod_does_not_affect_others` |
| 形状在注册时算好 | 每个状态的形状 | sc `shape_of_every_state` |
| | 查形状不进 JVM | sc `shape_queries_stay_out_of_jvm` |
| 方块行为回调到 Java | 放置时的状态 | sc `placement_state` |
| | 右键 | sc `right_click_lamp` |
| | 形状更新和连动 | sc `column_connects` |
| | 计划刻 | sc `scheduled_tick` |
| | 工具磨损 | sc `tool_wears` |
| | 没重写的不进 JVM | sc `plain_stays_out_of_jvm` |
| 继承原版方块类 | 直接用原版类 | sc `vanilla_trapdoor_class`、`vanilla_trapdoor_outlines` |
| | 手打不开的 | sc `iron_trapdoor_needs_redstone` |
| | 重写以后调 super | sc `override_calls_super` |
| | 台阶叠成双层 | sc `slabs_stack` |
| 回调出错不影响游戏 | 右键时抛异常 | sc `exception_in_right_click` |
| 窗户原 jar 和移植版一致 | 注册的内容一致 | jar `windows_registry_matches_port` |
| | 每个状态的形状一致 | jar `windows_shapes_match_port` |
| | 放置和右键一致 | jar `windows_operations_match_port` |
| 活板门和小径直接能用 | 活板门注册齐 | jar `trapdoors_registered` |
| | 活板门能放能开 | jar `trapdoors_place_and_open` |
| | 小径注册齐 | jar `paths_registered` |
| | 小径的形状和刻痕 | jar `paths_shapes_and_carving` |
| | 画面和试玩 | 端到端：测试视图 `bridge:show`、`bridge-play:trapdoor`、`bridge-play:path`（7.2） |
| 链接检查 | 缺了会报 | sc `link_check_reports_missing`（跑 `tools/链接检查/LinkCheckTest.java`） |
| | 试点 jar 不缺 | jar `pilot_jars_link` |

需求正文里没有单独场景的另有三条测试：sc `placed_neighbor_and_removal_callbacks`、`random_tick_callback`、`missing_class_in_right_click`。

## 窗户原 jar 和移植版对照（任务 6.3）

逐项对照时对不上的，都查了 jar 的字节码再定谁改：

| 差别 | jar 里是什么 | 谁错 | 怎么改 |
|---|---|---|---|
| 86 个方块的抗爆（矮墙、卷帘、百叶窗、箭孔、哥特窗、铁百叶窗） | `strength(0.2, 1)`、`(0.3, 1)`、`(0.5, 2)`、`(1.5, 2)` | 移植版：把硬度又写了一遍 | 改 `mods/mcwwindows/src/table.rs` |
| 方块登记的先后 | `<clinit>` 从 `oak_window` 开始 | 移植版：照 javap 里 lambda 的排列抄的，正好整个倒过来 | `mods/mcwwindows/src/lib.rs` 倒着走表；存档按名字存，不受影响 |
| `WindowBarred` 的活塞推动反应 | 重写了 NeoForge 的 `getPistonPushReaction(BlockState)`，返回 `POPPED` | 桥：只看了 `Properties` | `Commit.java` 改成问方块自己 |
| 16 种马赛克玻璃的挡光 | 继承 `TransparentBlock.propagatesSkylightDown`，恒为 true，挡光 0 | 桥：只认模组类自己重写的，原版父类重写的没算 | `Commit.java` 每个状态都用 Java 算出来的挡光 |

改完以后三个窗户场景全部通过，测试没有改动。
