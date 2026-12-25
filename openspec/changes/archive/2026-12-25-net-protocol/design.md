# net-protocol 设计

原版类名都指 26.3（`reference/原版源码-26.3/net/minecraft/`），NeoForge 指 `reference/NeoForge-26.3`。

## Context

- `crates/net` 给的是：16 条可靠通道、1 条不可靠通道，通道之间没有先后；`try_send`、`try_recv` 都不等网络；`net::Packet` 在内存通道上原样递过去，在网络上由后台线程编码，而且编码函数不能报错。
- 原版只有一条有序的流，很多做法靠"先发的先到"成立。这里要自己补上这个前提（D3）。
- 游戏现在是一个进程，没有协议层。模组只有 `crates/sim/src/hooks/payload.rs` 的 `play_to_server`。

## Goals / Non-Goals

目标：把协议框架搭好，在内存、QUIC、WebSocket 上测通；接口的名字和语义照 26.3 和 NeoForge。

不做：拆分游戏、游戏阶段的具体包、账号验证、加密握手（传输层有 TLS）、聊天签名、状态查询、换压缩格式。

## Decisions

### D1 模块和对应的原版类

| 文件 | 内容 | 对应 |
|---|---|---|
| `buf.rs` | `FriendlyByteBuf`（写）、`ByteReader`（读） | `FriendlyByteBuf`、`RegistryFriendlyByteBuf` |
| `codec.rs` | `StreamCodec`、`byte_buf_codecs` | `network.codec` |
| `component.rs`、`uuid.rs` | `Component`、`Uuid`、`GameProfile` | `Component`、`UUIDUtil` |
| `info.rs` | `ConnectionProtocol`、`PacketFlow`、`PacketType`、`ProtocolInfoBuilder`、`ProtocolInfo`、`BundlePacket` | `network.protocol` |
| `connection.rs` | `Connection`、`ConnectionHandle` | `Connection`、`ProtocolSwapHandler` |
| `packets.rs` | 登录、配置、游戏三个阶段框架自己的包 | `protocol.login`、`configuration`、`common`、`game` |
| `registry.rs` | `RegistryAccess`、`RegistrySnapshot`、`KnownPack`、`SYNCHRONIZED_REGISTRIES` | `RegistryDataLoader`、NeoForge `RegistrySnapshot`、`RegistryManager` |
| `payload.rs` | `CustomPacketPayload`、`PayloadRegistrar`、`NetworkRegistry`、`PayloadContext` | NeoForge `network.registration`、`network.handling` |
| `negotiation.rs` | 协商 | NeoForge `network.negotiation.NetworkComponentNegotiator` |
| `task.rs` | `ConfigurationTask`、`RegisterConfigurationTasksEvent` | 同名；NeoForge 的 `ICustomConfigurationTask` 并进前一个，发消息用连接的句柄 |
| `server.rs` | `ServerConnectionListener` | `ServerConnectionListener`、`ServerLoginPacketListenerImpl`、`ServerConfigurationPacketListenerImpl`、`ServerCommonPacketListenerImpl` |
| `client.rs` | `ClientConnection` | `ClientHandshakePacketListenerImpl`、`ClientConfigurationPacketListenerImpl`、`ClientCommonPacketListenerImpl` |
| `distributor.rs` | `PacketDistributor` | 同名 |

不加第三方依赖。离线 UUID 要的 MD5 自己写（约 50 行，只用来算名字，不用于安全）。

和 Java 不同的写法：
- 读和写分成两个类型。Java 的一个 `ByteBuf` 两头用，Rust 里读的是借来的切片，不用复制。
- 包不实现接口。包号、通道、是否终结这些登记在包表里，按 Rust 类型查；任何 `Send + Sync + 'static` 的类型都能当包。
- 包用 `Arc` 递，同一个包发给很多人不用复制。

### D2 阶段和状态机

阶段照 `ConnectionProtocol`。握手由传输层做完（游戏版本不同在那里就被拒），协议从登录开始。每个 `Connection` 有入站和出站两张包表，可以处于不同阶段。发出终结包（`isTerminal`）后出站变成没有包表，要等 `setup_outbound_protocol`；收到终结包后入站同样，照 `ProtocolSwapHandler`。

```
客户端                                   服务端
hello(名字, UUID)              ──登录──▶  检查名字、人满；重名先踢旧的，等它离开
                               ◀────────  login_finished(档案) ■
入站=配置；login_acknowledged ■ ───────▶  出站=配置，入站=配置
出站=配置
brand、client_information      ───────▶
                               ◀────────  modded_network_query
modded_network_query 的回答     ───────▶  协商；失败：setup_failed + disconnect
                               ◀────────  modded_network(结果)、brand、update_enabled_features
                                          任务依次执行（D6）
                               ◀────────  finish_configuration ■
组装注册表，入站=游戏
finish_configuration ■         ───────▶  出站=游戏，再查一次重名和人满，入站=游戏
出站=游戏                                 交给调用方：玩家进来了

回到配置：
                               ◀────────  start_configuration ■，出站=配置，玩家移出世界
入站=配置；configuration_acknowledged ■ ▶ 入站=配置，从 modded_network_query 重来
```

■ 是终结包。每一步在对应阶段之外收到都断开。

重新配置时协商也重做、结果替换旧的。NeoForge 的客户端每条连接只初始化一次，那是为了防两条路径重复插网络过滤器，这里没有过滤器。

### D3 通道和先后

登录、配置阶段只用 0 号通道，所以这两个阶段里和原版一样"先发先到"。游戏阶段：

| 通道 | 内容 | 为什么单独一条 |
|---|---|---|
| 0 控制 | 阶段切换、保活、ping、断开、进世界、换维度 | 不能被大块数据堵；切换要有唯一的先后 |
| 1 区块 | 区块数据、卸载、光照、方块改动、方块实体数据 | 数据最大。改动和整块数据必须同一条，否则改动先到会被旧的整块盖掉 |
| 2 实体 | 生成、移除、数据、装备、乘坐；超过不可靠通道单条上限的移动 | 生成要先于数据 |
| 3 玩家动作和容器 | 服务端收：挖、放、用、换手持格、点容器；客户端收：背包、容器、打开界面 | 先换物品再使用，两者有先后，不能拆开 |
| 4 聊天和命令 | 聊天、命令、补全、玩家列表 | 不急，不该堵操作，也不该被区块堵 |
| 5 世界杂项 | 声音、粒子、时间、天气、标题、记分板 | 丢不得但和别的没有先后 |
| 6 模组消息 | 全部 `custom_payload` | 模组之间的先后照原版保留；大消息只堵模组自己 |
| 7～15 | 不用，收到就断开 | 留着以后分 |
| 不可靠 | 移动、朝向 | 丢了下一刻有新的 |

接收方每次都用 `try_recv` 轮流读全部通道，不会出现"一条不读堵住整条 WebSocket"。

**栅栏**。通道之间没有先后，所以阶段切换和换维度要有办法保证"在它之前发的都先到，在它之后发的都后到"。包表里标了 `fence` 的包（终结包都算）这样发：出站是游戏阶段时，先在 1～6 号通道各放一个标记，再在 0 号通道发这个包。接收方在某条通道上读到标记，就把这条通道后面的消息放进等待区，照样继续读；0 号通道读到栅栏包，等 1～6 号都到了标记才交出去，然后放开。这样读永远不停，不会互相等死。

等待区占的字节有上限（默认 32 MiB），超过就断开。

不可靠消息带一个字节的"第几次进游戏阶段"，对不上的丢掉，免得上一次的移动包串进来。先后由包自己带的刻数管，框架不管。

配置结束时，客户端发完 `finish_configuration` 马上可以发游戏阶段的包，它们走别的通道，可能先到服务端。服务端只有在自己发过 `finish_configuration` 之后才把 1～6 号通道的消息放进等待区，其他时候收到就断开。

### D4 线上格式

- 0 号通道：`阶段(1 字节) + VarInt(包号+1) + 内容`。阶段是登录 0、配置 1、游戏 2，用来查出阶段对不上的包，而不是把它当成另一种包解码。
- 1～6 号通道：`VarInt(包号+1) + 内容`，只在游戏阶段用。
- 不可靠：`第几次(1 字节) + VarInt(包号+1) + 内容`。
- 包号位置是 0 的是框架自己的：`0 0` 空消息（编码失败时占位，收到忽略），`0 1` 栅栏标记。
- 内容解完还有剩余字节是错误，照 `PacketDecoder`。
- 成包：一条消息里放"个数 + 各个子包"，最多 4096 个，子包必须都在同一条通道，不能有栅栏包，不能再套成包，至少一个。原版是在流里放两个分隔包，因为它只有一条流；这里一条消息本来就是整体送达的。

包号按加入包表的顺序从 0 分配，照 `ProtocolInfoBuilder`。两端的包表来自同一个游戏版本，版本不同在握手时就被拒。

`custom_payload` 的内容是 `名字 + 内容`，照原版。以后可以用协商出来的编号代替名字，省十几个字节，这一步不做。

### D5 编码在哪里做、错了怎么办

- 网络：把"包表 + 包号 + `Arc<包>`"交给 `net`，由它的后台线程编码，不占游戏线程。
- 内存通道：同一个对象原样递过去，对端直接取出 `Arc<包>`，不编码。
- 强制编码（`force_encode`）：在内存通道上当场编码成字节再发，对端照网络的路径解码。
- 不可靠包当场编码，因为要知道有没有超过 `net::MAX_UNRELIABLE`；超过的改走 2 号通道。

`net::Packet::encode` 不能报错。编码失败或者超过单条上限时，输出换成空消息，把原因记进这条连接共用的位置，下一次 `tick` 看到后带着原因断开。包表里标了 `skippable` 的只跳过，照 `SkipPacketException`。

单条上限用 `net::Limits::max_message`，默认 8 MiB，和原版 `CompressionDecoder.MAXIMUM_UNCOMPRESSED_LENGTH` 一样。NeoForge 的 `GenericPacketSplitter` 是为了绕开原版更小的上限，这里不需要，传输层自己会分片。

`net` 的发送队列满时，协议层自己排队，每条通道一个队列，总量上限默认 64 MiB，超过就断开。`ConnectionHandle::queued_bytes` 给出排了多少，发区块的一方据此停下。

解码防护：个数、长度不按对方声明的分配（预分配上限 65536，照原版），个数比剩余字节还多直接报错；嵌套的文字最多 16 层；不是 UTF-8 的字符串报错（原版换成替代字符，这里有意不同：坏数据早点断开）；每次 `tick` 每条连接最多处理 4096 条消息。

`Identifier` 的字符串是永久驻留的，客户端每次发一个新名字，服务端内存就永久多一份。所以服务端方向的 `IDENTIFIER` 解码只认已经有的名字（`Identifier::get`），没有就报错；协商里的通道名、模组名用普通字符串。

### D6 配置阶段的顺序

照 NeoForge 补丁后的 `ServerConfigurationPacketListenerImpl.startConfiguration`：

1. 协商（D7）。
2. `brand`、`update_enabled_features`。
3. 任务，一个完成才开始下一个：
   1. `neoforge:sync_registries`：内置注册表的编号对照。内存通道跳过。
   2. `minecraft:synchronize_registries`：`select_known_packs` 一问一答，然后每个数据驱动的注册表一个 `registry_data`，最后 `update_tags`。
   3. `RegisterConfigurationTasksEvent` 收集的任务。框架自己的两个在最前：`neoforge:sync_config`（内存通道不发）、`neoforge:check_feature_flags`（内存通道跳过）。
   4. `prepare_spawn`：问调用方出生点准备好没有，每次 `tick` 问一遍。
   5. `join_world`：发 `finish_configuration`。

任务的规则照原版：完成的任务和当前任务不是同一个就断开，任务启动或 `tick` 出错以 `multiplayer.disconnect.configuration_error` 断开。

内置注册表（NeoForge `FrozenRegistry*`）：服务端发 `编号 → 名字` 和别名。客户端逐个对照自己的：服务端有、客户端没有的，列出来断开；客户端多出来的不管；客户端没有的注册表，空的不管，不空就断开。对上以后客户端用服务端的编号，服务端发来的别名也能查到。内存通道不对照，两端本来就是同一个进程里的同一份登记。

数据驱动的注册表：条目的内容对框架是不透明的字节，调用方自己定。两端已知数据包**完全相同**时，来自这些包的条目只发名字，客户端从本机取（`ClientHooks::known_entry`）；取不到就断开，原因里有注册表和条目名。编号是条目在列表里的次序。`SYNCHRONIZED_REGISTRIES` 是原版那 32 个的名字、次序和能不能为空。发送按这个次序，不在里面的（模组的）排在后面。原版要求 32 个都有，引擎现在没有狼、猪的变种，所以只对**发来的**注册表检查不能为空，没发的不管。

标签：`注册表 → 标签 → 编号列表`，照 `TagNetworkSerialization`，空的注册表不发；客户端收到编号超出范围的断开。

不做的几项和原因：
- `c:version`、`c:register`、`minecraft:register`、`minecraft:unregister`、发 ping 0 认原版客户端：都是为了和非 NeoForge 的一端互通，线上格式不兼容，没有这种对端。
- 数据映射（`RegistryDataMapNegotiation`）：引擎没有数据映射。
- `CheckExtensibleEnums`：引擎的枚举不能由模组扩展。
- 资源包、行为准则、对话框、服务器链接、cookie、转服：要界面或别的功能配合，用到时往配置包表后面加。

### D7 协商

照 `NetworkComponentNegotiator.negotiate`，配置和游戏两个阶段各协商一次，名字用 NeoForge 的翻译键：

1. 两边各自去掉"对方没有、而且自己标了 `optional`"的。
2. 客户端剩下、服务端没有的 → `…missing.client.server`。有这种就不再往下看。
3. 服务端剩下、客户端没有的 → `…missing.server.client`。
4. 都有的先查方向（`…flow.<端>.missing`、`…flow.<端>.mismatch`），再查版本是否相同（`…version.mismatch`）。
5. 知道是哪个模组的包一层 `…failure.mod`（模组名, 原因）。

失败时服务端先发 `modded_network_setup_failed`（每个通道的原因，加两边模组清单的差别），再以 `multiplayer.disconnect.incompatible` 断开。模组清单（名字和版本）只用来说明差在哪，清单不同本身不断开，和 NeoForge 一样：只装在一边的纯客户端模组应该能连。

### D8 模组消息的接口

| 本项目 | NeoForge |
|---|---|
| `trait CustomPacketPayload { const ID: &str }` | `CustomPacketPayload.type()`、`CustomPacketPayload.Type` |
| `NetworkRegistry::setup(\|event\| …)` 里的 `event.registrar(mod_id, version)` | `RegisterPayloadHandlersEvent.registrar(version)` |
| `PayloadRegistrar::{versioned, optional, executes_on}`，各返回一个副本 | 同名 |
| `play_to_server(codec, 处理器)`、`configuration_to_server`、`common_to_server` | 同名 |
| `play_to_client(codec)`、`configuration_to_client`、`common_to_client` | 同名（不带处理器的那个重载） |
| `play_bidirectional(codec, 服务端处理器)`、`configuration_…`、`common_…` | 同名 |
| `RegisterClientPayloadHandlersEvent::register::<T>(处理器)` | 同名；客户端处理器单独登记，漏了启动时报错 |
| `HandlerThread::{Main, Network}` | 同名 |
| `PayloadContext::{reply, disconnect, enqueue_work, finish_current_task, flow, protocol, profile}` | `IPayloadContext` |
| `PacketDistributor` | 同名；客户端发给服务端是 `ClientConnection::send_payload`，对应 `ClientPacketDistributor.sendToServer` |

`setup` 结束后注册表不能再改。命名空间是 `minecraft`、版本是空白、同一阶段重复注册都报错，照 `NetworkRegistry.register`。

线程：`tick` 收包、跑协议和 `Network` 处理器；`process` 由游戏线程调，跑 `Main` 处理器、`enqueue_work` 交来的活，并把游戏阶段的包按收到的顺序交给调用方。两个可以在同一个线程上先后调。`process` 带一个调用方给的对象（以后是服务端的世界），处理器用 `ctx.host::<H>()` 取；`Network` 处理器拿不到它。

处理器 panic 时只断开这一个玩家，不带倒服务器。

`play_to_server` 以后怎么并进来：`sim` 的 `Registrar::play_to_server::<T>(path, handler)` 变成 `PayloadRegistrar::play_to_server` 的薄封装，`T` 要多给一个 codec（在此之前单人游戏的 `T` 没有 codec，可以先用"只能走内存通道"的占位，一编码就报错）。处理器现在的参数是 `(T, &Actor, &mut Ctx)`，由封装从 `ctx.host()` 里取出世界和玩家拼出来；"在下一世界刻开始时逐条处理"对应服务端每刻开头调 `process`。`T` 现在只要求 `Send`，以后要 `Sync`。

### D9 选人

`PlayerSource` 由调用方实现：所有玩家（连接、维度、位置）、谁在看这个区块、谁在看这个实体、实体是哪个玩家。选人的规则照 `PlayerList.broadcast`、`ChunkMap.TrackedEntity`：同维度、距离**严格小于**半径、排除指定的一个。一次给几条消息时打成一个包，对端没协商到的子消息从包里去掉。

单发时对端没有这个通道就返回错误（原版 NeoForge 抛异常）。群发时跳过这个人、接着发给别人，返回跳过了谁；NeoForge 会从中间抛出来，后面的人收不到，这里有意不同。

### D10 保活、超时、断开

照 `ServerCommonPacketListenerImpl`：服务端每 15 秒发一次 `keep_alive`，下一次到点时上一个还没回就以 `disconnect.timeout` 断开；回的编号不对也断开。正在切换阶段（发了终结包、对方还没回）时不能发，再过一个周期还没切完才算超时，照 `checkIfClosed`；回到配置阶段时不清掉等着的保活。延迟 `(旧*3 + 这次)/4`。登录 30 秒没完成断开（`multiplayer.disconnect.slow_login`）。30 秒什么都没收到，两端都断开（`ReadTimeoutHandler(30)`）。内存通道没有保活和读超时，登录时限照样有。保活编号不对也报 `disconnect.timeout`，照原版。时间都放在 `Timeouts` 里，测试用短的。

传输层自己的空闲超时（15 秒）更短，断线通常先由它发现；协议的保活查的是"对端的游戏循环卡住了"。

断开：服务端发带原因的 `disconnect`（登录阶段是 `login_disconnect`），再关传输；客户端直接关传输。原因是 `Component`：翻译键加参数，或者原文。传输层报的原因对到 `disconnect.timeout`、`disconnect.endOfStream`、`disconnect.genericReason`。

登录时单人玩家名（`singleplayer_profile`）用调用方给的档案，其余用离线 UUID。人满和重名在登录时查一次，进游戏前再查一次，照原版；算人数时只算在游戏阶段的。两个同名的人都在配置阶段时，先配置完的进游戏，后一个收到 `duplicate_login`。名字照 `StringUtil.isValidPlayerName` 只收可见的 ASCII 字符，另外不收空名字（原版能过）。

### D11 测试和基准

- 场景测试分五个文件（清单在 tasks.md），都走公开接口、只用回环。全流程在内存、强制编码的内存、QUIC、WebSocket 上各跑一遍。
- 故意发坏数据的用 `net` 的原始连接手写字节。
- `protocol_bench`：编码解码速度；注册表同步的字节和时间，方块名用 `world` 里真实的，物品和实体数在 `bench.md` 写明来源；从连上到进游戏的时间。

## Risks / Trade-offs

- [栅栏等待区占内存] → 有上限，超过断开；登录和配置阶段乱发直接断开，没进游戏的连接占不到。
- [`net` 的压缩慢，注册表同步会被它拖慢] → 包表标出值不值得压，格式换不换由用户定，`bench.md` 给出数字。
- [游戏线程卡住时客户端不回保活] → 和原版一样 15～30 秒断开；接进游戏时 `tick` 可以放到单独线程。
- [接口没有真实的使用者检验] → 下一步拆游戏时可能要改；这一步没有别的 crate 依赖它，改起来不牵连。
