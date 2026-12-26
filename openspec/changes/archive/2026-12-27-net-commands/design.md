# net-commands 设计

照的是 26.3 的 `ServerGamePacketListenerImpl`（`handleChat`、`handleChatCommand`、`handleCustomCommandSuggestions`）、`Commands.sendCommands`、`ClientboundCommandsPacket`、`ClientSuggestionProvider`、`CommandSuggestions`。

## Goals / Non-Goals

**Goals**：聊天栏的一来一回全部走包；客户端补全不碰命令引擎；单人和专用服务器同一份代码。

**Non-Goals**

- 引擎里一部分字是在服务端翻译好的（`Host::translate`、`Host::item_name`、`Host::message` 收的是字符串）。单人时服务端用的就是客户端的语言，没有差别；联机时会是服务器的语言。改它要动四十多处命令，归命令乙的规格，记在 `debt.md`。
- 侧边栏、进度提示还读命令引擎，归记分板和进度那一批。
- 刷屏踢人（`TickThrottler`）、聊天可见性、聊天签名。
- 多人时 `say`、`tellraw` 各发给谁：`Game` 现在只有一个玩家，发给所有人和发给他一样。

## Decisions

### D1 一行怎么走

客户端：`Controller::say(line, world)` 去掉不允许的字符，`/` 开头的发 `ServerboundChatCommand`（不带 `/`），别的发 `ServerboundChat`。原版的输入框不收这些字符，我们的收 `§`，不去掉的话会被服务端断开。

服务端：`Server::poll` 认出这三种上行包（命令、聊天、问补全），放进 `Server::inbox`。`Server::requests(&mut Game, &mut World)` 逐个办。分成两步是因为 `receive` 拿不到世界，执行命令要世界。

什么时候办：一刻开头 `receive` 之后办一次；另外客户端发出去以后当场办一次（`Controller::pump`）。原版的服务端在两刻之间也处理包（`MinecraftServer.waitUntilNextTick`），刻速调到 1 时命令不等一秒；这里也一样。

回话：执行前后 `Game::cmd.chat` 里的行（`say`、`tellraw`）发给所有人，反馈只发给发命令的人，先前者后后者，次序和原来一样。每刻里函数说的话、规则改动、冲刺结果也在 `cmd.chat` 里，由 `Server::chat(&mut Game)` 在 `send`、`send_changes` 之前取走发出去；`cmd.titles` 同样。

### D2 `Game::command` 分成两步

`Game::run_line(line, world, tr) -> Vec<Feedback>` 只执行，不把反馈变成字；`Game::command` 照旧返回变成字的行，里面调它。服务端用前者，反馈原样变成 `Component`，由客户端翻译。`tr` 只用来写模组开的界面的标题，服务端给权威自己的语言表。

### D3 文字的颜色

`Component` 加 `Styled { color: u32, text }`，编码是第 3 种：4 字节颜色加里面的文字。原版的样式还有粗体、点击事件等，现在聊天栏一行只有一种颜色，用不上，不加。`feedback(&Feedback)`：失败的外面包一层红色（`sendFailure`），自己有颜色的用自己的。

编码变了，`PROTOCOL_VERSION` 改成 4，`HANDSHAKE_VERSION` 改成 `26.3/4`。

物品的名字（`Text::ItemName`）：改过名的发改过的名字；其余发 `item.<命名空间>.<路径>`。原版知道是方块物品，发 `block.…`；我们的注册表不记这个，所以客户端没有 `item.…` 这一条时改查 `block.…`，再没有就写路径。

### D4 命令树

`sim::commands::share`：`SharedTree { nodes, root }`，一个节点有名字、参数类型（名字、属性字节、补全从哪来）、能不能执行、要不要权限、重定向和子节点。`sim` 不依赖 `protocol`，由 `crates/server/src/chat.rs` 换成包，客户端换回来。

- `Commands::share(level, keep)`：只留这个权限能用的节点；重定向到看不见的命令时不写重定向，照 `fillUsableCommands`。
- `CommandDispatcher::share(source)`：模组指令，条件照 `requires`。
- `Game::command_tree()`：模组的在前，和模组重名的原版命令不放进去，和执行时的先后一致。

参数类型写原版的名字，属性照原版各 `ArgumentTypeInfo` 的编码（整数的上下限标志、`string` 的三种、`entity` 的两个标志等）。和原版不一样的：`resource_or_tag_key` 的属性空着，引擎的这个类型不记是哪个注册表。

补全从哪来：候选要看服务端状态的写 `minecraft:ask_server`：数据包、数值提供器、进度、条件、伤害种类，和模组用 `suggests` 自己给候选的。

什么时候发：`sync/commands.rs` 的 `Seen` 记着发的时候的权限等级和事件总线是哪一份，变了就重发。原版在进来、权限变、重载数据包时发；我们的树不随数据包变，重载不用发。专用服务器在进来、`op`、`deop` 时发，只放没有世界也能用的命令；它的树不变，启动时按五个等级各建一份。

### D5 客户端补全

`sim::commands::share::ClientTree` 从 `SharedTree` 建：把类型的名字换回读法。`suggest(input, names) -> Suggested { list, ask }`：`list` 是本地就知道的（字面量、类型自带的写法、在线的人），`ask` 是后面还有要问服务端的。

- 要查服务端数据才知道对不对的类型（附魔、伤害种类、战利品表、数值提供器），客户端只看写法：一个 id，或者一段 NBT。
- 不认识的类型当成一个词，补全去问服务端，以后加类型不用两边一起改。

聊天栏的 `hints(before)` 照旧给下一个词的全部候选，由聊天栏按开头筛。要问的时候记在 `replica.commands` 里，每帧由 `Controller::ask` 发 `ServerboundCommandSuggestion`，回答到了聊天栏重算一次。问的是 `/` 加前几个词加一个空格，一个词只问一次；原版每按一键问一次，筛出来的一样。回答的编号对不上的扔掉（`completeCustomSuggestions`）。

单人时 `ask` 之后当场 `pump`，同一帧就有回答。

### D6 玩家列表

`Server` 在玩家进出时发 `ClientboundPlayerInfoUpdate`、`ClientboundPlayerInfoRemove`，写法和专用服务器的一样，两边共用 `chat.rs` 里的函数。客户端记在 `replica.chat.players`，补全的玩家名从这里来。

### D7 客户端显示

`replica/chat.rs` 攒着收到的行和标题，每帧由 `App` 取走加进聊天栏、交给 `Titles`。`overlay` 为真的显示在快捷栏上方。`client/src/component.rs` 把 `Component` 翻译成字和颜色。

死亡那一行原来由客户端塞进 `Game::cmd.chat`，改成直接进聊天栏：它本来就是客户端自己写的。

守护测试：`client` 的非测试代码里不许出现 `engine.suggest`、`suggest_mod`、`game.command(`、`cmd.chat`、`cmd.titles`。例外只有 `tick_rate.rs` 里冲刺结束那一句：补跑世界的循环还在客户端，它是权威那一侧往待发列表里放话，服务端线程化时一起搬走。

## Risks

- 两边都加行的文件（`sync/mod.rs`、`replica/mod.rs`、`level_server.rs`）会和 `chunk-sync`、`entity-sync` 撞，后合的留两边。
- `multiplayer-screens` 也有把 `Component` 变成字的函数，后合的合成一份。
