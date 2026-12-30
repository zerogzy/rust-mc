# 村里原有的方块照原版补齐

## Why

`vanilla-extra-workstations` 的源码对照查出，引擎里早就有的床、堆肥桶、木桶和 26.3 有几处不一样。村民睡觉看床的 `occupied`，农民往堆肥桶里放东西，这两样现在都做不了；另外几处玩家平时就碰得到。

## What Changes

- 床：有人躺下时整张床 `occupied=true`，起来、传送、重生、退出、关世界时变回 `false`。
- 堆肥桶：漏斗、投掷器从上面放得进去；没堆满的堆肥桶挡住下面的漏斗，不吸桶里的掉落物；漏斗抽骨粉不出声；骨粉从桶口上面出来；放下来就是 7 级的过 20 刻变 8 级。
- 木桶、发射器、投掷器、活塞、侦测器、合成器：朝向只看玩家看的方向，不看点到的面。
- 箱子、木桶几个人同时开：头一个打开、最后一个关上时才出声，木桶这时才开合。
- 模组接口：`Edits` 公开敲钟、往堆肥桶放一个、从堆肥桶拿骨粉三个方法；农夫乐事的绳子改用敲钟的方法，村民听得见。

## Capabilities

### New Capabilities

- `village-blocks`：床、堆肥桶、木桶这些村里原有方块的行为。

### Modified Capabilities

无。

## Impact

- 代码：`crates/game`（睡觉）、`crates/server`（退出、关世界）、`crates/sim`（放置、堆肥桶、漏斗、容器）、`crates/modapi`、`mods/farmersdelight`。
- 玩家看得见的变化都是往 26.3 靠，不装 `vanilla_extra` 也有。
- 存档、联机协议的格式不变。老存档的床都是 `occupied=false`，照样能用。
