# 审查记录

## 第 1 组

- d8526482e 的 CI 53230090265，四个 game 场景和一个 server 场景编译通过并都因缺实现失败。洞穴不落方块、函数改了主世界、无效维度继续执行、补全为空。1d27c05f8 的 CI 53234749046 两项通过。
- 条件接 run 时已经分叉。对照原版 BuildContexts、CommandSourceStack.handleError，把原先要求分叉向聊天栏报错的情形拆成行尾报错、分叉不发消息并记录失败两种。两种都核对方块没变。
- 只读对照 7ef25f899..1d27c05f8，采纳四项。① 重定向失败只记 Outcome 的失败，不写 store。② 按 SayCommand 和 Horizon 的 say.rs 让公告发给其他维度玩家，控制台仍记一次。③ 从 Horizon 的 horizon-command/src/args.rs 移植资源名分段匹配。④ 按 Horizon 的 with_source 在异常传播前恢复命令引擎。各补回归。
- 自查：未改既有能力的测试。候选列表在补全维度名时才取。命令执行不复制区块，不改存档；无新增 unsafe 或渲染资源。
