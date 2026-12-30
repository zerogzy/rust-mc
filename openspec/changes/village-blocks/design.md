# 设计

## D1 床的 occupied

- 26.3 `LivingEntity.startSleeping` 把床头写成 `occupied=true`，床脚由 `AbstractBedBlock.updateShape` 抄过来；`stopSleeping` 写回 `false`。`vanilla_shape` 的床分支照抄：另一半还在时抄它的 `occupied`。
- `Game::lie_down` 判断有没有人躺着，改成看床头的 `occupied`（`BedBlock.useWithoutItem`）。把村民赶下床（`kickVillagerOutOfBed`）由村民那条线接，这里在判断的地方留出位置，写进它要做的事。
- 躺下、`teleport`、`moved`、`respawn` 手里没有能改的世界，把（床头，有没有人）记进 `Game::beds`，由 `settle_beds` 按次序写进世界：手上的事办完、命令走完、每人睡觉那一步开头各写一次。`wake` 手里有世界，当场写。床已经不在了就什么都不写。
- `lie_down` 同时还看别的玩家躺在哪：同一刻里两个人点同一张床，头一个的 `occupied` 可能还没写。
- `teleport` 现在不清 `sleep`，26.3 `ServerPlayer.teleportTo` 会叫醒，一起补上。
- 退出（`session::leave`）和关世界（`session::close`）在存玩家之前先叫醒，照 26.3 `ServerPlayer.disconnect`。
- 只在服务端写。客户端的影子 `Game` 从同步来的数据里得到 `sleep`，不走 `lie_down`，床的方块照服务端发的显示。
- 惊醒看 `Vitals::roused`：过了各种免疫、模组没取消就算，无敌时间里的也算（`hurtServer` 在算伤害之前叫 `stopSleeping`，NeoForge 的 `onEntityIncomingDamage` 又在它前面）。躺下时清掉，躺下以前挨的不算。原来看 `hurt_time == 10`，那时已经减过一次，生物打的都醒不了。死了、成了旁观者的，每刻看一次。
- 已经躺着、死了的躺不下（`ServerPlayer.startSleepInBed`）。
- 草床在 `settle_beds` 里拆：原版每种离开都走 `onStopSleeping`。
- 程序崩溃时没清掉的床会一直是 `true`，见 debt.md。

## D2 堆肥桶

- 加一层（几率、7 级定 20 刻）从 `use_composter` 里拆成 `add_layer`，右键、漏斗、模组共用。粒子和声音照 `levelEvent 1500`：成功、不成功是两种声音。
- 放进去：只从上面、一次一个、等级小于 7、物品能堆肥（`InputContainer`）。漏斗朝下对着它、投掷器朝下对着它都走这里；不成功也用掉那一个。
- 26.3 的堆肥桶任何等级都是容器：漏斗在它下面时，只有 8 级拿得到骨粉，别的等级什么也不做，也不去吸掉落物。投掷器对着它而放不进去时，东西留在投掷器里，不扔出来；合成器一堆只进得去一个，剩下的扔出来。
- 右键放东西升不升级看运气，客户端不预测，等服务端（`useItemOn` 里的 `level instanceof ServerLevel`）。
- 抽骨粉（`OutputContainer.setChanged`）不出声；右键拿出声。右键拿的骨粉出现在桶上面 1.01 格，水平方向随机偏 ±0.35。
- 放下来（含 `/setblock`、活塞推）是 7 级时定 20 刻（`onPlace`）。

## D3 朝向

26.3 这六种用 `getNearestLookingDirection()`，是没调过次序的头一个；只有复数的 `getNearestLookingDirections()` 把点到的面提到前面。`Ctx` 加 `nearest_look()`，这几个分支改用它，别的（砂轮、按钮、火把）照旧用 `looking()`。模组的 `PlaceCtx` 也加上单数的 `nearest_looking_direction()`，农夫乐事的篮子改用它（`BasketBlock.getStateForPlacement`）。

## D4 几个人同时开

`Edits::view` 已经数了 `viewers`。改成照 `ContainerOpenersCounter`：从 0 到 1 时开、从 1 到 0 时关，别的时候没有声音，木桶的 `open` 也不动。末影箱里的东西每个人是自己的，盖子和声音一样照人数（`EnderChestBlockEntity` 也有 `openersCounter`），引擎现在没数，一起补上。

原版每 5 刻重数一遍人（`recheckOpeners`），这里不重数，靠开和关成对：`open_menu` 先关掉开着的；大箱子少了一半时，界面关掉，剩下的一半照样减一个人；关世界前替每个人关掉。

## D5 给模组的接口

`Edits` 上公开：

- `ring_bell(pos, dir, by_player)`：声音、晃动、`BellRing`。`dir` 是往哪边晃。
- `insert_compost(pos, stack: &mut Stack) -> bool`：`ComposterBlock.insertItem`，等级小于 7 而且能堆肥时用掉一个，返回用没用掉。和原版一样没有声音和粒子。
- `compost_effects(pos, up)`：放进去的声音和粒子（`levelEvent 1500`），`up` 是升没升级。原版的农民放完一批才出一次（`WorkAtComposter.spawnComposterFillEffects`），所以分开。
- `extract_compost(pos) -> bool`：`ComposterBlock.extractProduce`，8 级时在桶上面掉骨粉、出声、清空。

名字没有 NeoForge 可照，写在文档注释里。农夫乐事的绳子改用 `ring_bell`，声音和晃动不变，多了事件。

## D6 测试

场景测试放 `crates/sim`、`crates/game`、`crates/server`（退出、关世界）、`mods/farmersdelight`，都不读本机文件，在 CI 上跑。没有新的画面，截图只看一样：两个人时有人躺着的床，床的样子不变。这一条由 `occupied` 不影响模型保证（方块状态文件里没有这个属性），不另外拍图。
