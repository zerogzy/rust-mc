# 自查记录

照 `docs/冲刺.md`「临时例外」第 2 条，主代理自查一次，没派审查子代理。

## 场景对照

| 需求 | 测试 |
|---|---|
| 权威一侧：改难度、锁、改规则、允许命令、两种模式、存档 | `crates/game/tests/scenario/world_options.rs`（21 条） |
| 三个界面、弹窗、确认丢弃、随存档、改过名的译文 | `crates/client/src/scenario_world_options.rs`（37 条） |

视图 `commands:options`、`commands:options-rules`、`commands:options-lock` 走真实的点击和打字，退出码都是 0，截图看过：三页的次序和字、锁的图标、弹窗盖在上面、规则页写错时的红字和提示、"完成"变灰。上下两条黑边是光影预设的宽银幕，不是菜单画的。

## 测试和自查找出来、已改的

1. 交改动给世界的 `apply` 原来写在界面目录里，"界面代码不直接改背包和世界"那条读源码的检查抓到了。连同 `Values`、`WorldEdits` 移到 `game::world_options`，界面只发 `Cmd`。
2. 规则和类别的译名查不到：26.3 的语言文件里还是旧键，补上 `lang/deprecated.json` 那一步，规格加了一条。
3. 视图的两处前提写错了：测试世界的默认模式本来是创造；要点的规则在屏幕外，改成先搜索。

## 通读对原版

对着 `WorldOptionsScreen`、`AbstractGameRulesScreen`、`InWorldGameRulesScreen`、`RestrictionsScreen`、`PopupScreen`、`ServerGamePacketListenerImpl`、`IntegratedServer` 看了一遍：

- 应用的次序一样：难度、锁、允许命令、默认模式、个人模式。
- 难度和锁房主不看权限，规则看；服务端读不成的那一条跳过，其余照改。
- 关掉"允许命令"时，默认模式退回打开页面时的值，个人模式变成那个默认模式。
- 有框写错时改了搜索，"完成"就一直是灰的：原版重新建了框，旧的错误去不掉，照搬。

## 变异检查

在 18 处判断上加临时的环境变量开关（查完已还原），一次开一个，跑上面两组测试；都不开时全过。抓到 17 处。

没抓到的 1 处是"个人模式没改就不交"：界面能走到的输入里，个人模式没改时前面几步也不会让它变，交不交结果一样，没补测试。
