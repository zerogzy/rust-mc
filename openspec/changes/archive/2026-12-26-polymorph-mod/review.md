# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| mod-bundled-resources / 模组自带资源 | 读自带的文件 | `modjar/tests/scenario_bundled_resources.rs` `reads_like_a_jar` |
| | 同一个模组也有 jar | 同上 `bundled_wins_over_the_jar` |
| container-render / 容器界面画完以后的事件 | 能合出两样、创造模式 | `client/src/scenario_polymorph.rs` `crafting_results_for_mods`；处理器收到的内容由 `picks_the_second` 的画图守着 |
| container-render / 模组挑合成结果 | 选第二样 | 同上 `crafting_results_for_mods` |
| polymorph / 一种摆法挑一样结果 | 挑第二样 | 同上 `picks_the_second` |
| | 点别处收起 | 同上 `click_elsewhere_closes` |
| | 只有一样 | 同上 `one_result_has_no_button` |
| polymorph / 没装时照原版 | 没有按钮 | 同上 `nothing_without_the_mod` |

另加：`grid_change_recalculates`、`sprites_are_bundled`。

## 搬走的断言

`gui/screen.rs` 的 `polymorph` 删掉，断言都在新文件里：先出第一样、选了出第二样、选项的位置、摆法变了按钮消失。它还打印过"哪些摆法能合出几样"，只打印不断言，没搬。

## 截图

选择条的截图和下一层一起编、一起看的，记在 `realcamera-mod` 的 `review.md`。
