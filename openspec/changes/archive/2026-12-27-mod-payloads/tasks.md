# 任务

做法照 `docs/冲刺.md` 和 `第六波范围.md`「第八次分工」：变异检查做最要紧的 1 处。叠在 C 车头上。

- [x] 1 提案和规格，`openspec validate mod-payloads --strict` 通过。
- [x] 2 `sim`：登记带编解码、版本、可选和三个方向；改断言了旧登记写法的两份测试（只改登记那一行）。
- [x] 3 `protocol`：按名字登记（不要求每种消息一个 Rust 类型）；`server`：建登记表，收到的消息进动作那条队，往客户端发。
- [x] 4 `client`：进服时用登记表；发出、收到、交给处理器。
- [x] 5 枪的动作走 `pointblank:gun_act`。
- [x] 6 场景测试（单进程、QUIC、WebSocket），变异检查一处。
- [x] 7 自查、归档、报头。
