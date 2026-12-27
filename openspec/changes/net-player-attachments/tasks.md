# 任务

照第六波范围「第八次分工」做：不派审查子代理，自查写进 `review.md`；变异检查只做最要紧的 1 处；单项测试、全量的 CI 一半推 `change/net-player-attachments-ci` 跑；本机那一半、验收由合车人在整列车上跑一次。

- [ ] 1 提案、设计、规格，`openspec validate net-player-attachments --strict` 通过，提交
- [ ] 2 `sim`：处理器接口、变了的记录、`Ctx::is_client_side`；生物那条路照 `send_to_player` 办。场景测试（`crates/sim/tests/scenario_animal_ext.rs`）：「生物身上的不发给某个人」
- [ ] 3 协议的包、服务端发、客户端收。场景测试（`crates/client/src/scenario_player_attachments.rs`，真连着专用服务器）：「玩家的附件自己和别人都读得到」「进来时已经有的」「进来以后变了」「直接改了值」「没变不发」「重生」「走远再回来」「只发给自己」「只写变化」
- [ ] 4 Carry On。场景测试（`crates/client/src/scenario_carryon_net.rs`）：「两个人都看见」「搬着东西重新进来」「搬着东西死了」
- [ ] 5 变异检查：去掉更新时的 `send_to_player`，「只发给自己」应失败
- [ ] 6 去掉 `beside.rs` 里 `GAPS` 的 Carry On 和 `docs/待办.md` 里对应的一条（那一行在 `server-thread-default` 上，和那条分支商量次序）
- [ ] 7 自查写 `review.md`；合最新的 main；CI 两半通过；归档、报头、收尾说明
