# 任务

照 `docs/冲刺.md`「续期」的做法和 `第六波范围.md`「规矩」。cargo 经排队脚本，不编 release。

## 1. 协议

- [x] 1.1 `protocol`：`SoundHolder`，粒子改写名字，新包 `rust_mc:show`，版本加一（D3、D4）。验证：`protocol` 全部测试通过，每种包编了再解一样。

## 2. 服务端

- [x] 2.1 `server/src/effects.rs`：`Show` 变成包、发给多远（D2），自己那几种的读和写（D4）。验证：单元测试：每一种写了再读一样，坏的读不出来。
- [x] 2.2 `Server::effects`（D1）。验证：`server` 的场景测试。

## 3. 客户端

- [x] 3.1 `replica/effects.rs`，`Fx::show` 拆成放和推进，`Camera`、`Guns` 改读副本（D1、D5）。验证：现有的事件表、枪、烟花场景测试通过，只改取数的地方，不改断言。
- [x] 3.2 守护测试（D6）。验证：故意加一处直接读，测试失败。

## 4. 场景测试和收尾

- [x] 4.1 场景测试由子代理按规格写：`server` 一个文件、`client` 一个文件。
- [x] 4.2 自查，写 `review.md`（场景对照；变异检查只做三处：发给多远、开枪不重复、坏包不要）、`debt.md`（写明其余没做）。
- [x] 4.3 用编好的 debug 客户端看图：`commands:show`（粒子、声音命令），枪和爆炸的试玩视图。没有逐张和改之前对照，也有没拍到的，见 `review.md`。
- [x] 4.4 叠到 `entity-sync` 上时：捡起的声音改由 `ClientboundTakeItemEntity` 带出来，名单里去掉这一条。没赶上就记进 `debt.md`。（没赶上，已记）
- [x] 4.5 归档，写收尾说明和合并说明，在留言板报名一起合的车；两半全量和 release 由顶层跑。
