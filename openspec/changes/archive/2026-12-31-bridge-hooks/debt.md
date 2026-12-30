# 没做的

前两节是给以后的引擎变更的清单：引擎没有回调，桥接不了。「拿来做什么」说的是模组通常的用法，不是在哪个 jar 里查到的；查到了的写明 jar。

## 引擎没有的回调

| Java | 拿来做什么 |
|---|---|
| 方块 `attack` | 左键点一下就有反应的方块（音符盒、龙蛋那种） |
| 方块 `skipRendering` | 同种方块贴着时不画中间的面（玻璃、冰） |
| 物品 `inventoryTick` | 放在身上每刻起作用的：磁铁、充电的工具、护符 |
| 物品 `hurtEnemy`、`postHurtEnemy` | 武器打中时加效果、扣耐久 |
| 物品 `mineBlock` | 工具挖完方块扣耐久、连锁挖掘 |
| 物品 `getDestroySpeed`、`isCorrectToolForDrops` | 自己写的工具挖得多快、掉不掉东西 |
| 物品 `canAttackBlock`、`canDestroyBlock` | 创造模式拿着剑不拆方块 |
| 物品 `isFoil` | 不带附魔也发光 |
| 物品 `isBarVisible`、`getBarWidth`、`getBarColor` | 图标下面的电量、容量条 |
| 物品 `getUseAnimation` | 按住时的姿势：拉弓、举盾、举矛 |
| 物品 `onCraftedBy` | 合成时写进数据、给成就 |
| 生物 `getBreedOffspring`、`canMate` | 生下来的是哪种、随父母的花色 |
| 生物 `getBaseExperienceReward` | 打死给多少经验 |
| 生物 `die`、`dropCustomDeathLoot` | 死时放东西、掉装备 |
| 生物 `hurtServer` | 免疫、反击、按伤害的数改；引擎分成三段，不带数 |
| 生物 `checkDespawn`、`removeWhenFarAway` | 离远了消不消失 |
| 生物 `getAmbientSoundInterval` | 多久叫一次 |
| `RightClickBlock` 的 `setUseBlock`、`setUseItem` | 只拦方块的反应、照样用手里的物品，或者反过来 |
| 跨模组的 `receiveCanceled` | 别的模组取消了的事件也要收到（统计、保护类模组） |

## 引擎的回调给得比原版少

- `canBeReplaced`：没有位置、点的面和点到的地方。
- `stepOn`、`fallOn`：只有玩家，生物踩上去、摔上去不调；`stepOn` 里读不到世界；`fallOn` 不调 `super` 免不了摔伤，引擎已经按另一处算过了。
- `playerWillDestroy`：返回的状态不用。
- `stepOn`、`entityInside`：里面给实体加效果、点燃还不行，读不到别的格子；生物只有种类和位置，走桥的生物给的也是壳，不是它自己的对象；`makeStuckInBlock` 没有接（引擎有 `stuck_multiplier`，只管玩家、不看是谁）。
- `entityInside`：引擎只看走完以后身子碰着的格子，一刻里飞快穿过的不算；`getEntityInsideCollisionShape` 不问，一律按整格。
- `animateTick`：里面读不到世界。
- `onUseTick`：不能改方块。
- `mobInteract`：引擎不说是哪只手，一律当主手；手里的物品一次只能用掉一个、换成一个或磨损一点；读不到方块；`super.mobInteract` 喂掉的那一个，模组接着问手里的东西时还数在里面。
- `finalizeSpawn`：读不到方块，改不了别的实体；`SpawnGroupData` 不传给一群里的下一只；没有 `AgeableMobGroupData`，几成是小的改不了（26.3 的北极熊是一定生小的），用到它的 `finalizeSpawn` 从那一行起不做，日志里说一次。
- `travel`：参数里只有往前走多快，没有侧着走和往上；调了 `super.travel` 的由引擎在模组的方法返回以后才挪，写在 `super` 后面、要看挪完以后位置的代码看到的是挪之前的。
- `playStepSound`：只有固定的一个名字，在石头上问的，音量和音调不起作用。
- `receiveCanceled`：只管同一个模组的；引擎里事件一被取消，别的模组就收不到了。取消以后本模组后面几档的监听马上接着做，会赶在别的模组前面几档的前头。
- `LivingIncomingDamageEvent.addReductionModifier`、`DamageContainer` 里护甲和格挡各减了多少：引擎没给，读到 0，改的不起作用。每个模组、每一档拿到的是新的一份 `DamageContainer`，数值接着上一个的。
- `LivingEntity.setHealth`：只在死亡事件里有用。

## 和原版不一样的先后

- 按住使用用满了，`finishUsingItem` 比原版晚一刻。
- 生物的 `tick` 里写在 `super.tick()` 前面的代码，在移动以后才跑。
- `getVoicePitch`、`playStepSound` 只在注册时问一次，随生物的样子变的不起作用。

## 源码对照后留下的

- 吃不下时模组还硬要 `startUsingItem` 的食物：按住用得起来，用满了不加饥饿值、不减数量。
- `playStepSound` 里只调 `super` 的（原版放脚下方块的脚步声）：引擎的生物没有这一声，按没有脚步声算。
- `DamageSources` 里引擎没有的种类（挤压、凋零、龙息、脱水、`/kill`）按 `generic` 扣血；`enderPearl()` 没有接。
- `shouldRedstoneWireConnectTo`：引擎只看是不是信号源，重写了的在日志里说一声。
- `setShouldCauseSideEffects`：引擎关不掉受伤的声音和击退。
- 区块第一次生成时放的一群，`finalizeSpawn` 的原因是 `NATURAL`，原版是 `CHUNK_GENERATION`：引擎的 `Why` 没有这一种。
- `mobInteract` 没调 `super`、用掉了手里的东西又返回 `PASS`：用掉的那一下不算。
- `entityInside` 里把实体打死以后，这一刻剩下的格子还接着调，原版停下。
- `LivingDamageEvent.Post`：伤害改成 0、全被吸收的不触发；`getInflictedDamage()` 是掉的血，原版还没减吸收。`LivingIncomingDamageEvent.setAmount(0)` 对生物等于取消。玩家死的那一下 `Post` 在 `LivingDeathEvent` 前面。引擎原来就这样。
- 生物在无敌时间里挨更重的一下，引擎不补差额；环境伤害里能无视抗性、无敌时间的种类也没有区分。引擎原来就这样。
- 空着的副手不对生物调 `mobInteract`。
