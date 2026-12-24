# Tasks

每组是一个功能：先写接口，由子代理照规格写场景测试，主代理写实现和单元测试，单项测试通过后一起提交，接着做下一组。照 `docs/冲刺.md`「2026-12-25 当天的做法」和第五波的规矩：不派审查子代理，自查一次记进 `review.md`；不接进游戏，没有端到端和截图；性能收尾前记一次，写进 `bench.md`，不设线。本机只编 `net`，带 `-j 6`；`e2e.lock` 第一行是 `跑分` 时不编译。

砍线（来不及时先砍后面的）：BBR 对照、500 连接的压测、压缩。砍了记进 `debt.md`。

测试文件都在 `crates/net/tests/`，每个场景的去处：

- `scenario_net_channels`：`按通道收发消息`、`不阻塞和背压`、`统计`、`关闭`、`压缩`。
- `scenario_net_connect`：`地址和选路`、`握手`、`证书`、`WebSocket 过代理`。
- `scenario_net_limits`：`保护`、`压测`。

## 1. 骨架和接口

- [x] 1.1 `crates/net` 骨架，全部公开类型和函数签名（design.md D1）。验证：`cargo check -p net --all-targets -j 6` 通过。
- [x] 1.2 派三个子代理各写一个场景测试文件，只看规格、design.md 和接口。验证：能编译。
- [x] 1.3 `netsim`：UDP 和 TCP 中继，单元测试（同种子同结果、丢包率、延迟）。这是测试工具，不写场景测试。验证：`cargo test -p net --lib` 通过。

## 2. 通道、握手和三个实现

先读 `docs/review-and-testing.md`「审查循环」的稳定性能审查必查项（坏数据不崩、热路径、锁）。

- [x] 2.1 队列、背压、内存通道（D2、D4）。验证：单元测试通过，`scenario_net_channels` 里内存的部分通过。
- [x] 2.2 帧、压缩、握手、限速（D6、D9）。验证：单元测试通过，含坏数据。
- [x] 2.3 QUIC 和证书（D7）。验证：`scenario_net_channels` 里 QUIC 的部分通过。
- [x] 2.4 WebSocket 和真实地址（D5）。验证：`scenario_net_channels` 全过。
- [x] 2.5 地址、选路、监听（D8）。验证：`scenario_net_connect`、`scenario_net_limits` 全过。
- [x] 2.6 自查、提交。验证：`cargo test -p net -j 6` 全过；场景都有测试，没有削弱断言。

## 3. 基准程序

- [ ] 3.1 `net_bench`（D11）。没有规格场景，不写场景测试。验证：五个子命令都能跑，输错参数以非 0 退出。
- [ ] 3.2 `bench.md`：丢包 0%、1%、5%、10% 时两种消息的延迟（中位数、p99），QUIC 和 WebSocket 各一份；区块大小数据的吞吐；100、500 个连接时服务端的 CPU 和内存。跑之前写 `e2e.lock`，跑完删。验证：每格都有数字，写明 WebSocket 丢包是模型。

## 4. 收尾

- [ ] 4.1 `计划.md`「架构」第 6 节加 WebSocket 一句（单独提交），`README.md` 加一行。验证：只改这两处。
- [ ] 4.2 自查一次：场景对照表写在 `review.md` 开头；通读 `git diff origin/main...HEAD`，找会崩、卡死、丢数据的。这几类返工，其余记 `debt.md`。验证：对照表条数和规格一样，每条有结论。
- [ ] 4.3 `git merge origin/main`，推分支跑 CI，本机跑 `cargo test -p net -j 6`，这时不拿 `merge.lock`。推之前看 `git log --stat origin/main..HEAD`。验证：两半在同一个提交上全过。
- [ ] 4.4 拿 `merge.lock`，再合一次 main（代码有变就放锁重跑 4.3），归档，照 `docs/冲刺.md` 合回 main 并推送，删分支、锁、worktree。2026-12-25 22:00 到 2026-12-26 06:36 之间不合。验证：`git log --first-parent -1 origin/main` 是这次合并。
- [ ] 4.5 收尾说明：怎么起回显服务器和压测、性能数字、接游戏协议要注意什么、要用户定的事。验证：四样都有。
