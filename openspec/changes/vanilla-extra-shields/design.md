# 设计

对照的原版源码（26.3）：`BlocksAttacks`、`LivingEntity.hurtServer`、`applyItemBlocking`、`getItemBlockingWith`、`getSecondsToDisableBlocking`、`Player.blockUsingItem`、`ItemCooldowns`、`ServerItemCooldowns`、`ShieldItem`、`ShieldDecorationRecipe`、`AbstractArrow.onHitEntity`、`ProjectileDeflection`、`ShieldModel`、`ShieldSpecialRenderer`、`HumanoidModel.poseBlockingArm`。

## D1 做的次序

受伤的次序由 `change/enchantment-effects` 重排（头盔、无敌时间、盔甲耐久）。挡伤害插在它前面，所以那一组等它合回 main 再写；冷却、物品、合成、画法和它不相干，先做。

## D2 冷却

`Player` 带一份 `ItemCooldowns`：组 → (开始, 结束)，照原版用自己的刻数，每个玩家刻走一下。

- 服务端：开始、结束各发一个 `cooldown` 包给本人（协议里已经有这个包，不加版本号）。
- 客户端：照包记，自己也走刻；时长 0 是去掉。
- 用东西之前查：服务端和客户端的预测走同一处（`Interact` 开始用物品的地方），两只手各查各的。
- 重生时照原版换新的 `Player` 那样清掉；不存档。换维度时原版服务端还是同一个 `ServerPlayer`（`teleport`），冷却接着走，只有客户端换了新的 `LocalPlayer`、看不见盖层；本项目还没有多个维度，做的时候照这个来。

## D3 在哪判断挡不挡

`Player::hurt_in` 现在只知道伤害的种类和大小。加一个 `hurt_by(view, Hit)`，`Hit` 带：种类、伤害、来处（`Option<DVec3>`）、是不是穿透的箭、停用几秒。`hurt_in` 留着，等于没有来处，照原版挡不住。

- 次序照 `hurtServer`：免疫、随难度变 → 抗火 → **挡** → 头盔 → 无敌时间 → 盔甲。
- 返回值从 `bool` 换成 `Hurt { hit, blocked }`：`hit` 是原版 `hurtServer` 的返回值，全挡住时是 false。原来用返回值决定击退、着火、箭的效果、狗帮主人的地方，用 `hit` 正好就是原版的分支；先搜出所有调用方逐个确认。
- 知道来处的调用方都要传：生物近战和箭、玩家近战和箭、爆炸、带位置的 `/damage`、荆棘。漏传的后果是挡不住，由「挡得住的伤害」逐种守着。

## D4 举着什么

举着的是哪件在 `Interact` 里，`hurt_by` 在 `Player` 上。每刻由 `Interact` 把"正举着、过了延迟的 `blocks_attacks`"抄到 `Player` 上（抄编号，不抄整个组件）；挡住以后要磨的耐久、要不要停用，记在 `Player` 的一个小队列里，`Interact` 同一刻取走，做磨耐久、放下、冷却。

同一刻挨两下时，第二下在取走之前到：磨坏、停用要当场让 `Player` 上那份失效，不能等 `Interact`。

延迟是用了多少刻：原版 `getUseDuration − useItemRemaining`。引擎的 `held_for` 是不是同一个数，先按「举够 5 刻才挡」写测试。

联机时对着别的东西按右键，客户端原来只发包、挥手，不知道服务端接着用了手里的东西。照 `Minecraft.startUseItem`：对着玩家的当成对着空处用；对着生物的，在自己这边拿副本和一个空世界把同一套规则跑一遍，只留下正用着什么和手的事件，别的等服务端。驯服了的除外：主人是谁没有发给客户端，猜不出它理不理，照旧只挥手。

## D5 箭

箭射中玩家现在只排进队里，箭当场没了。要改成：箭那一步先用 D3 同一个判断函数（纯函数，要的只有朝向、位置、举着什么），全挡住的把箭掉头留下，只排磨耐久；没全挡住的照旧。

## D6 声音

照 `hurtServer`：没在无敌时间里的一下，挡住时放 `block_sound`；活着就放受伤的声音，**挡住了也放**（26.3 的 `playHurtSound` 不看挡没挡）。无敌时间里又挡住的，伤害 0 不大于上一下，提前返回，什么都不放，但耐久在这之前已经磨了。

## D7 画法

- 物品模型用旗帜那次加的 `register_special_model` 和叠层贴图。有底色或图案时底图是 `entity/shield/shield_base`，否则 `shield_base_nopattern`。
- 不加模组接口：`ItemModel::look_using`（弓在用）按"正在用"在 `item/shield`、`item/shield_blocking` 两个只有摆法的模型里选，四边形照旧由 `register_special_model` 给，正是 `items/shield.json` 的 `using_item` 条件。
- 手臂（`poseBlockingArm`）、第一人称不是盾牌的横过来（`case BLOCK`）写在引擎里，照组件认：带了 `blocks_attacks` 的剑也一样，而且手臂要用走路摆动的角度算，模组的姿势钩子在挥手、潜行以后才调，来不及。用着东西的那只手第一人称不挥，游泳时手臂不划水，照原版。
- 别人的"正在用"已经同步（弓在用）。26.3 没有会举盾的生物，生物不做。

## D8 合成

`crafting_special_shielddecoration` 和旗帜复制一样写在物品行为的 `craft_special` 里，不读官方配方；配料和官方文件对得上由 `shields_jar.rs` 守着。

## 测试

- 场景测试在 `mods/vanilla_extra/tests/scenario/shields.rs`；冷却的在 `crates/game` 和 `crates/server`；读官方 jar 的叫 `shields_jar.rs`，归 CI。
- 每个数值先写原版的式子，再写期望的数。
- 端到端：第一、第三人称举起和放下各连拍 8 张；专用服务器两个客户端互相看；冷却的白色盖层在默认选项下看。
- 跑分：`bench_hooks` 的"挨打"一项（附魔那次加的），没有盾牌时改前改后。
