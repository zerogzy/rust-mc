# commands-online

## Why

用户 2026-12-26 要求把原版 26.3 的命令做全、联机做完（`docs/冲刺.md`「续期」）。命令引擎里只有一个玩家实体，指的是轮到的那个人：专用服务器上 `tp Bob`、`give @a`、`execute as @a` 都够不着别人，封禁和踢人虽然看得到每个人，按位置、模式、标签、NBT、进度、远近选却报"还没有"。原版命令另外还剩一处没做：`data modify … compute`。

## What Changes

- 引擎里每个在线的玩家各是一个实体，按编号认。选择器、玩家名、UUID 选得到每个人，全部条件和次序照 `EntitySelector`。
- 对玩家的命令对选到的每个人各做一遍，反馈照原版分一个人和几个人；几个人时返回人数或总数。
- `execute as <别人>` 之后，"自己"是那个人，说给发命令的人的话仍然回到发命令的人。
- `msg`、`teammsg` 按人发。
- `bossbar set … players`、`bossbar get … players` 认得几个人。
- 标签、多出来的 NBT 跟着人：离开时带走，存进他自己的玩家存档；学会的配方、进度也一样（现在只存 0 号位那个人的）。
- `data modify … compute`（`default`、`block <位置>`、`entity <目标>`，各接 `float`、`integer`），照 `LootContextSources`。
- **行为变了**：`kick @a[distance=..5]` 原来报错，现在照原版选（规格里那个场景改掉）。
- 不做：`playsound`、`stopsound`、`particle`、`swing` 只让目标听见看见（`Event` 里没有收的人，归 `net-effects`）；对话框、血条、后处理效果、定位栏发给远端玩家（还没有包）；命令方块。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `commands-core`：几个玩家在场时选择器和命令怎样对待他们；`data modify` 的 `compute` 来源。
- `commands-admin`：`kick` 按位置选人。

## Impact

- `crates/sim/src/commands/`：`EntityId::Player` 带编号；`Host` 加 `ids`、`body`、`ride_of`、`turn`；`own.rs`；删 `selector/online.rs`；`exec.rs` 加换人；十几个命令文件。
- `crates/game/src/{command,someone,cmd}.rs`，`crates/server/src/world/save{,/players}.rs`、`world/session.rs`。
- 玩家存档多一项可以没有的 `commands`，旧存档照读。专用服务器的 `world.json` 不再写 0 号位那个人的标签和进度。
