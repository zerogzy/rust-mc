# 审查记录

## 截图：原版 26.3 该显示什么（任务 4.2，看图之前写的）

依据 `BrewingStandScreen`、`BrewingStandMenu`、`BrewingStandBlock`、`blockstates/brewing_stand.json`、`nether_wart_stage*`。坐标是界面贴图（176×166）里的。

1. 方块：中间一根烈焰棒，底下三块石板；空着三条臂上没有瓶子，放了几格就在那几条臂上出现几个瓶子（一共 4 种数目），拿走就没了。瓶子不分药水颜色。烈焰棒周围偶尔冒一点烟。
2. 界面空着：标题「酿造台」在正中间；三个瓶子格 (56,51)、(79,58)、(102,51) 里有瓶子的灰图标，燃料格 (17,17) 有烈焰粉的灰图标，材料格 (79,17) 没有图标；燃料条、箭头、气泡都不画。
3. 在酿：燃料条在 (60,44)，用掉一次后是 18 像素（20 次里剩 19 次，进一取整）；箭头在 (97,16) 从上往下长，400 刻长满 28 像素；气泡在 (63,14)，从下往上冒，每 2 刻换一种高度，7 种循环（29、24、20、16、11、6、0），连拍 8 帧高度要有变化。放了东西的格子没有灰图标。
4. 酿好：响一声，三瓶一起换成新的药水，箭头和气泡没了，燃料条留着，材料少一个。
5. 地狱疣：四个年龄三种样子（1 和 2 一样），越长越高，深红色；种在灵魂沙上，沙面比整格低一点（2 像素）。
6. 夜里：酿造台自己发 1 级光，几乎看不出来；界面和白天一样。
7. 专用服务器上两个人同时看一个酿造台：两边的瓶子、燃料条、箭头、气泡都在动；一个人放进去的东西另一个人看得见；方块上的瓶子也一样。

### 看图的结果

CI 编的 `9978e8fc7`，光影照「上次」那份预设。单人默认走法三组 27 张，专用服务器加两个客户端 21 张，全都看过。

| 点 | 图 | 结果 |
| --- | --- | --- |
| 1 | `brew_look` 8 张：四个酿造台放 0、1、2、3 瓶，远看、近看、连拍 4 帧、夜里、拿走一瓶 | 对。烟在动，瓶子数目对得上，拿走一瓶少一瓶 |
| 2 | `brew_screen` 第 1 张 | 对。四个灰图标，材料格没有，燃料条、箭头、气泡都没画 |
| 3 | `brew_screen` 第 2 到 11 张，连拍 8 帧（粗制的药水加金胡萝卜） | 对。箭头从上往下长，气泡高度每帧都在换，燃料条是满的 |
| 4 | `brew_screen` 第 12 到 15 张 | 对。三瓶一起从蓝变成夜视的绿，金胡萝卜 2 变 1，箭头和气泡没了，燃料条留着。声音截图听不到 |
| 5 | `brew_wart` 3 张：远看、近看、夜里 | 对。四段三种高矮，深红色，长在灵魂沙上 |
| 6 | `brew_look`、`brew_wart` 的夜里 | 对。界面夜里没有另拍，它不看光照 |
| 7 | 两个客户端各连拍 8 帧，加酿好的一张 | 对。东西是服务器控制台放进去的，两边都看见，燃料条、箭头、气泡都在动，酿好时材料一起没了 |

第一遍 `brew_screen` 没低头看酿造台，界面没打开，改了视角重拍的。

## 源码对照（任务 2.4）

一个只读子代理拿 `BrewingStandBlockEntity`、`BrewingStandMenu`、`BrewingStandBlock`、`NetherWartBlock` 等逐个方法对过。每刻的次序、配方、菜单点击、界面的数字都和原版一样。

| 意见 | 处理 |
| --- | --- |
| 1. 合成器对着酿造台，产出扔在地上 | 采纳：`1c1ce862c` |
| 2. 灵魂沙不闷人、不挡水 | 采纳：`804ef9f74` |
| 3. `/loot insert` 不看格子收不收 | 所有模组方块实体都这样，记进 `debt.md` |
| 4. `/data` 看不到 `Fuel`、`BrewTime` | main 上旗帜加了 `BlockEntityType::nbt`，合进来以后用它做了；测试 `data_command_reads_and_writes_the_brewing` |
| 5. 进度 `brewed_potion` 的 `potion` 读法不对 | 采纳：`6037dda6e`，写测试的子代理又找出不认识的编号不报错，一起改了 |
| 6. 声音不在方块中间；认不全的配方会配错 | 采纳：`a27ce3df7` |
| 7. 其余小处 | 记进 `debt.md` |

第一轮 CI（`1b36fe21b`）四条没过：海龟壳下水晚一刻知道，是实现错，改了；两个人看同一个酿造台的测试没走真实的右键，是测试错；「没有界面的工作方块」里的酿造台现在有界面，规格和测试一起改；时运加地狱疣引擎还没有，规格里去掉这一句，记进 `debt.md`。

## 场景对照

`brewing`、`nether_wart`、`official_recipe_folders`、`workstations` 在 `mods/vanilla_extra/tests/scenario/`，`container_rules` 在 `crates/sim`、`crates/game` 的 `tests/scenario/`，client 的在 `crates/client/src/scenario_mod_menus.rs`、`scenario_vanilla_extra.rs`。

| 场景 | 测试 |
| --- | --- |
| 五格的方块实体 | `own_menu_block_entity_has_exactly_five_slots`、client `own_menu_block_entity_survives_saving` |
| 格子太多 | `own_menu_slot_count_is_checked` |
| 只收一种药水 | `a_slot_can_accept_only_one_potion`、`a_refused_potion_is_not_swapped_in` |
| 每种拿法都调 | `every_way_of_taking_calls_on_take_once`、`collecting_calls_on_take_for_each_slot`、`swapping_with_a_hotbar_slot_calls_on_take`、`an_item_that_grabs_from_the_slot_calls_on_take` |
| 漏斗抽走不算 | `hoppers_do_not_call_on_take` |
| 放了东西就没有图标 | client `jar_empty_slot_icon_goes_away` |
| 整个目录都读到、没有官方 jar | `jar_the_whole_folder_is_loaded`、`jar_a_folder_nobody_asked_for_is_not_loaded`、`without_the_jar_it_starts_with_a_warning`、`without_the_jar_the_stand_brews_nothing` |
| 从水瓶到夜视、只换对得上的 | `water_to_night_vision`、`only_matching_bottles_change` |
| 半路换材料、半路放瓶子 | `changing_the_ingredient_starts_over`、`adding_more_of_the_same_ingredient_keeps_going`、`a_bottle_added_late_is_brewed_too` |
| 没有燃料、龙息剩下瓶子、配方照官方 | `nothing_happens_without_fuel`、`dragon_breath_leaves_its_bottle`、`jar_every_official_recipe_brews` |
| 各放各的、烈焰粉先当燃料、一组玻璃瓶、拿走药水算进度 | `each_slot_takes_its_own_things`、`blaze_powder_goes_to_fuel_first`、`a_stack_of_glass_bottles_fills_three_slots`、`jar_taking_a_potion_counts` |
| 酿到一半、两个人同时看 | client `jar_brewing_stand_screen`、`two_players_watch_the_same_stand` |
| 瓶子看得见、比较器、挖掉 | `bottles_show_in_the_block_state`、`comparator_reads_how_full_it_is`、`jar_breaking_it_drops_everything` |
| 全自动、材料抽不走 | `hoppers_run_the_stand`、`hoppers_pull_only_glass_bottles_from_the_ingredient_slot` |
| 合成器对着酿造台 | `a_crafter_fills_the_fuel_slot`、`a_crafter_throws_out_what_does_not_fit` |
| 酿到一半存档 | client `half_done_brewing_survives_saving` |
| 用命令看和改 | `data_command_reads_and_writes_the_brewing` |
| 种下去、灵魂沙上种地狱疣 | `grows_only_on_soul_sand` |
| 长大、收获 | `grows_one_stage_in_ten_random_ticks_in_the_dark`、`stops_at_the_third_stage`、`jar_harvest` |
| 每种材料都拿得到物品、合成材料 | `jar_every_ingredient_is_an_item`、`jar_ingredients_are_craftable` |
| 埋在灵魂沙里 | `buried_in_soul_sand`、`water_above_soul_sand_makes_a_source`、`soul_sand_block` |
| 戴着海龟壳下水 | `turtle_helmet_ashore`、`turtle_helmet_under_water` |
| 工作方块右键（改过的规格） | `right_click_without_a_screen`、`right_click_opens_the_brewing_stand` |

酿好的那一声只测到事件 1035 送到两个客户端，`fx.rs` 放哪个声音没有测试，是对着 `LevelEventHandler` 看的。

第二轮 CI（`a27ce3df7`）：`vanilla_extra` 的场景测试大片失败，原因是一个：有的测试先查物品、后装模组，那个进程的注册表就定在没有模组的样子。三个文件改用同一个先装模组的 `stack`、`state`。别的程序都过了。

## 跑分（任务 4.3）

2026-12-30 19:27 到 19:32，两边都是 CI 编的：改前 main `10adf0008`，改后 `9978e8fc7`。`bench_hooks` 钉大核，占着两个编译位子和 `e2e.lock`，新旧交替 5 轮取中位数。

| 场景 | 改前 | 改后 | 差 |
| --- | --- | --- | --- |
| `none` 挖一格 | 0.87 微秒 | 0.86 微秒 | −1.6% |
| `none` 爆炸 | 46.05 | 46.72 | +1.5% |
| `none` 刷怪 | 16.77 | 17.07 | +1.8% |
| `none` 随机刻 | 125.97 | 127.05 | +0.9% |
| `ten` 挖一格 | 1.09 | 1.06 | −2.5% |
| `ten` 爆炸 | 45.99 | 46.88 | +1.9% |
| `ten` 刷怪 | 16.93 | 17.44 | +3.0% |
| `ten` 随机刻 | 126.94 | 127.54 | +0.5% |
| `crowd` 气候带、群系 | 722、928 | 725、914 | +0.3%、−1.5% |
| `monsters` 一刻 | 68.2 | 68.9 | +1.0% |

都在 4% 以内，算代码布局的波动。

200 个酿造台，整个世界一刻的时间（跑 3 次，中位数）：空着 26.6 微秒，在酿 33.4 微秒，材料和瓶子对不上（每刻把火药的 45 条配方都看一遍，最坏的情况）69.5 微秒。最慢的一刻不到 0.5 毫秒。不含联机同步。

## 统一审查第 1 轮（`ebed3bb67..a27ce3df7`，加跑分的改动）

功能、稳定性能各一个只读子代理。都没有非改不可的，可改可不改的：

| 意见 | 处理 |
| --- | --- |
| 1. 地形带来的酿造台没有方块实体，打开之前漏斗、合成器放不进东西 | 采纳：`handler_insert`、`handler_insert_at` 先建上，对所有模组方块有效；测试 `a_stand_from_the_terrain_takes_items_at_once` |
| 2. 每条配方都重查一遍瓶子里的药水 | 采纳：一个瓶子查一次；跑分加一种「对不上」 |
| 3. 自己处理右键的物品（饭袋）从格子里拿东西不调 `on_take`（两个审查都提了） | 采纳：照 `Slot.safeTake`；测试 `an_item_that_grabs_from_the_slot_calls_on_take` |
| 4. 燃料数写坏时界面上的乘法会溢出 | 采纳：用 `u64` 算 |
| 5. design.md D2 写的 `bits`、`brewing_fuel` 代码里没有 | 采纳：改文字 |
| 6. 酿好的声音没有测试 | 写在上面，不加 |

## 统一审查第 2 轮（`a27ce3df7..c2852625e`，含合进来的 main）

还是那两个子代理。稳定性能没有意见；功能没有非改不可的，三条可改可不改：

| 意见 | 处理 |
| --- | --- |
| 1. `/data` 写负数时夹成 0，原版照样存 | 采纳：去掉夹的那一步，测试加一句 |
| 2. 场景对照里「没有官方 jar」列错了测试 | 采纳 |
| 3. 场景对照漏了「用命令看和改」和自己处理右键的那个测试 | 采纳 |

## 统一审查第 3 轮（`9978e8fc7`，只看第 2 轮改的那一处）

功能审查没有意见，审查通过。

## 全量测试

`d1c0ed951` 上两半都过：CI 的 `release`、`test`（运行 52735867089），本机那一半 38 个程序 209 条，没有失败。之后只合进 main 的起名和耐久修正（没有冲突），由 CI 再跑一遍。
