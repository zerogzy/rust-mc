# 自查

照 `docs/冲刺.md`「续期」的放宽，没派审查子代理。场景测试由子代理照规格写，写的时候实现还没有编译过。

## 从 net-backpack 拆出来

原来的变更还包括精妙背包，写完、测过以后才看到 `sophisticatedbackpacks-mod` 在把背包整个搬成模组。背包那一半没有带过来，存在本地分支 `change/net-backpack`。

## 场景对照

规格的 6 个场景在 `crates/client/src/scenario_net_computers.rs` 里都有同名测试：一台真的专用服务器，一到两个真的 `Controller`，CC 电脑跑真的 Lua。屏幕的编解码在 `server/src/sync/cc.rs`，动作的在 `server/src/payloads.rs`。

规格第一版敲的是 `echo hi`，测试败了：CC 没有 `echo` 这个程序。换成自带的 `type rom`，查的还是“敲进去的命令在服务端跑了，结果回到屏幕上”。

## 变异检查

`action::ui` 里不查那台是不是他开着的：`不是他开着的`、`口袋电脑` 败，另外 4 条照过。改回后 `git diff` 干净。

## 看图

debug 客户端单人打开方块的和口袋的 CC 电脑（`--ui-test tech:3,121,5,0,20,cc`、`…,ccpocket`）：字、颜色、中文、光标、侧边两个按钮都对。

## 没测到的

- 联机时窗口里画出来的样子没有自动测试，走查写在收尾说明里。
- 单人的键盘、鼠标输入改了走法，只有编译和上面两张静止的图。
