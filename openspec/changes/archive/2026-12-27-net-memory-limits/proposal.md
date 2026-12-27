## Why

对面是恶意的时，有三样东西没有合适的上限：一个连接能在每条通道上各攒一条没发完的 8 MiB 消息；服务器可以让客户端手里的区块列一直变多；服务器给的群系名登记了就不删，反复连几个乱报名字的服务器会用完 65536 个，客户端崩溃。

## What Changes

- 没收完的大消息，一个连接一共只占一条上限那么多：QUIC 上别的通道先不读，等前一条收完；WebSocket 的发送方一次只切一条大的，接收方攒得太多就断开。
- 客户端手里的区块列超过最大视距用得着的数，断开。
- 对面给的群系名最多把登记表用到一半，再多就不进这个服务器，写明原因。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `net-transport`：加一条需求，没收完的消息占的内存有上限。
- `chunk-sync`：加一条需求，服务器乱发时客户端不多占内存、不崩。

## Impact

- `net/src/{quic,ws,frame}.rs`、`levelgen/src/names.rs`、`world/src/wire/names.rs`、`client/src/replica/chunk.rs`。协议版本不变。
- 几条通道同时发超过 64 KiB 的消息时，要一条接一条地收；小消息照旧穿插。
