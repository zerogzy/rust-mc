# 审查记录

## 源码对照（任务 1.5、2.5）

只读子代理拿实现和 `reference/原版源码-26.3` 逐个方法对照，范围是 CI 快照 `c151df418`（两组一起看的）。

| # | 意见 | 处理 |
|---|---|---|
| 1 | 铁砧拿物品本来的名字比「改没改名」，药水没改名也算改了名、收经验（精妙背包的铁砧页一样） | 采纳：`components::unnamed`，测试 `unnamed_potion_keeps_its_own_name` |
| 2 | `/effect give` 给瞬时效果：原版秒数当刻数用、每刻作用一次，这里只作用一次 | 采纳，改了设计（D3）和规格：加到身上的照剩余刻数每刻作用，药水直接作用走 `Cmd::InstantEffect` |
| 3 | 改过最大堆叠数的一叠水瓶浇土，整叠变成一个玻璃瓶 | 采纳，测试 `a_stack_of_water_bottles_loses_one` |
| 4、8 | 药水被当成食物：盘子上能吃、工具箱的食物格收、老鼠吃 | 采纳：`vitals::is_food`，测试 `potions_are_not_food` |
| 5 | 创造模式搜索只看物品的名字，搜不到药水名 | 采纳，测试 `creative_screen_shows_every_potion` |
| 6 | 玻璃瓶从含水的方块装不了水 | 采纳，测试 `fill_from_a_waterlogged_block` |
| 7 | 引擎没有的原版效果在提示文字、颜色里看不到 | 记进 debt.md，早就缺的效果 |
| 9 | 兼容桥的水瓶还是 `minecraft:water_bottle` | 记进 debt.md，告诉兼容桥那条线 |
| 10 | 模组 jar 战利品表不认 `set_random_potion` | 采纳；`options` 写标签的记进 debt.md |
| 11 | 药箭该在战斗用品页最后 | 采纳，盔甲放完再放 |
| 12 | 等级 29 起移位溢出成负的，原版照样「加」负的血 | 采纳，去掉判断 |
| 13 | 命令里等级超出 0～255 时怎样回绕，没查实 | 不改：命令的参数本来就限在 0～255 |
| 14 | 存档里 `show_icon` 该总写，等级该是无符号字节 | 采纳 |
| 15 | 时长小于 -1 的不是无限的 | 采纳，单元测试 `scaled_durations` |
| 16、18 | 提示文字的时间不看刻速；`tooltip_display`、数据包改实体标签没有 | 记进 debt.md |
| 17 | 史莱姆该免疫渗浆 | 采纳，测试 `slimes_are_immune_to_oozing` |

规格写错的一处一起改了：「物品按内容起名字」原来写 `item_name` 优先，`PotionItem.getName` 不看它，只有玩家起的名字优先。

改了断言的测试（规格原来就和原版不一样，照原版改正，不是迁就实现）：`instant_effect_on_a_player`、`instant_effect_on_a_mob`、`effect_command_gives_an_instant_effect`、`instant_damage_two`、`instant_health_on_a_player`、`command_gives_instant_health`。原来的断言（当场加 4、不留在身上）改由 `Cmd::InstantEffect` 守，加到身上的另写 `stored_instant_effect_applies_every_tick`。`drawn_bows_show_on_others` 的模型名单加了四种药水物品，仍是逐个相等。

## 截图：原版 26.3 该显示什么（任务 3.1，看图之前写的）

依据 `items/potion.json` 等四个物品模型、`PotionContents`、`PotionItem`、`CreativeModeTabs`、`ItemInHandRenderer`、`Consumable`。

1. 物品栏里：药水是玻璃瓶加一层染色的药液（`potion_overlay` 染、`potion` 不染），喷溅型瓶口是拉环，滞留型瓶身和瓶口又不一样；药箭只有箭头（`tipped_arrow_head`）染色，箭杆不染。
2. 颜色：迅捷 `33EBFF` 浅蓝，治疗 `F82423` 红，水瓶 `385DC6` 蓝，夜视 `C2FF66` 黄绿。
3. 光标停在迅捷药水上：名字「迅捷药水」白字，下一行蓝字「速度 (03:00)」，空一行，紫字「当生效后：」，蓝字「+20% 速度」。神龟药水的缓慢一行是红字。水瓶是名字「水瓶」加一行灰字「无效果」。
4. 创造模式食物与饮品页末尾：46 种药水、46 种喷溅型、46 种滞留型，从水瓶开始；没有附魔光泽（26.3 的药水不发光）。
5. 第一人称手里：和别的平面物品一样斜拿着；按住右键时瓶子移到脸前、上下晃，没有碎屑粒子（喝的）；32 刻后手里变成玻璃瓶，右上角出现效果图标。
6. 第三人称：喝的时候手臂抬到嘴边（`ItemUseAnimation.DRINK`）；喝完身上冒迅捷颜色的粒子。
7. 专用服务器上另一个客户端看到的手里药水颜色相同。
