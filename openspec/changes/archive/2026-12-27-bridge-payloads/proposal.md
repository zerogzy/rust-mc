# 走桥的模组收发网络包（bridge-payloads）

## Why

走兼容桥的 Java 模组登记网络包（`PayloadRegistrar`）时，桥现在收下不管：包发不出去，处理器从来不跑。引擎这边模组消息已经能在单人和联机时送到（`mod-payloads`），差的是把两头接上。

## What Changes

- `PayloadRegistrar` 登记的包进引擎的消息表，单人和联机都送得到；版本、可选、方向照登记的协商。
- `PacketDistributor`、`ClientPacketDistributor`、`IPayloadContext`（`player`、`reply`、`enqueueWork`、`handle`、`flow`）能用；`RegisterClientPayloadHandlersEvent` 在登记包以后触发。
- 补上写包要的类：`ByteBuf`、`Unpooled`、`FriendlyByteBuf`、`RegistryFriendlyByteBuf`、`StreamCodec` 的组合办法、`ByteBufCodecs`，和 `BlockPos`、`Identifier`、`Direction`、`Vec3`、`UUID`、物品叠等的 `STREAM_CODEC`。
- 引擎的消息表改成第一次读之前都还能登记（`RegisterPayloadHandlersEvent` 在配置加载以后才触发）；发给客户端的多了"某处附近的人"和"看得到某一列的人"两种收件人，处理事件时也能发给正在处理的那个玩家。

不做：配置阶段的包（`configurationTo*`，照旧写一条日志；`common*` 只在游戏阶段收发）；`IPayloadContext` 的 `disconnect`、`listener`、`connection`；NBT 和文字组件的编解码；客户端的处理器读写世界。都记在 `debt.md`。

## Capabilities

### New Capabilities

- `compat-bridge-payloads`：走桥的模组登记、发出、处理网络包。

### Modified Capabilities

- `mod-payloads`：「服务端到客户端的消息」加两种收件人。

## Impact

`jvmbridge`（新文件 `src/payload.rs`、`java/` 下的网络类、测试模组 `rmc_test_payloads`）、`sim/src/hooks/payload.rs`、`game/src/someone.rs`、`server/src/level_server.rs`、`client/src/replica/mod.rs`。没有新依赖，协议不变。
