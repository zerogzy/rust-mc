# compat-bridge-2 欠下的事

冲刺结束后并进 `docs/待办.md`。

## 照当天的做法没跑的

- 收尾的端到端：`bridge-play:eat` 在合进 `mod-entity-ai`、`mod-client-events` 以后跑过，第一步的 `bridge:show`、`bridge-play:trapdoor|path` 和展示清单没跑。合回以后由规划会话走查。
- 跑分：`bench_hooks`、客户端 `--bench`、一次事件回调和一次吃完回调的时间都没量。带监听的 Java 模组每刻至少进一次 JVM，要补的先量这个。

## 没做的：方块实体和菜单（任务 7.1）

对家具的 jar（`mcw-furniture-3.4.2-mc26.3neoforge.jar`）跑过链接检查：缺 194 条（类 61、方法 74、重写的方法 27、字段 29、没实现的抽象方法 3）。里面有 Java 写的界面 `FurnitureStorageScreeen` 和椅子、沙发两个实体，这两样不在本变更范围，补完方块实体和菜单它也装不全。

带 `--mods` 又不写 `mcwfurnitures`、`waddles` 时，它们的 jar 会交给桥，因为缺类（`EntityBlock`、`SpawnEggItem`）装不上：写一条错误、跳过，不影响别的模组（用 `--mods appleskin` 跑试玩看过）。`carryon`、`mousetweaks` 带 Mixin，写警告、跳过。

## 事件

- 引擎的事件缺的字段：左键点到的面（`null`）；放置前的方块、`getBlockSnapshot`、`getPlacedAgainst`；方块掉落的经验；格挡掉的伤害；点生物的位置；右键方块、点生物只触发主手一次。
- `RightClickBlock` 只设 `setUseBlock` 或只设 `setUseItem` 不起作用，写一次警告；两样都不许才算取消。
- 取消死亡不起作用，写一次警告。`mod-entity-ai` 已经让引擎支持了（`LivingDeath.cancel`、`set_health`），桥还没接。
- `LivingIncomingDamageEvent`、`LivingDamageEvent.Pre`：`mod-entity-ai` 在引擎里加了对应的事件，桥还没接，监听了只写警告。客户端事件（`mod-client-events`）同样没接。
- `receiveCanceled` 不起作用：取消以后，后面的监听都收不到。
- 启动以后才登记、引擎没订阅过的监听收不到，写一条警告。
- 监听里：`isRainingAt` 不看气候，沙漠、雪地也算下雨；查不了红石信号（抛异常，按监听出错处理）；`scheduleTick`、`levelEvent`、`hurtAndBreak` 只写警告。
- 登记了的网络包不收发，写一条警告。

## 物品

- 吃完的回调里读写不了方块；不知道是哪只手，两只都算正在吃的这一叠，换物品按主手算。
- 引擎不会调的方法（`inventoryTick`、`hurtEnemy`、`mineBlock`、`releaseUsing`、`onUseTick`、`isFoil`、`getUseDuration` 等）重写了只写一条日志。
- `Consumable` 自定义的声音、`hasConsumeParticles` 不带过来。
- 食物营养是 0、饱和不是 0 的表示不了，饱和算 0，写一条警告。
- 提示文字只带翻译键、参数和 16 种颜色；有后接文字的整行变成写死的文字，不跟着语言换。

## 配置

- 同一个文件里两项重名，引擎启动时报错；NeoForge 是后一个盖掉前一个。
- `set` 只改内存，`save` 写警告；游戏中改文件不会重新读，`ModConfigEvent.Reloading`、`Unloading` 从不触发。
- 值只认布尔、整数、长整数、双精度、文字、枚举和它们的列表；`define(列表, 校验函数)` 不校验，写一次警告。
