# 自查记录：shaderpack-core

没派审查子代理（`docs/冲刺.md`「临时例外」第 2 条），任务做完后主代理自查一次。

## 场景对照表

测试在 `crates/shaderpack/tests/`：L = `scenario_shaderpack_loader.rs`，G = `scenario_shaderpack_glsl.rs`，P = `jar_shaderpack_pilots.rs`。

| 能力 | 场景 | 测试 |
|---|---|---|
| loader | 文件夹和 zip 读出来一样 / 坏包返回错误 / 往包外指的路径 | L `folder_and_zips_read_the_same`、`broken_packs_return_errors`、`paths_out_of_the_pack_are_refused` |
| | 认程序和编号 / 维度目录代替根目录 / dimension.properties / 缺的程序往回找 | L `recognizes_program_names_and_numbers`、`dimension_folder_replaces_root`、`dimension_properties_choose_folders`、`missing_programs_fall_back` |
| | 相对和绝对路径 / 环和缺文件 | L `includes_relative_and_absolute`、`include_cycles_and_missing_files_break_one_program` |
| | 认出选项 / 改选项 / 默认值对不上 / 存取选项文件 | L `finds_options_in_source`、`changed_options_edit_their_lines`、`conflicting_defaults_are_not_options`、`option_file_round_trip` |
| | 预设 / 界面布局 | L `profiles_match_option_values`、`profiles_including_each_other_are_an_error`、`screen_layout` |
| | 渲染指令 / 条件里的指令 / 关掉程序 / 自定义贴图 / 不支持的标出来 | L `render_directives`、`conditional_directives`、`disabled_programs`、`custom_textures`、`unsupported_features_are_listed` |
| | 求值 / 随时间平滑 / 写错的表达式 | L `evaluates_expressions`、`variables_are_evaluated_in_dependency_order`、`smooth_over_time`、`broken_expressions_are_dropped` |
| | 写哪些渲染目标 / 约定常量 | L `draw_buffer_comments`、`constant_directives` |
| | 方块 / 物品、实体、粒子 / 标签和渲染层 / 选项的显示文字 | L `block_ids`、`item_entity_particle_ids`、`block_tags_and_layers`、`option_labels_fall_back_to_english` |
| | 两个试点包（读取） | P `derivative_loads`、`iteration_t_loads` |
| glsl | 宏和条件 / 环境宏 / 错误的位置 | G `macros_and_conditionals_expand_like_hand_computed`、`environment_macros_follow_version_os_and_distant_horizons`、`errors_name_the_included_file_and_line` |
| | 画几何的 / 全屏的 / 远景的程序 / 老函数和片元输出 | G `geometry_program_lists_vertex_inputs_at_fixed_locations`、`fullscreen_program_fills_the_screen_with_white_color`、`distant_terrain_program_lists_its_inputs_and_uniforms`、`legacy_texture_functions_and_draw_buffers` |
| | 布局和 SPIR-V 一致 / 采样器 | G `frame_block_layout_matches_spirv_decorations`、`per_draw_uniforms_use_the_fixed_blocks`、`sampler_bindings_match_between_stages_and_manifest` |
| | 位置对得上 / 对不上的输入 | G `varyings_match_by_name_across_stages`、`mismatched_varyings_are_zero_filled_or_truncated` |
| | 顶点输出的深度 / 读深度 | G `vertex_depth_is_reversed_for_main_and_forward_for_shadow`、`depth_reads_are_inverted_and_color_reads_are_not`、`overridden_depth_texture_is_read_as_is` |
| | 逐种写法 / 算出来的值不变 | G `every_legacy_construct_translates`、`translated_code_computes_the_same_values` |
| | 不支持的功能 / 坏源码不崩 | G `unsupported_features_are_named_per_program`、`broken_sources_always_return_a_result`、`deep_nesting_and_exploding_macros_return_errors` |
| | 结果确定 / 命中和失效 / 坏缓存 | G `result_does_not_depend_on_thread_count`、`cache_hits_until_options_or_files_change`、`damaged_cache_is_replaced` |
| | 表是完整的 | G `standard_uniform_table_covers_iris`、P `pilot_uniforms_are_all_in_the_table` |
| | 两个试点包（翻译） | P `derivative_translates`、`iteration_t_translates` |

单元测试 27 个，另外守着调用链层数、核心模式的名字、`noperspective`、内置片段不用包里的同名函数。

## 实施中改过的规格和测试

规格还没合回，但有两句比提案松，收尾说明里报告用户：

- 「两个试点包」原来写列明的只能是带几何或计算着色器的程序。iterationT 的 Low 预设关掉 `GI_RSM` 后，`world1/deferred2.fsh` 调用的 `GI_TemporalFilter` 定义在 `#ifdef GI_RSM` 里，是包自己的错。改成可以列明"包自己的源码有错"的。
- 「表是完整的」要求类型一致。iterationT 把 `hideGUI` 声明成 int，表照 Iris 是 bool，改成这两种算一致。

场景测试的辅助代码改过两处：naga 输出 uniform 块时在外面多包一层结构体，读布局和解释器都要认这一层。断言没有动。

## 核对出来、改掉的

| 现象 | 原因 |
|---|---|
| 指数展开的宏 5 秒没有结果 | 每个记号各自合并一遍"不再展开"的名单 |
| `i++` 拆成 `+ +` | 预处理没把 `++`、`--` 当一个记号 |
| 上万层的调用链、初值链、结构体链会爆栈（通读发现） | 递归没有层数上限 |
| 每层函数里再套很深的表达式会爆栈（CI 上单元测试爆栈后查出来的） | 只限了每一段的层数，没限总层数 |
| 内置片段会调到包里定义的 `transpose`（通读发现） | 片段和包的代码用同一张函数表 |
| `vaColor` 没有乘 `ColorModulator`（对照 Iris 发现） | 漏了 `VanillaCoreTransformer` 那一行 |
| Complementary 24 个程序翻不过 | 没开 `LINEAR_INTERPOLATION`；没声明就用的 `projectionMatrix` 没有认 |

## 仓库外的核对

- 全部 SPIR-V（四个包 750 个模块）过官方 SPIRV-Tools v2026.3 的校验（`shaderc.dll` 里导出的 `spvValidateBinary`，环境 Vulkan 1.1），没有一个不过；先确认了截断的模块会报错。提案里写的 wasm 版只有汇编和反汇编，没有用。
- 同一份中间 GLSL 用官方 shaderc 编，750 个全过。

## 变异检查

先确认没改坏时全部通过，每次只改一处。

| 改坏的地方 | 失败的测试 |
|---|---|
| 主画面的深度不反向 | `vertex_depth_is_reversed_for_main_and_forward_for_shadow` |
| 被顶掉的深度图也反过来读 | `overridden_depth_texture_is_read_as_is` |
| 缓存不核对内容的哈希 | `damaged_cache_is_replaced` |
| 缓存的键不含包的内容 | `cache_hits_until_options_or_files_change` |
| 整数的阶段间变量不写 `flat` | 没有失败：naga 的前端会自己补上，SPIR-V 里的 `Flat` 测试是核对的，结果没变 |

## 没有核对到的

- 没有在显卡上建过管线，也没有看过画面。校验过和语义对是两回事，语义只靠解释器测试守着最容易错的几类。
- 解释器和翻译器都用 naga 的中间表示，naga 输出 SPIR-V 那一步的语义没有另外核对。
