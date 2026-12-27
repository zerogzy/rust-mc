# 任务

照第六波范围「第八次分工」做：变异检查只做最要紧的 1 处；一组写完先推 `change/net-display-ci`，那次 CI 当作这一组的单项测试；全量由合车人跑一次。

- [x] 1 提案和规格，`openspec validate net-display --strict` 通过，提交
- [x] 2 展示实体：`server/sync/display.rs`、`client/replica/display.rs`，编号多一类。场景测试：「召唤和改」「删掉」「标记不发」「骑着走」，另有一条真连着专用服务器的
- [x] 3 后处理效果。场景测试：「加上和清掉」
- [x] 4 闪电照亮天空。场景测试：「亮一下」
- [x] 4.1 单人的电线走 `Extras`。场景测试：「接上和拆掉一根」
- [x] 5 变异检查：去掉"数据变了重发"，「召唤和改」应失败
- [x] 6 debug 客户端看：带 `--server-thread` 看一次展示实体、后处理效果
- [x] 7 自查写 `review.md`、`debt.md`；合最新的 main；归档、推送、报头、收尾说明
