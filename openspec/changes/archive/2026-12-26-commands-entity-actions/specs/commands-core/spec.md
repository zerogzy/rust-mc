## ADDED Requirements

### Requirement: stopsound 命令

`stopsound <玩家> [<类别>|*] [<声音>]` SHALL 照 `StopSoundCommand` 停掉正在放的声音：写了类别只停这一类，写了声音只停这个声音，都没写就全停。返回选中的玩家个数，和有没有停掉东西无关。

#### Scenario: 停一个声音

- **WHEN** 正在放 `block` 类的 `minecraft:block.anvil.land` 和 `player` 类的 `minecraft:entity.player.levelup`，执行 `stopsound @s block minecraft:block.anvil.land`
- **THEN** 前一个停了，后一个还在放；反馈是 `commands.stopsound.success.source.sound`，返回 1

#### Scenario: 不分类别

- **WHEN** 同一个声音在 `block` 和 `player` 两类里都在放，执行 `stopsound @s * minecraft:block.anvil.land`
- **THEN** 两个都停了，反馈是 `commands.stopsound.success.sourceless.sound`

#### Scenario: 全停

- **WHEN** 执行 `stopsound @s`
- **THEN** 一个声音都不剩，反馈是 `commands.stopsound.success.sourceless.any`

#### Scenario: 没有这个类别

- **WHEN** 执行 `stopsound @s nosuch`
- **THEN** 解析不过
