# net-commands 没做的

- 引擎里还有四十多处在服务端就把文字翻译好了（`Host::translate`、`Host::item_name`、`Host::message(String)`，`mob_name` 同样）：发出去的是翻好的字，服务端和客户端语言不同的时候会显示服务端的语言。单人两边是同一个语言，看不出来。改法是把这几处换成 `Text`，最后都变成 `Component`。
- 侧边栏（记分板）和进度提示还是客户端直接读命令引擎（`main.rs` 里 `engine.sidebar()`、`engine.take_toasts()`），原版走 `ClientboundSetObjective`、`ClientboundSetScore`、`ClientboundUpdateAdvancements`。
- `tick sprint` 结束的那句由 `client/src/tick_rate.rs` 放进权威一侧的待发列表：补跑世界的循环还在客户端，服务端线程化时一起搬走。
- 死亡那一行由客户端自己拼好放进聊天栏；原版是服务端发 `death.attack.*`（`ServerPlayer.die`）。要等死亡走包（`ClientboundPlayerCombatKill`）。
- 函数、命令方块说的话和标题发给所有人；`msg`、`title @a[...]`、`tellraw <谁>` 按人发要等服务端里有不止一个玩家。
- 刷屏踢人（`chatSpamTickCount`、`commandSpamTickCount`）、聊天签名、`ServerboundCommandSuggestion` 的频率限制没有。
- 专用服务器还没有世界，命令树里只有用得了的 17 条；接上世界时删掉 `WITHOUT_WORLD`，树改成权限变了才建。它的 `Host::message` 丢掉颜色、`Host::title` 是空的，现在用得了的命令碰不到，那时一起补。
