## Why

`crates/net` 给出了"按通道收发消息"的连接，但它不认识游戏。要把游戏拆成服务端和客户端，中间还缺一层协议：连接分几个阶段、每个阶段能发什么包、包怎么编码、两边的模组和注册表对不对得上、模组怎么发自己的消息。这一步把这层搭好，用回环测通，不接进游戏；下一步再拆游戏。

线上格式是自己的，不兼容原版（用户 2026-12-25 定）。阶段、包的组织方式、模组看到的接口照 26.3 和 NeoForge 的名字和语义，以后兼容桥好对。

## What Changes

- 新 crate `crates/protocol`，依赖 `net` 和 `world`（只用 `Identifier`）。
- 编码：`FriendlyByteBuf`、`StreamCodec`、`ByteBufCodecs`，基本类型的字节和原版一样。
- 包表：按阶段和方向分配包号，`PacketType`、`ProtocolInfo`、成包 `BundlePacket`；每种包标明走哪条通道、值不值得压缩。
- 阶段：登录 → 配置 → 游戏，游戏中能回到配置；多条通道之间没有先后，阶段切换用"栅栏"保证不乱。
- 登录：名字、离线 UUID、重名、人满。
- 配置：模组消息协商、已知数据包、注册表、标签、功能开关、同步配置、配置任务。
- 模组消息：`PayloadRegistrar`、`IPayloadContext`、`PacketDistributor`。
- 保活、延迟、带原因的断开。
- 内存通道直接递对象，不编码；调试开关可以强制编码再解码。
- `crates/world` 的 `Identifier` 只加一个函数 `get`：查已经有的名字，不登记新名字（防止客户端用乱编的名字撑大服务端内存）。
- 基准程序 `protocol_bench`。

不做：拆分游戏、游戏阶段的具体包、预测回滚、专用服务器、账号验证、聊天签名、服务器列表的状态查询。`client`、`sim`、`server` 的行为不变。

## Capabilities

### New Capabilities

- `net-protocol`: 游戏协议的框架：阶段、包表、编码、登录、配置、模组消息、保活和断开。

### Modified Capabilities

无。

## Impact

- 新增 `crates/protocol`；`crates/world/src/id.rs` 加一个函数。不加第三方依赖。
- `docs/总纲/计划.md`「架构」第 6 节、`README.md` 各加一行。
- 没有存档、画面、玩法上的影响。
