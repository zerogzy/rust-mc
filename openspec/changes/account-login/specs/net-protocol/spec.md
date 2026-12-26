## ADDED Requirements

### Requirement: 登录时验证账号

服务端配了验证时，系统 SHALL 照原版的次序验证网络连接：服务端发 `hello` 和挑战，客户端向账号服务器登记，服务端查到以后用账号服务器给的档案登录。登记用的字符串 MUST 由这条连接的会话密钥算出。验证在别的线程上做，不堵 `tick`。内存通道不验证。

#### Scenario: 验证通过

- **WHEN** 服务端配了验证，客户端带着能登记的账号分别从 QUIC、WebSocket 登录，账号服务器给出的档案 UUID 不是离线算法算的，带一条签名的 `textures` 属性
- **THEN** 两端登记和查询用的字符串相同，客户端和服务端看到的档案都是账号服务器给的那一份，含属性

#### Scenario: 没有登记

- **WHEN** 客户端回了 `key` 但账号服务器查不到这次登记
- **THEN** 客户端收到 `multiplayer.disconnect.unverified_username`，没有玩家进入

#### Scenario: 账号服务器连不上

- **WHEN** 服务端查询时账号服务器连不上
- **THEN** 客户端收到 `multiplayer.disconnect.authservers_down`，没有玩家进入

#### Scenario: 客户端没登录

- **WHEN** 服务端要验证，客户端没有账号
- **THEN** 客户端以 `disconnect.loginFailedInfo` 断开，参数是 `disconnect.loginFailedInfo.invalidSession`，没有玩家进入

#### Scenario: 转发别人的登录

- **WHEN** 玩家连到恶意服务器，它同时用玩家的名字去连正主，把正主的 `hello` 和挑战原样转给玩家，等玩家登记完再回 `key`
- **THEN** 正主查不到登记，断开它，原因是 `multiplayer.disconnect.unverified_username`

#### Scenario: 挑战不对

- **WHEN** 客户端回的 `key` 里挑战和服务端发的不同，或者没等到 `hello` 就发 `key`，或者验证的时候又发一次 `key`
- **THEN** 服务端断开这条连接，没有玩家进入

#### Scenario: 查询卡住

- **WHEN** 账号服务器一直不回答，超过登录时限
- **THEN** 这条连接以 `multiplayer.disconnect.slow_login` 断开；等的这段时间别的玩家照常收发

#### Scenario: 内存通道不验证

- **WHEN** 服务端配了验证，单人玩家从内存通道登录
- **THEN** 不经过账号服务器，直接进入游戏

### Requirement: 档案的属性

玩家档案 SHALL 带属性（名字、值、可以没有的签名），随登录完成和玩家列表发给客户端。最多 16 条，名字、值、签名各最多 64、32767、1024 个字符，超过的 MUST 是编码或解码错误。

#### Scenario: 往返

- **WHEN** 一份带两条属性（一条有签名、一条没有）的档案分别放进 `login_finished` 和 `player_info_update` 的 `ADD_PLAYER`，编码再解码
- **THEN** 和原来的相同

#### Scenario: 超过上限

- **WHEN** 档案有 17 条属性，或者值有 32768 个字符
- **THEN** 编码报错；手写出这样的字节去解码也报错，不 panic
