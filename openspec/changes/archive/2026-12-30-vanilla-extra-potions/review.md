# 审查记录

## 场景对照表

测试在 `crates/sim/tests/scenario/potion_contents.rs`（A）、`mods/vanilla_extra/tests/scenario/potions.rs`（B）、`crates/client/src/scenario_vanilla_extra.rs`（C）。「画出来的颜色」另看截图（任务 3.1）。

| 规格 / 需求 / 场景 | 测试 |
|---|---|
| potion-contents / 登记药水 / 登记后按 id 找得到（事件总线里的表） | A `registered_potion_is_in_the_bus` |
| potion-contents / 登记药水 / 登记后按 id 找得到（装好以后） | A `registered_potion_found_by_id` |
| potion-contents / 登记药水 / 同名登记两次启动失败 | A `registering_twice_fails` |
| potion-contents / 登记药水（需求正文：路径不合法时启动失败） | A `bad_path_fails` |
| potion-contents / 药水内容的写法 / 三种写法叠得到一起（省掉 `minecraft:` 的那种在 vanilla_extra） | A `short_and_full_forms_are_the_same` |
| potion-contents / 药水内容的写法（需求正文：四项都能写） | A `all_four_fields` |
| potion-contents / 药水内容的写法 / 没有这种药水 | A `unknown_potion_is_an_error` |
| potion-contents / 药水内容的写法 / 存档里认不出的药水 | A `unknown_potion_in_a_save_is_kept` |
| potion-contents / 药水的颜色 / 一种效果、几种效果按等级加权、自定颜色、水瓶（登记过的药水） | A `colours_of_registered_potions` |
| potion-contents / 药水的颜色 / 几种效果按等级加权 | A `colour_is_weighted_by_level` |
| potion-contents / 药水的颜色（需求正文：只算冒粒子的效果，一个都没有时是底色，写了 custom_color 就用它） | A `hidden_effects_do_not_colour` |
| potion-contents / 瞬时效果 / 当场作用、不留在身上 | A `instant_effect_on_a_player` |
| potion-contents / 瞬时效果 / 加到身上的每刻作用 | A `stored_instant_effect_applies_every_tick` |
| potion-contents / 瞬时效果 / 当场作用、不留在身上（给生物；反过来的僵尸在 vanilla_extra） | A `instant_effect_on_a_mob` |
| potion-contents / 瞬时效果 / 命令给瞬时效果（`minecraft:instant_health` 在 vanilla_extra） | A `effect_command_gives_an_instant_effect` |
| potion-contents / 战利品函数设药水 / 设成指定的（`/loot` 掷的表） | A `set_potion_in_a_command_table` |
| potion-contents / 战利品函数设药水 / 设成指定的（模组 jar 里的表） | A `set_potion_in_a_jar_table` |
| potion-contents / 战利品函数设药水 / 从标签里抽（这里 options 写成一串 id；写标签的在 vanilla_extra） | A `set_random_potion_from_options` |
| potion-contents / 战利品函数设药水（需求正文：没写 `options` 时从登记过的全部里抽） | A `set_random_potion_from_all` |
| potion-contents / 物品按内容起名字和摆放 / 名字的先后（`item.minecraft.potion.effect.swiftness` 在 vanilla_extra） | A `name_follows_contents_unless_renamed` |
| vanilla-extra-potions / 药水和物品 / 46 种药水 | B `forty_six_potions` |
| vanilla-extra-potions / 药水和物品（需求正文：四种物品，各最多叠几个；没装时查不到） | B `four_items` |
| vanilla-extra-potions / 药水和物品 / 创造模式物品栏（界面上的在 client 的 scenario_vanilla_extra） | B `creative_pages` |
| vanilla-extra-potions / 底层缺的效果 / 类别和颜色 | B `categories_and_colours` |
| vanilla-extra-potions / 底层缺的效果 / 瞬间伤害 | B `instant_damage_two` |
| potion-contents / 瞬时效果 / 当场作用、不留在身上（`minecraft:` 的那种） | B `instant_health_on_a_player` |
| potion-contents / 瞬时效果 / 亡灵反过来 | B `undead_are_inverted` |
| potion-contents / 瞬时效果 / 命令给瞬时效果 | B `command_gives_instant_health` |
| vanilla-extra-potions / 喝药水 / 喝下迅捷药水 | B `drink_swiftness` |
| vanilla-extra-potions / 喝药水 / 几种效果一起 | B `drink_turtle_master` |
| vanilla-extra-potions / 喝药水 / 治疗药水 | B `drink_strong_healing` |
| vanilla-extra-potions / 喝药水 / 中途松手 | B `let_go_halfway` |
| vanilla-extra-potions / 喝药水 / 创造模式 | B `drink_in_creative` |
| vanilla-extra-potions / 装水和倒水 / 从水里装 | B `fill_from_water` |
| vanilla-extra-potions / 装水和倒水 / 从水里装（需求正文；BottleItem 看的是流体，含水的方块也行） | B `fill_from_a_waterlogged_block` |
| vanilla-extra-potions / 底层缺的效果：史莱姆不吃渗浆（标签 `immune_to_oozing`），岩浆怪照吃 | B `slimes_are_immune_to_oozing` |
| vanilla-extra-potions / 装水和倒水 / 从炼药锅装 | B `fill_from_a_cauldron` |
| vanilla-extra-potions / 装水和倒水 / 倒进炼药锅 | B `empty_into_cauldrons` |
| vanilla-extra-potions / 装水和倒水 / 别的药水倒不进 | B `other_potions_stay_in_the_bottle` |
| vanilla-extra-potions / 水瓶浇土 / 变成泥巴（需求正文：砂土、缠根泥土，侧面也行） | B `water_turns_dirt_to_mud` |
| vanilla-extra-potions / 水瓶浇土（需求正文；一叠几个的只用掉一个，`ItemUtils.createFilledResult`） | B `a_stack_of_water_bottles_loses_one` |
| vanilla-extra-potions / 水瓶浇土 / 点底面、用别的药水 | B `bottom_face_or_other_potion_does_nothing` |
| vanilla-extra-potions / 名字、提示和颜色 / 名字 | B `names` |
| potion-contents / 物品按内容起名字和摆放 / 名字的先后 | B `renamed_potion_keeps_its_name` |
| vanilla-extra-potions / 名字、提示和颜色 / 提示文字 | B `tooltip_of_strong_swiftness` |
| vanilla-extra-potions / 名字、提示和颜色（需求正文：没有效果的、有害的、不长于 20 刻的、几种效果的） | B `other_tooltips` |
| vanilla-extra-potions / 名字、提示和颜色 / 时长折算 | B `scaled_durations` |
| vanilla-extra-potions / 名字、提示和颜色 / 画出来的颜色（截图看；这里只看登记的染色：`tintindex` 0 是药水的颜色，1 不染） | B `registered_tints` |
| potion-contents / 药水的颜色 / 一种效果、几种效果按等级加权、自定颜色、水瓶（`minecraft:` 的药水） | B `colours` |
| potion-contents / 药水内容的写法 / 三种写法叠得到一起 | B `three_forms_stack` |
| potion-contents / 药水内容的写法 / 没有这种药水 | B `unknown_potion` |
| potion-contents / 战利品函数设药水 / 设成指定的 | B `loot_sets_a_potion` |
| potion-contents / 战利品函数设药水 / 从标签里抽（标签写在数据包里，内容照 PotionTagsProvider，不读官方 jar） | B `loot_draws_from_a_tag` |
| vanilla-extra-potions / 药水和物品 / 创造模式物品栏 | C `creative_screen_shows_every_potion` |
| vanilla-extra-potions / 药水随存档和联机 / 存了再读 | C `saved_potions_come_back_the_same` |
| vanilla-extra-potions / 药水随存档和联机 / 联机（手里的；需求正文：地上的、颜色一样） | C `others_see_the_same_potion` |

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
| 9 | 兼容桥的水瓶还是 `minecraft:water_bottle` | 规划会话把它交给了本变更：桥带着组件走，水瓶按 `sim::item::WATER_BOTTLE` 的名字认，装着和不装原版扩展模组各一个测试 |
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

## 统一审查（任务 3.2，第 1 轮，范围 `1448915bd..a8fcc7212`）

功能审查、稳定性能审查各一个只读子代理。

| 意见 | 处理 |
|---|---|
| 稳定 1（必须改）：等级 29 起瞬间治疗溢出，人和生物负血还活着，救不回来 | 采纳：血最低是 0，到 0 就死；测试 `overflowing_heal` |
| 功能 1：加到身上的瞬间治疗原版量最低是 0（`applyEffectTick`），和当场作用的不一样 | 采纳：`HealOrHarm` 自己写 `apply_effect_tick`；同一个测试 |
| 功能 2：喝到一半换快捷栏格子、换手，接着喝另一种药水 | 采纳：换了就停；测试 `switching_potions_starts_over`。早就有，46 种药水同一个物品编号以后才看得出来 |
| 稳定 2：短写法统一成长的以后超过网络上限，整份组件发不出去 | 采纳：收的时候就不收；测试 `potions_too_long_to_send_are_refused`；同样的警告只写一次 |
| 稳定 3：配方每一格先做贵的水瓶判断 | 采纳：便宜的先问 |
| 稳定 4：精妙背包铁砧页每次输入都重算名字 | 采纳：换了东西才算 |
| 稳定 5：几万条高等级效果算颜色溢出 | 采纳：用 u64 |
| 稳定 6：测试模组的移位在等级 32 起崩 | 采纳 |
| 功能 3：配方书不认原版水瓶 | 记进 debt.md |
| 功能 4：没装原版扩展模组时玻璃瓶的行为也变了，提案写的是不变 | 改提案：这几处更像原版，留着 |
| 功能 5：另加引擎没有的效果的水瓶被当成水瓶 | 记进 debt.md |
| 功能 6：副手喝、物品栏满时装水没有测试 | 补 `drink_from_the_offhand`、`full_inventory_drops_the_water_bottle` |

## 截图：原版 26.3 该显示什么（任务 3.1，看图之前写的）

依据 `items/potion.json` 等四个物品模型、`PotionContents`、`PotionItem`、`CreativeModeTabs`、`ItemInHandRenderer`、`Consumable`。

1. 物品栏里：药水是玻璃瓶加一层染色的药液（`potion_overlay` 染、`potion` 不染），喷溅型瓶口是拉环，滞留型瓶身和瓶口又不一样；药箭只有箭头（`tipped_arrow_head`）染色，箭杆不染。
2. 颜色：迅捷 `33EBFF` 浅蓝，治疗 `F82423` 红，水瓶 `385DC6` 蓝，夜视 `C2FF66` 黄绿。
3. 光标停在迅捷药水上：名字「迅捷药水」白字，下一行蓝字「速度 (03:00)」，空一行，紫字「当生效后：」，蓝字「+20% 速度」。神龟药水的缓慢一行是红字。水瓶是名字「水瓶」加一行灰字「无效果」。
4. 创造模式食物与饮品页末尾：46 种药水、46 种喷溅型、46 种滞留型，从水瓶开始；没有附魔光泽（26.3 的药水不发光）。
5. 第一人称手里：和别的平面物品一样斜拿着；按住右键时瓶子移到脸前、上下晃，没有碎屑粒子（喝的）；32 刻后手里变成玻璃瓶，右上角出现效果图标。
6. 第三人称：喝的时候手臂不动，就是平常拿着东西的样子（`HumanoidModel.ArmPose` 没有吃喝；看图之前写成了会抬手，看图后查源码改正）；喝完身上冒迅捷颜色的粒子（本变更还不冒，见 debt.md）。
7. 专用服务器上另一个客户端看到的手里药水颜色相同。

看图结果（客户端是 CI 编的 `090ad8629`，第 7 条是 `932fb6e4b`；`--offscreen --preset 上次`）：

- 1、2、3、4：物品栏 1 张、提示 7 张、创造模式 6 页，都对上。第一次拍时瓶身是绿的、百分号多一个，改好以后重拍的。
- 5：连拍 12 帧，都对上。6：16 帧，除了没冒粒子都对上。
- 7：专用服务器加两个客户端，一个从侧面看另一个，12 帧：红的喷溅型、浅蓝的迅捷、喝完变成空瓶、黄绿的滞留型，颜色和自己看到的一样；喝的那边有迅捷图标，换手后滞留型到了副手。第一次拍时服务器跟不上，喝药水没喝完就松了手：同时起新旧两个程序比过，每刻都是 0.5～0.7 毫秒，是别的编译占满了 CPU。

## 统一审查第 2 轮（`a8fcc7212` 到快照 `cbaebd2d1`，功能和稳定各一个只读子代理）

| # | 意见 | 处理 |
|---|---|---|
| 1 | 换手时服务端停下，联机客户端预测的手不停；两只手一样时认不出来，空演到喝完（弓更糟） | 采纳。先改在影子里，下一刻被预测的手盖回来，等于没改；改成 `Predictor::sending` 停。测试 `换手时预测的手也停下` |
| 2 | `switching_potions_starts_over` 用两种不同的药水，换格子、换手、比组件三处去掉任何一处都不失败 | 采纳。加两瓶一样的，和同一格里换成另一种的 |
| 3 | 桥的方块掉落、捡起、扔出事件不带组件 | 记进 debt.md：事件的格式在改线程的那条线手里，引擎原来的掉落不受影响 |
| 4 | 原材料页的次序和原版不一样，末影珍珠和河豚排在前面 | 采纳。照 `CreativeModeTabs`，测试比次序 |
| 5 | 精妙背包的 `.replace("%d", …)` 多余了，名字里带 `%d` 的背包会被改 | 采纳，去掉 |
| 6 | 太长的补丁先占了编号再拒绝 | 采纳。`try_load` 量过长短再编号 |
| 7 | `Native.held` 的说明还是三个数 | 采纳 |

## 统一审查第 3 轮（第 2 轮的修改和合 main，`b3d20f800..4910f019b`，一个只读子代理）

| # | 意见 | 处理 |
|---|---|---|
| 1 | 手里的药水原地换成另一种时停下重喝；原版 `updatingUsingItem` 只比 `isSameItem`，接着喝，喝下的是现在这瓶。联机换手还会多喝一个来回 | 采纳。去掉比组件，测试改成照原版 |
| 2 | 去掉 `Controller` 里那次 `sending` 调用，没有测试会失败 | 采纳。测试改走 `Controller::remote_menus` |
| 3 | 模组当场要发消息时绕过了 `sending` | 采纳。`sending` 挪进大家都走的 `camera::send_actions` |
| 4 | 换手不放下望远镜 | 采纳。`stop_eating` 一起停，测试 `swapping_hands_lowers_the_binocular` |
| 5～9 | 溢出的治疗怎么死、生物那一支没测试、桥里的名字、地狱疣在自然方块页 | 记进 debt.md |

## 全量测试

`da8b71e27`（合了 main `db1f098f5`）：CI 52675271572 的 release、test 都过，6745 条；本机那一半 209 条全过。

之前在 `16215b4d3` 上 `scenario_beside::地图连着传送` 失败过一次，是测试的断言分不清列没到过和到过又卸了，`4bccb2670` 改了测试。放慢光照各跑 4 遍：旧断言 2 遍失败，新断言都过。
