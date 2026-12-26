# 自查记录

照 `docs/冲刺.md`「临时例外」第 2 条，主代理自查一次，没派审查子代理；场景测试由两个子代理照规格和原版源码写，没看实现的结果凑。

## 场景对照

| 需求 | 测试 |
|---|---|
| world-border：大小和渐变、挡住移动、受伤、不能动、出生点、颜色、红边、存读 | `crates/game/tests/scenario/world_border.rs`（41 条） |
| world-border：远处不画、近的才画、贴图不跟着相机跑 | `crates/client/src/border.rs` 的单元测试（3 条） |
| commands-world-rules：四条命令，从 `Game::command` 进 | `crates/game/tests/scenario/commands_world_rules.rs`（40 条） |
| 两边的「随存档」：真的关掉世界再打开 | `crates/client/src/scenario_world_rules.rs` 的 `border_and_forceloads_survive_reopen` |

视图 `commands:border`、`commands:world` 把命令逐字打进聊天栏，走到墙跟前，退出码都是 0。截图看过：墙是滚动的箭头纹，变大时是绿色，屏幕四周发红；箱子和火把复制过去，牛散开，远处的区块加载着。上下黑边是光影预设的宽银幕。

## 写测试时找出来、已改的

1. `/spreadplayers` 的随机数几乎总是 0：种子只有 32 位却当 53 位用，全挤在范围的西北角。
2. 小数正好一半时，Java 往上进、Rust 取偶数；加了 `java_fixed`，以前写的 `/tick` 几处一起改。
3. 弹丸、烟花、酒瓶一步里先出边界、再撞上外面的方块时，原来算撞在方块上；原版收回到边界上。
4. 边界外的生物、盔甲架、展示框、`interaction` 实体，原版不能打也不能点，原来漏了。
5. 推到边界外的方块，原版停在 `moving_piston`；断电时活塞不等它，粘性活塞让它当场落定。
6. 时间参数太小的报错，两个数的次序写反了（早就有的）。

规格也照原版改过两次：从边界里往外放方块、往外面的空气里推方块，原版都可以。

## 变异检查

在 24 处判断上加临时的环境变量开关（查完已还原），每个单独起一个进程跑 game 的场景测试；都不开时 213 条全过。抓到 22 处。

- 没抓到的"已经在外面就不挡"：补了 `player_outside_passes_the_other_edge`。
- 没抓到的"整块的先放、靠着别的方块的后放"：`Edits` 等一批全放完才检查站不站得住，次序不影响结果。次序照原版留着，没有测试守它。
