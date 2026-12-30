# 兼容桥把模组的单线程翻译成引擎的多线程（bridge-threading）

## Why

原版模组按 Minecraft 的线程规矩写：世界的事都在一条服务端线程上，画面的事都在一条渲染线程上，别的线程要动世界就排队交给它们。我们的引擎不是这样分的，桥现在也没有把这套规矩做出来：没有任务队列，没有"我在哪条线程上"的正确回答，模组自己的线程一碰世界就抛异常。用户 2026-12-29 定：兼容桥要把模组的单线程翻译成引擎的多线程，才能保证兼容。

证据（谁会进 Java、现在哪里会坏、真 jar 里用了什么）在本目录的 `调研.md`。

## What Changes

- 模组看到的线程和原版一样：一条服务端线程、一条客户端（渲染）线程、网络线程、后台线程池。`isSameThread`、`getRunningThread`、线程组、`RenderSystem` 的断言照原版回答。
- 服务端和客户端各有一个照原版的任务队列（`execute`、`submit`、`executeIfPossible` 等），在原版的那个时候跑：两刻之间，暂停时也跑。
- 模组自己的线程读写世界时，交给服务端线程办，等它办完再返回，和原版经 `getChunk` 走的那条路一样；不再抛异常。
- 排到后面的任务、别的线程发的包，作用到它拿着的那个玩家身上，不管这时在办谁的事。
- 每刻事件放到原版的位置：世界走之前、走之后，没人在场时服务端的也有。
- 启动阶段的 `enqueueWork` 等这一阶段全部模组的监听跑完再跑；登记在网络线程上处理的包在网络线程上处理。
- 服务端线程在 Java 里时，客户端线程不用等它，反过来也一样。
- 模组的线程和服务端线程互相等住时，日志里写明是谁在等谁。

不做，各自另开变更：

- **几个模组一起跑**（第二阶段）。怎么判断一个模组、一条调用能并行，先量什么，写在 `design.md` D10；要不要做等量到的数字。
- 客户端一侧的世界和玩家对象（`ClientLevel`、`LocalPlayer`，`isClientSide()` 为真的那一套）。
- 现在客户端线程多走一遍每刻事件的毛病：是 main 上的 bug，走 `fix/` 分支，不等这个变更。

## Capabilities

### New Capabilities

- `compat-bridge-threads`：走桥的模组看到的线程、任务队列，和不在服务端线程上时读写世界的结果。

### Modified Capabilities

- `compat-bridge-events`：每刻事件的位置、线程组按线程分、启动阶段 `enqueueWork` 的先后。
- `compat-bridge-players`：不在处理的玩家也改得到；跟着服务端的客户端线程换一种说法标明。
- `compat-bridge-payloads`：`enqueueWork` 和在哪条线程上处理。

## Impact

- `crates/jvmbridge`：`vm.rs`、`context.rs`、`people.rs`、`event.rs`、`payload.rs`、`seat.rs`、`native.rs`；Java 一侧加 `BlockableEventLoop` 一族、`Minecraft`、`RenderSystem`、`EffectiveSide` 的空壳，改 `MinecraftServer`、`Level`、`Util`、`ModLoading`、`PayloadRegistrar`。
- `crates/sim`、`crates/game`：每刻开头和末尾的事件；两刻之间跑模组任务的入口。
- `crates/server`：`integrated.rs`、`dedicated.rs` 的主循环在等下一刻时跑任务，能被叫醒。`dedicated.rs` 和 `parallel-tick` 改的是同一个文件，等它合回 main 再动。
- `crates/client`：标明自己是客户端线程，每帧跑客户端的任务队列。
- 存档、协议不变，没有新依赖。
