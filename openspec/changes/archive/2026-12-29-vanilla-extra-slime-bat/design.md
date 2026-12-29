# 设计

## D1 自己写移动

原版史莱姆的 `MoveControl` 和蝙蝠的 `customServerAiStep` 都不走寻路：自己定朝向、速度、往前的输入。照样给两个入口：Goal 里和 `custom_server_ai_step` 里调 `GoalCtx::set_travel(speed, forward)`，这一刻有它就不看寻路，照 `LivingEntity.travel` 推一下；不调的那一刻不使劲。

`custom_server_ai_step` 在 Goal 之后、转头之前跑，和 `Mob.serverAiStep` 的次序一样。

## D2 大小

`EntityType` 的尺寸乘上 `dimensions_scale(mob)`，宽、高、眼睛一起乘（`EntityDimensions.scale`）。大小在 `EntityFields` 里，存盘、同步沿用那一套；读完以后调一次 `loaded`，把跟大小走的属性换掉，血不动。

压扁的程度原版是客户端自己算的。这里生物的画面数据都从服务端来，所以同步 `oldSquish`、`squish` 各一个字节（精度 1/100，1 格高的差不到 1 厘米）。

## D3 裂开

原版在 `remove` 里裂。引擎对应的是倒地动画放完、要从表里拿掉的那一刻，调 `on_removed`。裂出来的照 `ConversionType.SPLIT_ON_DEATH`：带走药水效果和「不消失」，不走 `finalizeSpawn`。

## D4 碰着就打

原版是 `Player.aiStep` 里碰着的实体各调一次 `playerTouch`。引擎的玩家和生物不在一处算，改由史莱姆自己每刻找碰着它的玩家：玩家的碰撞箱水平外扩 1 格、上下半格，和自己的相交。每刻一次、判断一样，先后不同不影响结果。

「真打伤了才放声音」要等玩家那边算完，所以声音挂在那一下上（`Out::hit_sounds`），伤到了才放。
