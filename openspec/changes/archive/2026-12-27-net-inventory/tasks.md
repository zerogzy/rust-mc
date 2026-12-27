照 `docs/冲刺.md`「续期」和「临时例外」做，加上 2026-12-27 04:05 的第八次分工（变异检查只做 1 处，截图只看 debug 客户端）；cargo 命令都经排队脚本。

## 1. 两端

- [x] 1.1 `protocol` 加 `advanced_open_screen`，协议版本加一；`sim` 的 `MenuKey` 能写成编号、读回来。
- [x] 1.2 `game`：`Container::remote`；开着的容器每刻末尾重抄一份。
- [x] 1.3 `server/src/sync/inventory.rs`（design D1、D2），物品堆用 `server::stack`。
- [x] 1.4 `server/src/action.rs`：对照表、检查、`opened`（design D2、D4），收到的进 `inbox`。
- [x] 1.5 `client/src/replica/inventory.rs`（design D3、D5）。验证：`cargo test -p protocol -p sim -p game -p server -p client`。

## 2. 测试

- [x] 2.1 派子代理照规格写场景测试：`server` 量发了哪些包，上行的每条检查各一个；`client` 逐刻比副本和 `Game`，写进影子以后再比。
- [ ] 2.2 变异检查 1 处：报头时还在排编译位，没有跑，见 `review.md`。
- [x] 2.3 debug 客户端：`net_acceptance solo` 走真实输入放箱子、点开、Shift 存东西，过；`ui` 视图的快捷栏、副手照旧。熔炉、合成、铁砧没有现成的视图，见 `debt.md`。

## 3. 收尾

- [x] 3.1 自查，写 `review.md`、`debt.md`。
- [x] 3.2 归档，写收尾说明和合并说明，推送，2026-12-27 06:50 前在留言板报 B 车；两半全量和合回由合车的人做。
