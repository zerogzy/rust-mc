## REMOVED Requirements

### Requirement: 服务器决定给不给种子

**Reason**: 用户 2026-12-27 定专用服务器默认给种子，和这条的「默认不给」相反。
**Migration**: 换成「服务器默认把种子给客户端」。不想给的在 `server.properties` 里写 `rmc-share-seed=false`；已经写着 `false` 的不用动。

## ADDED Requirements

### Requirement: 服务器默认把种子给客户端

专用服务器 SHALL 在 `rmc-share-seed` 是 `true` 时把种子发给客户端，默认是 `true`；是 `false` 时 SHALL 不发。单人世界对局域网开放时 SHALL 发给来客。只凭种子算不出来的世界（真实地球、模组的生成器）SHALL 不发，开着时在日志里提醒。

#### Scenario: 专用服务器默认给

- **WHEN** 用默认配置开服务器，一个客户端进来
- **THEN** 客户端收到种子，配置文件里有一行 `rmc-share-seed=true`

#### Scenario: 专用服务器关掉就不给

- **WHEN** 配置里写着 `rmc-share-seed=false`，一个客户端进来，走到区块发完
- **THEN** 客户端没有收到种子

#### Scenario: 局域网来客

- **WHEN** 单人的世界对局域网开放，来客进来
- **THEN** 来客收到这个世界的种子，房主自己不收

#### Scenario: 别的生成器

- **WHEN** 配置里开了，世界用的是模组登记的生成器
- **THEN** 客户端没有收到种子，服务器的日志里有一句提醒
