照 `docs/冲刺.md`「续期」和「临时例外」做，加上 2026-12-27 04:05 的第八次分工（变异检查只做 1 处，截图只看 debug 客户端）；cargo 命令都经排队脚本。

## 1. 两端

- [ ] 1.1 `protocol` 加 `advanced_open_screen`，协议版本加一；`sim` 的 `MenuKey` 能写成编号、读回来。
- [ ] 1.2 `game`：`Container::remote`；开着的容器每刻末尾重抄一份。
- [ ] 1.3 `server/src/sync/inventory.rs`（design D1、D2），物品堆用 `server::stack`。
- [ ] 1.4 `server/src/action.rs`：对照表、检查、`opened`（design D2、D4），收到的进 `inbox`。
- [ ] 1.5 `client/src/replica/inventory.rs`（design D3、D5）。验证：`cargo test -p protocol -p sim -p game -p server -p client`。

## 2. 测试

- [ ] 2.1 派子代理照规格写场景测试：`server` 量发了哪些包，上行的每条检查各一个；`client` 逐刻比副本和 `Game`，写进影子以后再比。
- [ ] 2.2 变异检查 1 处，写进 `review.md`。
- [ ] 2.3 debug 客户端看 `ui` 视图，点箱子、熔炉、合成、铁砧，和改之前一样。

## 3. 收尾

- [ ] 3.1 自查，写 `review.md`、`debt.md`。
- [ ] 3.2 归档，写收尾说明和合并说明，推送，2026-12-27 06:50 前在留言板报 B 车；两半全量和合回由合车的人做。
