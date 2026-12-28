## Context

工作区里没有网络代码；`crates/server` 是空循环，游戏逻辑跑在客户端进程里。`计划.md`「架构」第 6 节定了权威服务器加客户端预测、QUIC、单人走内存通道；第 1 节定了世界逻辑一条线程、网络编解码不占它。这一步只做传输层，不接进游戏。

## Goals / Non-Goals

**Goals:** 一套接口、三个实现（内存、QUIC、WebSocket），握手和保护，坏网络下的性能数字。

**Non-Goals:** 消息编解码（`StreamCodec`）、配置阶段、注册表和区块同步、预测；账号、打洞、中继、服务器列表；KCP、ENet；改 `client`、`sim`、`server`。

## Decisions

### D1 接口

```rust
pub enum Channel { Reliable(u8 /* 0..16 */), Unreliable }
pub trait Packet: Any + Send { fn encode(&self, out: &mut Vec<u8>); fn size_hint(&self) -> usize; }
pub enum Message { Bytes(Bytes), Packet(Box<dyn Packet>) }

pub trait Connection: Send + Sync {
    fn try_send(&self, ch: Channel, msg: Message) -> Result<(), SendError>;   // Full 时把消息还回来
    fn try_recv(&self) -> Result<Option<(Channel, Message)>, CloseReason>;    // 读完剩下的才报关闭
    fn try_recv_on(&self, ch: Channel) -> Result<Option<Message>, CloseReason>;
    fn recv_timeout(&self, t: Duration) -> …;  // 唯一会等的，给测试和专门的线程用
    fn stats(&self) -> Stats;  fn info(&self) -> &ConnInfo;
    fn close(&self, reason: &str);  fn closed(&self) -> Option<CloseReason>;
}
```

- `Net`（持有后台线程）有 `connect(地址清单, ClientConfig) -> Pending` 和 `listen(ServerConfig) -> Listener`。`Pending` 每帧查一次 `try_take`；`Listener::try_accept` 不分协议给出连接。`Listener::connect_local` 给内嵌服务器开内存连接，`Listener::memory` 不需要 `Net`，单人不启动 `tokio`。
- `Message::Packet` 是给"内存通道不序列化"用的：内存通道原样递对象；网络实现在后台线程调 `encode`，游戏线程不做编码。以后的 `StreamCodec` 实现这个 trait。接收端网络来的是 `Bytes`，内存来的是 `Packet`，上层解码处分两支，只此一处。
- 通道固定 16 条，两端不用协商。用哪条发什么由以后的游戏协议定。

### D2 换协议只换一个实现

公共部分（`link.rs`：队列、背压、统计、关闭；`handshake.rs`；`frame.rs`：编码和压缩）只写一份。协议实现内部 trait `Wire`：收发握手数据、报对端地址、`run`（把发送队列搬到网络、把网络搬进接收队列，直到断开）。QUIC 和 WebSocket 各一个文件。以后加 KCP、ENet：一个 `Wire`、一种地址前缀、一个监听选项，别处不动。内存通道不经过 `Wire`，直接把两端的队列对接。

| | 内存 | QUIC | WebSocket |
|---|---|---|---|
| 可靠通道 | 对端的接收队列 | 每条通道一条单向流，第一次用时开；头 1 字节是通道号，之后每条消息 4 字节长度（最高位表示压缩） | 都在一条 TCP 上；消息切成 16 KiB 的块，各通道轮流发 |
| 不可靠 | 接收队列满了丢最旧的 | 数据报（RFC 9221） | 单独的帧，插在可靠块前面 |
| 背压 | 队列上限 | 队列上限加每条流的流控 | 队列上限加 TCP |
| 往返时间 | 空 | 每个确认包量一次，给最近 10 秒的最小值 | 自己的 ping 帧，半秒一次，给最近 10 秒的最小值 |
| 丢包 | 空 | `quinn` 的丢包数除以发包数 | 空（用户态看不到 TCP 重传） |

### D3 线程

- `Net` 里一个 `tokio` 多线程运行时，默认 2 个线程，名字 `net-*`。编码、压缩、TLS、套接字都在这里。不用 `jobs` 的任务池：网络任务要长期挂着等，和算完就走的任务不是一类。超过 32 KiB 的压缩和上层的检查函数用 `block_in_place`，不卡住别的连接。
- 游戏线程和网络线程之间只有每个连接的两组队列（`Mutex` 加 `VecDeque`，锁里只做进出队），`try_*` 最多等一次进出队。
- `Net` 丢掉时关掉全部连接，最多等 0.5 秒。
- Windows 默认的计时精度是 15.6 毫秒，会让 `quinn` 的重传和发送节奏变粗。`Net` 活着时用 `timeBeginPeriod(1)`，丢掉时还原（Windows 10 2004 起只影响本进程）。
- 网络线程关掉系统的节能限速（`ThreadPowerThrottling`），优先级提一档。Windows 会把没有前台窗口的进程放到小核低频跑，专用服务器正是这种：实测 500 条 QUIC 连接的往返中位数从 1382 毫秒降到 36 毫秒。

### D4 背压和关闭

- 每条通道的收发队列各有字节上限（默认 4 MiB，每条消息另算 64 字节开销）；队列空时总能放一条，所以比上限大的消息也发得出去。
- QUIC 上某条通道不读，只停那条流。WebSocket 只有一条 TCP，有一条可靠通道的接收队列满了，整条连接都停下：上层必须各条通道都读。这一点写进接口文档。
- `close`：不再收新消息，已排队的可靠消息送完（最多 3 秒）再带原因关。QUIC 等每条流被确认；WebSocket 发 `bye` 帧后继续读到对端关，避免 TCP 复位丢掉在途的数据。丢掉连接对象等于 `close("")`。

### D5 WebSocket 上的不可靠通道

TCP 没有不可靠。消息进一个小队列（默认 64 KiB），满了丢最旧的；写线路时不可靠的排在可靠块前面。已经进了内核发送缓冲的丢不掉，所以把 `SO_SNDBUF` 限到 256 KiB（可配），代价是单条 WebSocket 的吞吐上限约等于 256 KiB 除以往返时间。丢包时仍要等 TCP 重传，延迟比 QUIC 差，数字在 `bench.md`。

### D6 握手

第一条 QUIC 双向流，或 WebSocket 的头两帧：客户端发 `RMCN`、传输版本 u16、单条消息上限 u32、游戏版本、上层数据（最多 64 KiB）；服务端回 `Welcome`（同样的字段）或 `Reject`（代码、原因）。前 6 字节以后永远不变，版本不同也读得出来。游戏版本要求完全相同。收到对端的上限后，`try_send` 按"自己的和对端的较小值"当场报 `TooLarge`。阶段名照 26.3：这里只有"握手"，登录、配置、游戏是后面的变更。

检查函数 `Fn(&ConnInfo) -> Result<Bytes, String>` 在网络线程上跑，查模组清单、注册表的变更接在这里。

### D7 证书

- `Public { extra_roots }`：`webpki-roots` 加自己的根，核对域名。
- `Pinned(Arc<dyn PinStore>)`：不看签发者和域名，只比证书的 SHA-256；TLS 的签名照样验，拿着别人证书没有私钥的连不上。以 `主机:端口` 为键，整个握手成功后才记。对不上时报 `PinMismatch`，不自动换、不试下一个地址。`FilePins` 一行一条；放在哪个目录由接游戏的变更从 `paths.rs` 给。
- `Insecure`：地址解析出来有一个不是回环就拒绝。
- 每个地址各配一种（`Target { address, auth }`）：常见的是直连 QUIC 用自签名认指纹，CDN 的 `wss://` 用正式证书。
- 服务端 `Identity::from_pem` 或 `Identity::self_signed`（`rcgen` 生成，能存成 PEM；不存的话每次启动指纹都变）。
- `ws://` 没有加密，只给反向代理后面和本机用；地址清单里写了才会用，不会自动降级过去。

### D8 选路

按顺序试，QUIC 默认每个地址 3 秒，WebSocket 5 秒；一个主机名解析出多个 IP 时平分时限。（2026-12-29 补：QUIC 的初始往返时间设 100 毫秒，不用默认的 333。默认时握手包约在 1、3 秒重发，连丢两次就超时；改后约在 0.3、0.9、2.1 秒。模拟线路单程 50 毫秒、丢 2%：超过 3 秒的从 5535 条里 8 条变成 4884 条里 0 条，最慢约 2.2 秒。代价是往返超过约 300 毫秒的线路上第一个包会多发一次。）只有连不上、超时、404 这类换下一个；`Reject`、证书错误停下。

### D9 保护

正在握手的上限（默认 64，超了直接拒）、握手时限 5 秒（从 TCP 或 QUIC 首包算到握手完成）、连接上限（默认 128，握手后回 `Full`）。QUIC 正在握手的超过一半时先要求地址验证（`retry`），防伪造源地址。限速是令牌桶：发送超了等，接收超了停读，压力传回对端；QUIC 上不可靠消息在接收方超速时丢掉。长度先核对再分配，边收边长；解压按声明的长度封顶，窗口也封顶。可信代理用 CIDR 列表。没做每个 IP 的连接数上限，记进 `debt.md`。

### D10 依赖（2026-12-25 查 crates.io）

| 库 | 版本 | 用途 |
|---|---|---|
| `quinn` | 0.11.12 | QUIC；关掉默认特性，只开 `runtime-tokio`、`rustls-ring` |
| `quinn-proto` | 0.11（跟着 `quinn`） | `quinn` 没再导出的 `RttEstimator`，量往返时间要用；本来就在依赖树里 |
| `rustls` | 0.23.49（已在锁文件里） | TLS 1.3 |
| `tokio` | 1.x（已在） | 运行时，只在本 crate 里 |
| `tokio-tungstenite` | 0.30.0 | WebSocket |
| `tokio-rustls` | 0.26.6 | `wss://` |
| `rcgen` | 0.14.12 | 自签名证书 |
| `webpki-roots` | 1.0（已在） | 公共根证书 |
| `ruzstd` | 0.9.1 | 纯 Rust 的 zstd |
| `bytes`、`futures-util` | 1、0.3 | 缓冲、拆读写半边 |

- C 编译：`quinn` 的 TLS 只能选 `ring` 或 `aws-lc-rs`，两个都有 C 和汇编。纯 Rust 的 `rustls-graviola` 0.4.6 不带 QUIC 支持（源码里三个套件都是 `quic: None`）。`ring` 0.17.14 已经由 `ureq` 带进工作区，本机和 CI 都在编，所以选它：没有新增要 C 编译的库。
- 压缩：`zstd` 包的是 C 库，它的 `rust-backend` 特性依赖预发布版本，而且仍带 `cc`。`ruzstd` 只有最快一档（约等于 1 级），够用，格式是标准的 zstd，以后换库不改协议。
- WebSocket 库比较：`fastwebsockets` 0.10 的升级要带 `hyper`；`tokio-websockets` 0.13 严格但用得少；`tokio-tungstenite` 自带客户端和服务端握手、能拿到请求头，用得最广。

### D11 测试手段

- `net::netsim`：回环上的中继，自己的线程、高精度等待、固定种子。
  - UDP：每个包独立地丢、延迟、抖动、乱序，按带宽排队。
  - TCP：本机回环的 TCP 不会丢包，Windows 上要丢包得装驱动，本机也没有 WSL。所以中继把字节流切成 1448 字节的段，按写明的模型算重传：选择确认、后面有 3 段到了就快速重传、尾部探测 2 倍往返时间、最短超时 200 毫秒加倍退避、拥塞窗口初始 10 段、丢包乘 0.7。参数取 Linux 的默认值。**WebSocket 丢包下的数字是这个模型的，不是真实 TCP 的**，`bench.md` 里要写明。
- 场景测试都在集成层，绑 0 号端口，只用回环。按需求拆成三个文件：`scenario_net_channels`、`scenario_net_connect`、`scenario_net_limits`。
- `src/bin/net_bench.rs`：`echo`（回显服务器）、`bots`（机器人）、`latency`、`throughput`、`load`。量服务端时服务端是单独的进程。

### D13 往返时间和保活

- `quinn` 的往返时间从确认包估，确认包丢了、窗口又小时会把等重传的时间算进去：单程 40 毫秒、丢包 10% 时，24 条连接里最高报到 233 毫秒。试过自己发 ping 数据报取中位数，更差（到 330 毫秒），因为 ping 也要等拥塞窗口。取平滑值的最小值也不行：整段都偏高时照样到 180～440 毫秒。所以包一层拥塞算法，在它的 `on_ack` 里拿每个包的发出时刻，量没平滑过的往返时间，拥塞算法本身照转。要的是线路本身的往返时间，所以给最近 10 秒样本里最小的（BBR 估线路往返时间也用 10 秒）；代价是线路变慢后最多晚 10 秒才看得出来。
- QUIC 的保活间隔是空闲超时的三分之一；WebSocket 的 ping 间隔取半秒和空闲超时三分之一的较小值。空闲超时设得再短，网络正常时也不会误断。
- 空闲超时自己判断：查收到的包数，安静超过时限就断。QUIC 自己的时限不能短于 3 倍探测超时，往返时间估大时会拖很久。
- 客户端自己的检查没通过时，服务端已经放行了，会先接到这条连接，马上又以客户端给的原因关闭（`Remote`）。不加确认帧，免得每次握手多一个来回。

## Risks / Trade-offs

- [QUIC 不合用户的意思] → D2，换协议只写一个 `Wire`。
- [WebSocket 的可靠通道不能完全互不堵] → 发送切块轮流；接收方要求都读；文档写明。
- [`quinn` 默认的 Cubic 在随机丢包下会把窗口压得很小] → 拥塞算法可配，基准把 BBR 一起量。
- [TCP 模型和真实的有差距] → 参数写明；以后有 Linux 机器再用 `tc netem` 核对，记进 `debt.md`。
- [`timeBeginPeriod(1)` 略增耗电] → 只在 `Net` 活着时开。

## Migration Plan

新 crate，没有人依赖；要撤就回退合并提交。

## Open Questions

- 用 QUIC 还是别的，用户没回；先照规划会话的推荐做。

### D12 线路格式（全部小端）

- 握手数据：`"RMCN"`、传输版本 u16（现在是 1）、种类 u8。种类 0 `Hello`、1 `Welcome`：单条消息上限 u32、游戏版本（u16 长度加 UTF-8）、上层数据（u32 长度加字节）。种类 2 `Reject`：代码 u8（0 `Protocol`、1 `GameVersion`、2 `Check`、3 `Full`）、原因（u16 长度加 UTF-8）。QUIC 的双向流上前面加 u32 长度。
- 压缩过的消息：解压后长度 u32，后面是一个 zstd 帧。
- QUIC 可靠通道的单向流：通道号 u8，之后每条消息 u32（低 31 位是长度，最高位表示压缩）加内容。数据报就是消息本身。ALPN 是 `rust-mc`。
- WebSocket 每个二进制消息是一帧，第 1 字节是类型：0 握手数据；1 可靠块（通道号 u8、标志 u8：位 0 最后一块、位 1 这条消息压缩过，块内容最多 16 KiB）；2 不可靠消息；3 `ping`（u64）；4 `pong`（原样回 u64）；5 `bye`（UTF-8 原因）。
