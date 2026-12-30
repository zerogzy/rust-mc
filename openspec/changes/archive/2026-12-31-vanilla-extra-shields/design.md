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

`Player::hurt_by(view, Hit)`：`Hit` 带种类、伤害、来处（`Option<DVec3>`，照 `getSourcePosition`）、是不是穿透的箭、是不是活物近身打的和它能停用几秒。`hurt_in` 留着，等于没有来处，照原版挡不住。

- 次序照 NeoForge 26.3 的 `hurtServer`：免疫、随难度变 → 抗火 → 受伤前事件 → **挡** → 头盔 → 无敌时间 → 盔甲。受伤前事件原来在头盔后面，取消了头盔也磨了，一起挪到前面。
- 返回 `Hurt { hit, blocked }`：`hit` 是原版 `hurtServer` 的返回值，全挡住时是 false；`hurt_in` 只返回 `hit`。原来用返回值决定击退、着火、箭的效果、狗帮主人的地方，用 `hit` 正好就是原版的分支。
- 全挡住的一下：`actuallyHurt` 照走，伤害 0，不磨盔甲（`doHurtEquipment` 只看大于 0 的），无敌时间照样开始；不发受伤的动画（`onBlocked` 和 `broadcastDamageEvent` 二选一）。

`hurt_in`、`hurt` 的调用方（测试除外）和它们的来处：

| 调用方 | 原版的来处 | 怎么办 |
| --- | --- | --- |
| `game/tick.rs` 生物近身打（`out.hits`） | 打人的那只，近身，看它手里的武器 | `hurt_by` |
| `game/tick.rs` 生物的箭（`out.shot`）、`rivals.rs` 玩家的箭 | 箭碰到人的地方 | `hurt_by` |
| `rivals.rs` 玩家近战、横扫 | 打人的玩家，近身，看主手 | `hurt_by` |
| `rivals.rs` 模组的枪 | 出手的人；子弹不是近身 | `hurt_by`，不停用 |
| `aftermath.rs` 荆棘这类附魔的伤害 | 附魔的主人，近身 | `hurt_by`，不停用（记 `debt.md`） |
| `show.rs` 爆炸、通用机械的定向爆炸 | 炸的中心；没有实体弄炸的（模组的 `explode`）没有 | `hurt_by`，事件里带上有没有实体；推力照旧，挡住也推 |
| `show.rs` 烟花 | 烟花火箭 | `hurt_by`，事件里带上位置 |
| `commands/cmd/damage.rs` | `at` 或 `by` 的位置，没写是没有 | `hurt_by` |
| `rivals.rs` 药水、`show.rs` 铁砧和落石、闪电、`vitals.rs` 里环境的伤害 | 有没有都一样，在 `bypasses_shield` 里 | 不动 |
| `bus.rs` 模组命令、`show.rs` 的 `Harm`、铁丝网、电线、粉碎机、方块的伤害、`/kill` | 没有 | 不动 |

## D4 举着什么

举着哪只手、举了几刻已经在 `Player` 上（`holding`、`held_for`，每刻由 `Interact` 抄来），`held_for` 就是 `getUseDuration − useItemRemaining`。那件物品用附魔那次加的 `Worn`：它本来就有主手、副手的一份，盔甲挨打掉的耐久也是先掉在它上面、同一刻再写回物品栏。盾牌照这个做，加上两只手。

- 掉的耐久记着是哪种东西的，写回去时那一格已经换了别的就算了。
- 磨坏、停用当场把 `holding` 清成 0，同一刻第二下就挡不住。
- 磨坏的那一下没有格挡的声音，只有坏掉的声音（原版那时手里已经是空的）。
- `Interact` 每刻看到用了至少一刻、`holding` 却空了，就放下。换格、两只手对调也当场清 `holding`，后面挨的打挡不住。
- 停用就是给它加冷却。联机的客户端收到 `cooldown` 包，看到举着的东西在冷却也放下，不另加包。

联机时对着别的东西按右键，客户端原来只发包、挥手，不知道服务端接着用了手里的东西。照 `Minecraft.startUseItem`：对着玩家的当成对着空处用；对着生物的，在自己这边拿副本和一个空世界把同一套规则跑一遍，只留下正用着什么和手的事件，别的等服务端。驯服了的除外：主人是谁没有发给客户端，猜不出它理不理，照旧只挥手。

## D5 箭

箭那一步算好两份：打中了怎样，弹开怎样（对生物本来就有的那段）。打中玩家的跟着伤害一起排队，结算出来没打伤的，把弹开的那支放回世界；打伤了才放箭的声音。这样同一刻两支箭、第一支磨坏了盾牌，第二支照样扎进去。照原版，不只是挡住的，无敌时间里没打伤的也弹开；原来是箭没了。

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
