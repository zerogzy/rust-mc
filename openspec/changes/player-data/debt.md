# 留下的

- 骑着的动物不跟人走：原版玩家离开时把坐骑写进他的文件（`RootVehicle`），这里动物留在世界里。
- 别的玩家牵着的绳子，存档再打开第一刻就断，掉一根拴绳；原版先等 100 刻，人在这之前回来就接上（`Leashable.tickLeash`）。
- 命令标签（`/tag`）、记分板名字没有按人分到玩家文件里，还在 `world.json` 的 `commands`。
- `players/stats`、`players/advancements` 不归这里。
- `session::open`、`session::save` 假定 0 号位是房主。专用服务器没有房主，收口时处理。
- 驯服的狼不打任何驯服的动物，原来就这样；原版的狼会打别人的狼（`Wolf.wantsToAttack`）。
- 命令只认得执行的那个人：`execute on owner` 遇到主人是别人的动物，找不到人。等命令认得在场的每个人再接上。
- **0 号位以外的人的进度、学会的配方没写进玩家文件**：在 `sim::commands::Own` 里，人走了就没了。存处归命令那边的进度一并定。
