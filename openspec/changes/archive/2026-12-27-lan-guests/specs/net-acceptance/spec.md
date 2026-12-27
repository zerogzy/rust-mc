## ADDED Requirements

### Requirement: 局域网一轮

总验收 SHALL 有 `lan` 一轮：一个客户端开单人世界并对局域网开放，另一个客户端照端口连进来，核对进来、聊天、互相看得见、挖、放、同一个箱子、互相打得到、来客离开和重连、房主关闭世界时来客有提示。

#### Scenario: 走一遍
- **WHEN** 跑 `net_acceptance lan`
- **THEN** 每一项都过，结束时没有留下进程和端口
