# 自查记录：shaderpack-distant

没派审查子代理（`docs/冲刺.md`「临时例外」第 2 条），主代理任务做完后自查一次。

## 场景对照表

文件简写：di = `shaderpack/tests/scenario_shaderpack_distant.rs`，gl = `shaderpack/tests/scenario_shaderpack_glsl.rs`，ja = `shaderpack/tests/jar_shaderpack_pilots.rs`，ch = `client/src/scenario_shaderpack_choose.rs`。「视图」是客户端 `--ui-test` 里的像素断言，要显卡，不在 `cargo test` 里。

| 需求 | 场景 | 测试 |
|---|---|---|
| 远景由光影包画 | 远景是包画的 | 视图 `shaderpack:test:far`（远处的地至少占五十分之一） |
| | 远处的水 | 视图 `shaderpack:test:sea`；di `distant_water_uses_its_own_program_or_falls_back_to_terrain` |
| | 没有远景程序的包 | di `a_pack_without_distant_programs_draws_no_distant_terrain` |
| 远景给包的数据 | 材质编号 | ch `远景的材质编号` |
| | 远平面 | di `the_far_plane_follows_the_render_distance` |
| | 关掉远景 | di `turning_distant_terrain_off_hides_the_macro` |
| 远景的深度 | 读到画外 | gl `depth_fetched_outside_the_image_is_zero` |
| | 用深度还原位置 | 视图 `shaderpack:test:far`（还原的距离不对的像素是 0 个） |
| 近处和远景接得上 | 没有缝 | 视图 `shaderpack:test:far`（地面里露出天空的缝是 0 处） |
| 阴影里的远景 | 开关 | di `distant_shadows_follow_the_switch` |
| 计算着色器 | 先后和组数 | di `computes_run_before_their_fullscreen_program`、`a_compute_only_pass_flips_nothing`、`setup_and_shadow_computes_have_their_own_place` |
| | 写进去的读得到 | 视图 `shaderpack:test`（第七个色块） |
| | Derivative 的 deferred4 | ja `derivative_runs_its_compute_filters` |
| 没选光影包时不变 | 对照 | 16 个展示视图和 main 逐张比 |
| 翻译不了的说清楚 | 不支持的功能 | di `an_unsupported_compute_is_skipped_alone`；gl `unsupported_features_are_named_per_program` |
| | 坏源码不崩 | gl `broken_sources_always_return_a_result` |

不要显卡和本机文件的测试由 CI 跑；`ja` 那一份要读本机的试点包，在本机跑；视图要显卡，单独拍。

## 自查找出来、改掉的

| 现象 | 原因 | 怎么发现的 |
|---|---|---|
| Derivative 画面最外圈有暗纹 | 读画外的深度得到 0，换算以后成了 1 | 拍四个包的远景；第二步误写成包自己的问题 |
| 选包后稍远的甘蔗、花草变成白色方柱 | 图集里大图只抄了第 0 级，更小的几级是白底 | 拍 BSL、Complementary 的水边；用临时小包把各级的透明度画出来 |
| 选包后视距外什么都没画 | 第二步的取数代码跳过了远景的面，任务却勾了 | 写这一步的提案时读代码 |
| `frustum_planes` 的说明挂到了别的函数上 | 新函数插在说明和函数之间 | 逐行看差异 |

## 变异检查

| 改动 | 抓到它的 |
|---|---|
| 去掉图集大图的补级 | 视图 `shaderpack:test`：28256 个像素是空的 |

## 没选包时走到的改动

逐行看过 `gfx`、`client` 的差异，没选包时多出来的只有：

- 设备打开 `shaderStorageImageExtendedFormats`；
- `cull.wgsl` 多几次标志位的判断，标志位是 0 时出的命令和以前一样；
- `terrain.rs` 的 `cull_view_proj` 没选包时原样不变。

不多占显存。
