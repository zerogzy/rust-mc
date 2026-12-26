# net-protocol

## MODIFIED Requirements

### Requirement: 状态查询

客户端 SHALL 能在不登录的情况下问服务器的状态：说明文字、在线人数和上限、玩家样本、版本、服务器图标（PNG 的字节，可以没有）。服务端由调用方决定回不回答。照原版 `ServerStatusPacketListenerImpl`，只是放在登录阶段开头。

#### Scenario: 查到状态

- **WHEN** 服务端的 `ServerHooks::status` 返回一份状态（说明"你好"、上限 20、在线 2、样本两个档案），客户端连上后调 `status::query`
- **THEN** 得到同样内容的状态和一个往返时间，服务端没有产生 `PlayerJoined`，查完连接关闭

#### Scenario: 不回答

- **WHEN** `ServerHooks::status` 返回 `None`，客户端调 `status::query`
- **THEN** 查询失败（连接被关），没有收到状态

#### Scenario: 只答一次

- **WHEN** 客户端在同一条连接上发两次 `status_request`
- **THEN** 第一次得到回答，第二次连接被断开

#### Scenario: 登录以后不认

- **WHEN** 客户端发了 `hello` 以后再发 `status_request`
- **THEN** 连接被断开

#### Scenario: 查询的包往返

- **WHEN** 把 `status_request`、`ping_request`、`status_response`（带和不带玩家信息各一个）、`pong_response` 编码再解码
- **THEN** 内容相等；截短的字节解码报错

#### Scenario: 带图标

- **WHEN** `ServerHooks::status` 返回的状态带一万字节的图标，客户端调 `status::query`；另外把带图标的 `status_response`（带和不带玩家信息各一个）编码再解码
- **THEN** 查到的图标和给的每个字节都一样；编码往返内容相等，截短的字节解码报错

