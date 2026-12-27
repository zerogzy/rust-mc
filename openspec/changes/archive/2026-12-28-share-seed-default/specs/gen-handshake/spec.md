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

## MODIFIED Requirements

### Requirement: 一样才用

客户端 SHALL 先比指纹，和自己的一样才建地形，建好以后告诉服务器。指纹不同、生成器不是引擎自带的、设置不对时 SHALL 告诉服务器建不了，照旧玩，不断开，记下原因。建地形 SHALL 不占画面所在的线程。

#### Scenario: 两边一样

- **WHEN** 服务器开了 `rmc-share-seed`，客户端和它一样，进来后等一会儿
- **THEN** 客户端手里有地形，服务器知道他准备好了

#### Scenario: 原版地形逐格相同

- **WHEN** 服务器是原版地形的世界，客户端准备好以后，自己算出几列
- **THEN** 每一格都和服务器用同一个种子新生成的一样

#### Scenario: 指纹不一样

- **WHEN** 服务器发来的指纹和客户端的不同
- **THEN** 客户端没有建地形，告诉服务器建不了，仍然连着，区块照收

#### Scenario: 服务器发来不能用的设置

- **WHEN** 指纹一样，但生成器是模组的，或者设置读不懂
- **THEN** 客户端没有建地形，仍然连着，记下了原因
