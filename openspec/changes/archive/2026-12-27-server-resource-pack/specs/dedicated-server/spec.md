## ADDED Requirements

### Requirement: 要玩家装资源包

`resource-pack` 写了网址时，服务器 SHALL 在配置阶段把它推给客户端，收到最后的回答（装好、不要、下载失败、网址不对、换不上、丢弃）才让进游戏。UUID 没写 SHALL 由网址算。`require-resource-pack=true` 时回答不要的 SHALL 断开；别的失败照样让进。SHA-1、UUID、提示写错的 SHALL 记警告；UUID 写错的不推。

#### Scenario: 等玩家装好
- **WHEN** 客户端回了接受、下载好了，过一会儿才回装好
- **THEN** 装好之前不在在线名单里，之后进游戏；推的包带着网址、SHA-1 和有颜色的提示

#### Scenario: 不要这个包
- **WHEN** 客户端回答不要
- **THEN** 没写必须装的照样进游戏，写了的被断开；必须装的包下载失败时照样进

#### Scenario: 配置写错
- **WHEN** SHA-1 不是 40 位十六进制、提示不是 JSON，或者 UUID 写错
- **THEN** 日志有警告；前两样照样推包，UUID 写错的不推、直接让进
