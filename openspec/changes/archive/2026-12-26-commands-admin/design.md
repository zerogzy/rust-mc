# 设计

## Context

命令引擎在 `sim`，名单和连接在 `server`，`server` 依赖 `sim`，反过来不行。引擎里"玩家"只有一个（`EntityId::Player` 加 `Commands::me`）；专用服务器有多个玩家，但没有世界（`Game`）。原版对照：`net/minecraft/server/commands/{BanPlayerCommands,…,WhitelistCommand}.java`、`commands/arguments/GameProfileArgument.java`、`server/players/{PlayerList,CachedUserNameToIdResolver}.java`、`commands/CommandSourceStack.java`。

## Decisions

### D1 `ServerHost`

`Host` 加 `fn server(&mut self) -> Option<&mut dyn ServerHost>`，默认空。命令逻辑（判断、次序、反馈、返回值）全在 `sim/src/commands/cmd/admin.rs`，`ServerHost` 只管读写：名单、踢人、存盘、停服、空闲、转服、给管理员发话。`server` 给专用服务器实现。没有 `ServerHost` 时（单人）只有 `kick` 注册着，报 `commands.kick.singleplayer.failed`；专用命令树但没有 `ServerHost`（测试里）报 `command.exception`。

### D2 选玩家

`selector/online.rs` 的 `Selector::find_online`，有 `ServerHost` 时从 `Host::players()` 里选（没有时照原来的 `find`），`kick`、`transfer` 和 `GameProfileArgument` 用：

- 名字不分大小写，UUID 照编号；一个都没有报 `argument.entity.notfound.player`。
- `@s` 是执行者；`@a`、`@p`、`@r` 看全部在线的，`name=`、`limit=`、`sort=random`、`team=`、`scores=` 按名字能算的都算。
- 要看位置、朝向、模式、标签、NBT 的条件，和人数超过 `limit` 时按远近挑：服务器还没有世界，报错，不猜（猜错会踢错人）。玩家自己用没有条件的 `@p` 时离得最近的就是自己，照选。

联机乙让引擎放得下几个玩家以后，这个文件换成引擎自己的选择器。

### D3 `Ty::Profiles`

照 `GameProfileArgument.parse`：`@` 开头当选择器，选得到非玩家的（含 `@s`）报 `argument.player.entities`，位置在选择器之后；否则读到空格为止，执行时查 `ServerHost::find_profile`，查不到报 `argument.player.unknown`。

### D4 名字缓存

`name_cache.rs` 照 `CachedUserNameToIdResolver`：`usercache.json`，字段 `name`、`uuid`、`expiresOn`，一个月到期，最多存 1000 个，最近用的在前。玩家进来时记一条。查的次序：缓存 → 账号服务器（配了的话）→ 没有账号服务器时离线 UUID。原版先把名字变成小写再查，所以离线模式下给没进来过的 `Alice` 加白名单，加的是 `alice` 的 UUID，她进不来；照原版做，另在留言板请用户定。查账号服务器占着服务器线程，原版也是。

### D5 反馈

`Ctx::success_admins` 对应 `sendSuccess(…, true)`：先给执行者（控制台总是收，玩家看 `send_command_feedback`），再在 `broadcast-console-to-ops`（控制台发的）允许、规则 `send_command_feedback` 开着时给其他在线的管理员发 `chat.type.admin`；玩家发的而且 `log_admin_commands` 开着时记进日志。封禁原因默认是语言键，要留给客户端翻译，所以用参数本身也是 `Text` 的 `Text::TranslatableWith`（`ftb-essentials-mod` 先合回，本变更原来加的同样的一种去掉了）。

### D6 专用服务器

- `State` 拿着 `Commands`（专用树，不读数据包目录，`function-permission-level` 照配置）和一个空世界的替身（`Level`、`Player`、`Mobs`，视野一律没加载）。每次执行时把两样拿出来，`me` 换成发命令的玩家，执行完放回。
- 控制台是 4 级，玩家是 `ops.json` 里的等级，不是管理员的 0 级。
- 用得了的命令写成一张表 `WITHOUT_WORLD`；有这条命令、有权限但不在表里的，回一行说明，不执行：替身世界上"成功"会骗人。
- `stop` 和玩家发的命令在处理连接的中途执行，只记下"要停"，这一刻走完再关。玩家发的 `stop` 再等 250 毫秒：断开会丢掉还在排队的消息，要让他先收到反馈。
- `kickUnlistedPlayers` 照原版只看白名单，不看是不是管理员；`enforce-whitelist` 关着时不踢。
- `save-all` 现在能存的是四个名单和名字缓存，有存不了的就报 `commands.save.failed`。`save-off` 只记一个开关，接了世界由自动存盘看它。
- 升降管理员和进来时给本人发 `entity_event` 24～28。
- 控制台的字：`words.rs` 是自己写的中文表，表里没有的键照旧显示键和参数。只用在控制台命令的输出上，不改现有日志。

## Risks

- 联机乙在做多个玩家，会改 `selector.rs`、`entity.rs`：这里不改它们的现有函数，只加新文件。
- `Source` 多一个字段、`Text` 多一种，别的命令线合并时要补；留言板说明。
