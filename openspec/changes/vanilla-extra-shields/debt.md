# 留下的

- 冷却的白色盖层画在 `Gui::item` 里，所以成就提示、切石机的选项、模式切换、配方虚影上也有；原版这些地方不画。耐久条同样多画了。只有正好那种物品在冷却时看得见。
- 拖着分的那一叠不画耐久条和盖层，原版画。
- 组件 `use_cooldown.seconds` 用了以后不开始冷却（原版 `ItemStack.applyAfterUseComponentSideEffects`；末影珍珠 1 秒、紫颂果 1 秒）。
