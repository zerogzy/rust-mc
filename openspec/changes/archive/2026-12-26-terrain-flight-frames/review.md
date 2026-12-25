# 自查：terrain-flight-frames

主代理做完后自查一次（`docs/冲刺.md`「临时例外」，不派审查子代理）。

## 看了什么

- `crates/client/src/glass.rs` 的全部改动（21 行），对着 26.3 的 `LevelRenderer.scheduleTranslucentSectionResort`、`scheduleResort`、`TranslucencyPointOfView`、`Octree.isClose`、`SectionOcclusionGraph.addSectionsInFrustum` 逐句核对。
- 子代理写的 `scenario_translucent_sorting.rs`：十个测试，前提（远近反过来、近处、同一行、没跨区段）都在测试里先断言了。
- 分支上和 main 的全部差别：只有 `glass.rs`、场景测试、`main.rs` 挂模块的两行、诊断程序 `count_overlap.rs`、文档。临时诊断（`profile`、`world`、`game`、`assets`、`client` 里的计时和开关）全部还原了，`git status` 是干净的。

## 发现的和处理

1. **"哪一侧变了才排"没有测试守着**。变异检查里去掉这一条，最初的九个测试都过：相机"进入"同一行的那一步，被"同一行换格就排"顺带满足了。能单独守住它的是"离开"同一行的那一步。规格加了一个场景，子代理补了一个测试，再跑变异，四种各有测试失败。
2. **出了视野再回来的区段**：不在近处、不同行、哪一侧也没变的，回来时不重排，面的次序是它上次在视野里时排的。原版一样（只查视野里的区段，`TranslucencyPointOfView` 没变就不排）。没改。
3. **和原版的三处不同**（主线程当帧排、每帧全查不轮着查、新区段第一次用时排）写在 design.md D1，都只会让次序更新得更早，不会更晚。
4. **近处的判定**用的是相机所在区段的中心，不是相机位置，边界是开区间，和 `Octree.isClose` 一致；测试里按同样的定义断言了前提，但"正好在 32 格边界上"没有单独的场景。

## 变异检查

同一个测试程序里临时加开关，各跑一遍（开关已删）：

| 去掉的 | 失败的测试 |
|---|---|
| 近处 | `close_section_resorts_on_every_block_change`、`resort_bumps_version` |
| 同一行 | `far_section_in_same_row_resorts_on_every_block_change` |
| 哪一侧变了 | `far_section_resorts_when_camera_leaves_its_row` |
| 换格时全排（旧规则） | `far_section_off_row_keeps_order_on_block_change`、`far_section_without_resort_keeps_version`、`far_section_resorts_when_camera_changes_side`、`far_section_resorts_when_camera_leaves_its_row` |

## 没查的

- 没有并排对着原版看过半透明面的先后；依据是源码。
- 画面上"远处区段的次序更新得晚"有没有看得出来的毛病，只看了展示视图的截图，没有专门找玻璃、冰多的地方飞。
