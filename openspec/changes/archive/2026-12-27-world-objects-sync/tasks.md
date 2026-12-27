# 任务

做法照 `docs/冲刺.md` 和 `第六波范围.md`「第八次分工」：变异检查做最要紧的 1 处，视图看 debug 客户端，两半全量跟合车。

- [x] 1 提案和规格，`openspec validate world-objects-sync --strict` 通过。
- [x] 2 `sim/object.rs` 发编号；`server/sync/object.rs` 比较、编码、发送。
- [x] 3 `client/replica/object.rs` 收包、放进影子的 `Level`；点展示框、盔甲架走包。
- [x] 4 场景测试：每刻把真的和副本比；经真的连接点展示框。
- [x] 5 自查、变异检查一处、归档、报头。
