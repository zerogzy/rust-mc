# 欠的

## 和原版一样但容易误会的

- 离线模式下给从来没进来过的 `Alice` 执行 `whitelist add Alice`（`ban`、`op` 也一样），加进去的是小写 `alice` 的 UUID，她还是进不来。原版 `CachedUserNameToIdResolver` 先把名字变成小写再算离线 UUID。进来过一次，或者配了账号服务器，就没有这个问题。用户 2026-12-26 定了照原版。
- `enforce-whitelist=true` 时，不在白名单里的管理员也会被踢（`kickUnlistedPlayers` 只看名单），但他能再登录。
- `ban @s`、`op @s` 报"只能选玩家"（`GameProfileArgument` 不认 `@s`），`kick @s` 可以。

## 等别的变更

- **世界**：控制台和玩家现在只能用这 15 条加 `help`、`list`，别的回一行"还没有接上世界"。接世界时把 `dedicated/commands.rs` 的 `Seen` 换成 `Game` 的宿主，删掉 `WITHOUT_WORLD`。
- **`save-all`、`save-off`**：`save-all` 只存名单和名字缓存；`State::auto_save` 记着开关，还没有自动存盘看它。
- **选择器**：服务器上按位置、模式、标签、NBT、进度选玩家报"还没有"。引擎里能放几个玩家以后删掉 `selector/online.rs`。
- **`transfer`**：客户端收到包还不会换服务器，`accepts-transfers` 也没有用处，归多人界面那条线。
- **单人对局域网开放**：`ServerHost::is_published`、`is_owner` 留好了，`open-to-lan` 实现它们，`kick` 就能用。
- **补全**：`commands`、`command_suggestions` 两个包有了，服务器还不发；`suggest` 对档案参数只列 `@a`、`@p`、`@r` 和自己，不列名单里的名字。升降管理员时原版还重发命令树，这里只发 `entity_event`。

## 和原版不一样的

- 系统消息没有颜色和斜体：协议的 `Component` 没有样式，报错不是红的，给管理员的通知不是灰色斜体。
- 控制台的字是自己写的中文表（`words.rs`），原版是英文。日志里别的行照旧显示语言键。
- `save-all` 有名单存不了时报 `commands.save.failed`，原版只看区块；这里没有区块。
- 别的命令（`gamerule`、`time` 等）成功时还不告诉其他管理员，只有这 15 条走 `success_admins`。
- 玩家改名后进来，原版说 `multiplayer.player.joined.renamed`，这里没有。
- 原版踢人、停服时把同一条连接上先发的消息送完；这里断开会丢掉还在排队的，`stop` 用等 250 毫秒绕过去，网络很慢时仍可能收不到反馈。
- 向账号服务器查名字时占着服务器线程（原版也是），最久 20 秒左右。
