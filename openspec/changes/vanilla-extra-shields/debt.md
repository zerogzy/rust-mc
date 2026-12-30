# 留下的

- 冷却的白色盖层画在 `Gui::item` 里，所以成就提示、切石机的选项、模式切换、配方虚影上也有；原版这些地方不画。耐久条同样多画了。只有正好那种物品在冷却时看得见。
- 拖着分的那一叠不画耐久条和盖层，原版画。
- 组件 `use_cooldown.seconds` 用了以后不开始冷却（原版 `ItemStack.applyAfterUseComponentSideEffects`；末影珍珠 1 秒、紫颂果 1 秒）。

源码对照查出来的，引擎里本来就缺、不只是盾牌的（前四条 12-30 在留言板上请「零碎小修」接）：

- 工作台里两件同样的旧工具合成一件，附魔、图案、底色还留着；原版是新的一件，只留诅咒（`RepairItemRecipe`）。
- 发射器不给面前的人穿盔甲、拿盾牌，直接吐出来（`EquipmentDispenseItemBehavior`）。
- 换成同一种、组件不一样的物品，手不落下再抬起（`shouldInstantlyReplaceVisibleItem`）。
- 架子上的物品不用 `on_shelf` 的摆法。
- 附了魔的物品没有光泽。
- 界面里 `gui_light` 是 `front` 的物品整个一样亮；原版的盾牌侧边暗一些。
- 别的玩家抬头低头一刻一跳，举盾的手臂跟着跳（`LivingEntityRenderer` 在两刻之间插值）。
- 桶、鸡蛋这些写死的物品带上 `blocks_attacks` 会先举起来；原版它们有自己的 `use`，不看这个组件。
- 放下盾牌不惊动幽匿感测体（`ITEM_INTERACT_FINISH`）：引擎里没有这一类震动。
- 物品栏里的小人打开界面时已经松手，看不到举着的样子：原版开着界面时按键不处理，一直举着。
