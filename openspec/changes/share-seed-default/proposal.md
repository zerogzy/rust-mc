# 专用服务器默认把种子给客户端（share-seed-default）

## Why

用户 2026-12-27 22:4x 定：专用服务器默认给种子，省带宽。客户端自己能生成的列，没被改过时只发约 14 字节，整列发要约 2.5 KB。

这推翻 2026-12-26 09:30 定的默认不给。代价用户已接受：拿到种子的人能算出矿物和结构在哪。原版不把种子告诉客户端，但现成的模组照样能从地形反推出来。

## What Changes

- `rmc-share-seed` 的默认值从 `false` 改成 `true`，新生成的 `server.properties` 里也是 `true`。
- 已经有配置文件的服务器不变：里面写着什么就是什么。
- 只凭种子算不出来的世界（真实地球、模组的生成器）照旧不发，照旧在日志里提醒。单人对局域网开放照旧发。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `gen-handshake`：「服务器决定给不给种子」换成「服务器默认把种子给客户端」，默认值反过来，多一个「关掉就不给」的场景。

## Impact

`server/src/properties.rs`；`docs/总纲/计划.md` 联机一节的说明。协议和存档不变。
