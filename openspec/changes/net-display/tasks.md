# 任务

照第六波范围「第八次分工」做：变异检查只做最要紧的 1 处；一组写完先推 `change/net-display-ci`，那次 CI 当作这一组的单项测试；全量由合车人跑一次。

- [ ] 1 提案和规格，`openspec validate net-display --strict` 通过，提交
- [ ] 2 展示实体：`server/sync/object.rs`、`client/replica/object.rs` 多一类。场景测试：「召唤和改」「删掉」「标记不发」，提交
- [ ] 3 后处理效果、路径点、旁观附身：`server/sync/display.rs`、`client/replica/display.rs`。场景测试：「加上和清掉」「出现和改颜色」「走出范围」「附上去」「对象没了」，提交
- [ ] 4 对话框和库。场景测试：「打开和关掉」「点到另一个对话框」「读不懂的对话框」，提交
- [ ] 5 闪电照亮天空。场景测试：「亮一下」，提交
- [ ] 6 变异检查：去掉"数据变了重发"，「召唤和改」应失败
- [ ] 7 debug 客户端看：连着服务器和带 `--server-thread` 各看一次展示实体、对话框、定位栏
- [ ] 8 自查写 `review.md`、`debt.md`；协议版本；合最新的 main；归档、推送、报头、收尾说明
