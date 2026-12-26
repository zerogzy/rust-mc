# 任务

做法照 `docs/冲刺.md` 和 `第六波范围.md`「第八次分工」：变异检查做最要紧的 1 处，视图看 debug 客户端，两半全量跟 B 车。

- [ ] 1 提案和规格，`openspec validate prediction-blocks --strict` 通过。
- [ ] 2 协议 `rmc:look`；`game` 里服务端核对挖掘；`server` 收动作、排队、确认。
- [ ] 3 客户端：`Chunks` 记下没确认的格子，`Predictor` 先改、出包；`Interact` 两种走法。
- [ ] 4 场景测试：经真的连接跑客户端和服务端两边。
- [ ] 5 合进 `entity-sync` 之后接上打、右键生物。
- [ ] 6 自查、变异检查一处、归档、报头。
