## ADDED Requirements

### Requirement: 暗处生成

登记了怪物生成规则的类型 SHALL 照原版 26.3 `Monster.checkMonsterSpawnRules`：难度不是和平，那一格方块光是 0，天空光不大于 0 到 31 的随机数，亮度不大于 0 到 7 的随机数，打雷时天空光减 10 再算。

#### Scenario: 夜里在露天生成

- **WHEN** 午夜，全是草方块、没有灯的平地，名单里只有测试怪物，走 2000 刻
- **THEN** 放出了测试怪物，离玩家都在 24 格以外

#### Scenario: 白天露天不生成

- **WHEN** 同上，换成正午、晴天
- **THEN** 一只也没有

#### Scenario: 有灯不生成

- **WHEN** 同上，午夜，每一格的方块光都是 1
- **THEN** 一只也没有

#### Scenario: 和平难度不生成

- **WHEN** 同上，午夜，难度是和平
- **THEN** 一只也没有

### Requirement: 走远了消失

怪物 SHALL 照 `Mob.checkDespawn`：离最近的玩家超过 128 格当刻消失；超过 32 格、而且 600 刻没动静以后每刻有 1/800 的机会消失；32 格以内不消失。刷怪蛋、`/summon` 放的和被玩家打过的 SHALL 同样会消失（26.3 这几处都不调 `setPersistenceRequired`）。

#### Scenario: 超过 128 格

- **WHEN** 一只怪物离唯一的玩家 130 格，走 1 刻
- **THEN** 它不在了

#### Scenario: 近处的留着

- **WHEN** 一只怪物离玩家 20 格，走 3000 刻
- **THEN** 它还在

#### Scenario: 刷怪蛋放的一样消失

- **WHEN** 用刷怪蛋放一只，玩家走到 130 格外，走 1 刻
- **THEN** 它不在了

### Requirement: 着火

生物 SHALL 能着火，照 `Entity.baseTick`：每 20 刻受 1 点着火伤害，进水或淋雨就灭，不怕火的类型不着。着火还剩多少刻 SHALL 随存档，画面上 SHALL 有火焰。

#### Scenario: 烧到时间

- **WHEN** 把一只血 20 的测试怪物点着 8 秒，走 200 刻
- **THEN** 它少了 8 点血，不再着火

#### Scenario: 进水就灭

- **WHEN** 着火的生物走进水里
- **THEN** 下一刻不再着火

#### Scenario: 存档读回

- **WHEN** 存一只还要烧 100 刻的，再读回来
- **THEN** 它还要烧 100 刻

### Requirement: 晒太阳

官方标签 `burn_in_daylight` 里的类型 SHALL 照 `Mob.burnUndead`：白天、看得见天、亮度大于 0.5、不在水里雨里时，按原版的概率点着 8 秒；头上有东西时不着。

#### Scenario: 正午露天

- **WHEN** 正午晴天，露天放一只登记成僵尸的测试怪物，走 600 刻
- **THEN** 它着过火

#### Scenario: 在屋檐下

- **WHEN** 同上，头顶有一层石头，它站着不动
- **THEN** 走 600 刻没有着过火

### Requirement: 射箭

生物 SHALL 能射箭，照 `AbstractArrow`：空气里每刻速度乘 0.99、下落 0.05，水里乘 0.6；打中活物的伤害是速度乘基础伤害向上取整；扎在方块里 1200 刻后消失，扎着的方块没了就掉下来。生物射的箭玩家捡不起来。

#### Scenario: 打中玩家

- **WHEN** 生存模式的玩家站在 10 格外，一只生物朝他射一箭，不带偏差
- **THEN** 玩家受伤一次，死因的种类是箭，箭没有了

#### Scenario: 扎在方块里

- **WHEN** 朝 5 格外的石头墙射一箭
- **THEN** 箭停在墙面上，速度是 0；走 1199 刻还在，再走 2 刻没有了

#### Scenario: 墙没了

- **WHEN** 箭扎在墙上，把那一格换成空气
- **THEN** 箭往下掉

### Requirement: 手里的东西

生物 SHALL 有主手、副手和四件穿戴，随存档、同步给客户端，主手的画在手上。死了照 `Mob.dropCustomDeathLoot`：被玩家打死时每件 8.5% 掉出来。

#### Scenario: 存档读回

- **WHEN** 一只主手拿铁剑的存了再读
- **THEN** 主手还是铁剑

#### Scenario: 被玩家打死才掉

- **WHEN** 1000 只主手拿铁剑的，玩家打死一半，摔死一半
- **THEN** 玩家打死的掉了 25 到 65 把铁剑，摔死的一把也没有

### Requirement: 原版的战利品表

全名在 `minecraft` 命名空间的模组类型 SHALL 按官方 jar 的 `data/minecraft/loot_table/entities/<名>.json` 掉东西。表里引擎没有的物品 SHALL 只空掉那一项。没有官方 jar 时 SHALL 什么都不掉，写一条警告。

#### Scenario: 表里有引擎没有的物品

- **WHEN** 一张表有两池，一池是引擎没有的物品，一池必掉 1 个骨头
- **THEN** 掉出 1 个骨头
