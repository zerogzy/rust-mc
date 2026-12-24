# 审查记录

冲刺里不派审查子代理（`docs/冲刺.md` 例外 2），这里记准备时的核对、收尾时的场景对照表和自查。

## 1.6 design.md「Context」和合进来以后的代码

对着 `b6a5338`（合了 origin/main 5678848 和 `change/mod-client-ui` c43c0ee）看：

- `kind.rs`：`Kind` 是 `#[repr(u8)]` 枚举 23 项，`SPECS: [Spec; 23]` 按 `as usize` 取，`is_last` 穷举 —— 对得上。
- `mob/mod.rs`：`spawn_egg`（487 行）、`loot_table`（782 行，穷举 `match`）、`group`（1407 行）、`count_alive`（1482 行，`kind::ALL.len()` 和 `as usize`）—— 对得上。
- `brain.rs`：`think` 受惊逃取 `spec.panic.max(1.2)`（108 行）、`mate` 走向配偶 `self.go(.., 1.0, ..)`（391 行）—— 对得上。
- `touch.rs`：`interact` 开头按名字 `strip_suffix("_spawn_egg") == Some(spec.name)` 判断蛋点在同类身上 —— 对得上。
- `client/src/mobs.rs`：`look`（489 行）、`animate`（554 行）两个穷举 `match` —— 对得上。
- 另外找到 design 没列的：`crates/sim/src/hooks/mod.rs` 的 `World::count`（`k as usize`）、`crates/client/src/main.rs` 的坐骑试玩视图（`k as u8`）。都是机械替换，不改要求，第 2 组一起改了。

## 1.7 扩展槽

main 上还没有；`change/mod-client-ui` 分支上有（c43c0ee：`Registrar::ext`、`crates/sim/src/hooks/ext.rs`、`crates/modapi/src/client.rs`）。已经 `git merge change/mod-client-ui`（b6a5338）。所以 14.4 起要等 `mod-client-ui` 合回 main。

## 2.1 要改的地方

- 穷举 `match`：`crates/sim/src/mob/kind.rs` `is_last`（删掉，换成 `ALL[i].index() == i` 的编译期断言）；`crates/sim/src/mob/mod.rs:804` `loot_table`；`crates/client/src/mobs.rs:494` `look`、`:573` `animate`（加通配分支）。
- `as usize` / `as u8`：`crates/sim/src/mob/kind.rs` `spec()`；`crates/sim/src/mob/mod.rs:1486` `count_alive`；`crates/sim/src/hooks/mod.rs:626` `World::count`；`mods/incontrol/src/rules.rs:714`（测试）；`crates/client/src/main.rs:1065`（`k as u8`）。
- `use Kind::*`：`crates/sim/src/mob/kind.rs:34`、`crates/sim/src/food/kc.rs:1235`（换成 `names::*`）。`crates/sim/src/level.rs:94`、`crates/world/src/flora.rs:166` 的 `use Kind::*` 是别的 `Kind`，不动。
- `kind::ALL.len()` 当计数表长度：`crates/sim/src/mob/mod.rs:1484`、`mods/incontrol/src/rules.rs:713`（换成 `Kind::count()`）。
- `kind::ALL` 其余用处（`client/src/main.rs:983`、`:1064`，`client/src/mobs.rs:829` `every_look_exists`，`sim/src/mob/tests.rs:45`、`:166` 的 `% 23`）：含义就是"原有 23 种"，不改。
- 编译输出：改完没有新增 `unreachable pattern`、`unused variable`；新增的只有 `constant in pattern … should have an upper case name`（说明裸名字解析成了常量、不是绑定），在 `kind.rs` 和 `kc.rs::mill_speed` 上 `allow` 掉。

## 11.1 寒冷带的地表

在真实地图上实测（`earth::Earth::cells`，scale 5，以出生点为中心 1024×1024 格、每 64 格取一点，只看柯本 ET/EF 的干地；临时探测程序 `crates/earth/examples/rmc_test_cold_probe.rs`，测完删掉没提交）：

| 地点 | 寒冷带干地点数 | 地表 |
|---|---|---|
| 阿拉斯加北坡（70.2, −150.5） | 235 | 草 231、砾石 3、沙 1 |
| 斯瓦尔巴（78.2, 15.6） | 246 | 草 124、砾石 107、雪块 15 |
| 芬马克（70.0, 25.5） | 2 | 草 2（这一片主要是 Dfc，不在寒冷带） |

取的前 20 点（北坡）：(−480,66,−480)、(−416,66,−480)、(−352,66,−480)、(−288,66,−480)、(96,66,−480)、(160,66,−480)、(224,67,−480)、(288,66,−480)、(352,66,−480)、(416,66,−480)、(480,66,−480)、(−480,66,−416)、(−416,66,−416)、(−352,66,−416)、(−288,66,−416)、(96,67,−416)、(160,67,−416)、(224,67,−416)、(288,67,−416) 是草，(32,66,−480) 是砾石。苔原的覆盖多是湿地 90、苔藓 100、灌木 20，`earth::surface` 都落到草；只有覆盖是冰雪 70 或没数据才铺雪块。世界生成不铺雪层（`terrain_gen.rs` 没有 `snow`），`roof` 下面那一格就是地表方块。

结论：寒冷带有大片草方块，企鹅刷得出来，第 11 组往下做。

## 14.1 场景对照表

砍掉的第 13 组的两条需求（`entity-types`「给生物起名」4 个场景、`waddles`「按名字换贴图」5 个场景）已在 8bf28d9 从规格里拿掉，所以下表是 46、26、40 个，不是 50、26、45。读 jar 的测试（`jar_` 开头）找不到 jar 时 panic，不会悄悄跳过。

来源：worktree rust-mc-wt/entities 的 openspec/changes/mod-entities/specs/。对照方式：测试函数上方的 `// <能力> / <需求> / <场景>` 注释，逐条核对函数带 #[test]。

### entity-types

| 需求 | 场景 | 测试（文件::函数） |
|---|---|---|
| 不注册实体类型时原有生物不变 | 原有 23 种的编号和数值 | `crates/sim/tests/scenario_entity_types_builtin.rs::builtin_ids_and_values` |
| 不注册实体类型时原有生物不变 | 按短名查原有的种类 | `crates/sim/tests/scenario_entity_types_builtin.rs::builtin_lookup_by_short_name` |
| 不注册实体类型时原有生物不变 | 自然生成的名单不变 | `crates/sim/tests/scenario_entity_types_builtin.rs::builtin_cold_spawn_list` |
| 不注册实体类型时原有生物不变 | 生物计数的长度 | `crates/sim/tests/scenario_entity_types_builtin.rs::builtin_census_length` |
| 注册实体类型 | 注册后按全名查得到 | `crates/sim/tests/scenario_entity_types.rs::registered_type_found_by_full_name` |
| 注册实体类型 | 编号接在原有的后面 | `crates/sim/tests/scenario_entity_types.rs::ids_follow_builtin` |
| 注册实体类型 | 不写尺寸取默认值 | `crates/sim/tests/scenario_entity_types.rs::default_size_when_not_sized` |
| 注册实体类型 | 同名注册两次 | `crates/sim/tests/scenario_entity_types.rs::duplicate_name_fails` |
| 注册实体类型 | 路径不合法 | `crates/sim/tests/scenario_entity_types.rs::bad_path_fails` |
| 默认属性 | 生成出来的血量和速度 | `crates/sim/tests/scenario_entity_types.rs::spawned_health_and_speed` |
| 默认属性 | 不改时是默认值 | `crates/sim/tests/scenario_entity_types.rs::default_attributes` |
| 默认属性 | 没登记属性 | `crates/sim/tests/scenario_entity_types.rs::missing_attributes_fails` |
| 默认属性 | 属性登记两次 | `crates/sim/tests/scenario_entity_types.rs::attributes_twice_fails` |
| 实体类里的 Goal | 受惊按登记的速度逃 | `crates/sim/tests/scenario_entity_goals.rs::panic_speed` |
| 实体类里的 Goal | 带条件的逃跑优先 | `crates/sim/tests/scenario_entity_goals.rs::panic_conditional_first` |
| 实体类里的 Goal | 跟着拿食物的玩家 | `crates/sim/tests/scenario_entity_goals.rs::tempt_follows_food` |
| 实体类里的 Goal | 手里不是那种物品就不跟 | `crates/sim/tests/scenario_entity_goals.rs::tempt_ignores_other_item` |
| 实体类里的 Goal | 幼体跟成体 | `crates/sim/tests/scenario_entity_goals.rs::baby_follows_parent` |
| 实体类里的 Goal | 走向配偶的速度 | `crates/sim/tests/scenario_entity_goals.rs::mate_speed` |
| 实体类里的 Goal | 换算不了的写警告 | `crates/sim/tests/scenario_entity_goals.rs::unknown_goal_warns` |
| 动物的喂食和繁殖 | 喂食进入求偶 | `crates/sim/tests/scenario_entity_goals.rs::feed_enters_love` |
| 动物的喂食和繁殖 | 不是食物 | `crates/sim/tests/scenario_entity_goals.rs::feed_not_food` |
| 动物的喂食和繁殖 | 繁殖出幼体 | `crates/sim/tests/scenario_entity_goals.rs::breed_makes_baby` |
| 动物的喂食和繁殖 | 喂幼体长得快 | `crates/sim/tests/scenario_entity_goals.rs::feed_baby_grows` |
| 动物的喂食和繁殖 | 幼体的碰撞箱 | `crates/sim/tests/scenario_entity_goals.rs::baby_hitbox` |
| 刷怪蛋和物品页 | 用蛋放一只 | `crates/client/src/scenario_entity_types.rs::用蛋放一只` |
| 刷怪蛋和物品页 | 生成事件带着类型，能取消 | `crates/client/src/scenario_entity_types.rs::生成事件带着类型能取消` |
| 刷怪蛋和物品页 | 蛋点在同类身上 | `crates/client/src/scenario_entity_types.rs::蛋点在同类身上` |
| 刷怪蛋和物品页 | 蛋点在别的种类身上 | `crates/client/src/scenario_entity_types.rs::蛋点在别的种类身上` |
| 刷怪蛋和物品页 | 在刷怪蛋物品页里 | `crates/client/src/scenario_entity_types.rs::在刷怪蛋物品页里` |
| 刷怪蛋和物品页 | 别的页名 | `crates/client/src/scenario_entity_types.rs::别的页名` |
| 存档里的名字 | 存全名、读得回 | `crates/client/src/scenario_entity_types.rs::存全名读得回` |
| 存档里的名字 | 原有的照旧写短名 | `crates/client/src/scenario_entity_types.rs::原有的照旧写短名` |
| 存档里的名字 | 模组卸掉以后 | `crates/client/src/scenario_entity_types.rs::模组卸掉以后` |
| 掉落 | 不掉落 | `crates/sim/tests/scenario_entity_goals.rs::no_loot` |
| 掉落 | 掉落事件照常触发 | `crates/sim/tests/scenario_entity_goals.rs::loot_event_still_fires` |
| 掉落 | 要掉落的写警告 | `crates/sim/tests/scenario_entity_goals.rs::drop_loot_warns` |
| 自然生成的登记 | 修改器加的生成项进了名单 | `crates/sim/tests/scenario_entity_spawns.rs::modifier_adds_to_cold_list` |
| 自然生成的登记 | 经过标签文件再指到群系标签 | `crates/sim/tests/scenario_entity_spawns.rs::modifier_through_tag_file` |
| 自然生成的登记 | 位置规则不过就不生成 | `crates/sim/tests/scenario_entity_spawns.rs::placement_rule_fails_no_spawn` |
| 自然生成的登记 | 位置规则过了就生成 | `crates/sim/tests/scenario_entity_spawns.rs::placement_rule_passes_spawns` |
| 自然生成的登记 | 没人登记的修改器类型 | `crates/sim/tests/scenario_entity_spawns.rs::unregistered_modifier_type_warns` |
| 叫声 | 挨打出受伤声 | `crates/sim/tests/scenario_entity_sounds.rs::hurt_sound` |
| 叫声 | 死亡出死亡声 | `crates/sim/tests/scenario_entity_sounds.rs::death_sound` |
| 叫声 | 幼体的平常叫声 | `crates/sim/tests/scenario_entity_sounds.rs::baby_ambient_sound` |
| 叫声 | 没登记就不出声 | `crates/sim/tests/scenario_entity_sounds.rs::no_sounds_when_not_registered` |

场景总数 46，有测试 46，无测试 0。

无测试的场景：无。

### entity-rendering

| 需求 | 场景 | 测试（文件::函数） |
|---|---|---|
| 没有模组登记时原有生物的画法不变 | 没有模组登记时的模型和图集 | `crates/client/src/scenario_entity_rendering.rs::没有模组登记时的模型和图集` |
| 没有模组登记时原有生物的画法不变 | 原有生物一帧的结果 | `crates/client/src/scenario_entity_rendering.rs::原有生物一帧的结果` |
| 模型层定义 | 一个方块的 6 个面 | `crates/modapi/tests/scenario_entity_rendering.rs::one_cube_six_faces` |
| 模型层定义 | 镜像的方块 | `crates/modapi/tests/scenario_entity_rendering.rs::mirrored_cube` |
| 模型层定义 | 初始姿势和还原 | `crates/modapi/tests/scenario_entity_rendering.rs::initial_pose_and_reset` |
| 模型层定义 | 幼体变换 | `crates/modapi/tests/scenario_entity_rendering.rs::baby_model_transform` |
| 模型层定义 | 同名零件后加的替换先加的 | `crates/modapi/tests/scenario_entity_rendering.rs::same_name_child_replaces` |
| 模型层定义 | 取不存在的子零件 | `crates/modapi/tests/scenario_entity_rendering.rs::missing_child_is_error` |
| 登记模型层和渲染器 | 登记了就画得出 | `crates/client/src/scenario_entity_rendering.rs::登记了就画得出` |
| 登记模型层和渲染器 | 幼体用幼体的层 | `crates/client/src/scenario_entity_rendering.rs::幼体用幼体的层` |
| 登记模型层和渲染器 | 后登记的盖掉先登记的 | `crates/client/src/scenario_entity_rendering.rs::后登记的盖掉先登记的` |
| 登记模型层和渲染器 | 要的层没登记 | `crates/client/src/scenario_entity_rendering.rs::要的层没登记` |
| 登记模型层和渲染器 | 没有渲染器的类型 | `crates/client/src/scenario_entity_rendering.rs::没有渲染器的类型` |
| 登记模型层和渲染器 | 不建客户端时不受影响 | `crates/client/src/scenario_entity_rendering.rs::不建客户端时不受影响` |
| 渲染状态和摆姿势 | 头的角度 | `crates/client/src/scenario_entity_pose.rs::头的角度` |
| 渲染状态和摆姿势 | 头的角度折到 ±180 | `crates/client/src/scenario_entity_pose.rs::头的角度折到正负180` |
| 渲染状态和摆姿势 | 走路的位置和幅度 | `crates/client/src/scenario_entity_pose.rs::走路的位置和幅度` |
| 渲染状态和摆姿势 | 幼体和变红 | `crates/client/src/scenario_entity_pose.rs::幼体和变红` |
| 渲染状态和摆姿势 | 每帧先还原 | `crates/client/src/scenario_entity_pose.rs::每帧先还原` |
| 渲染状态和摆姿势 | 零件的矩阵 | `crates/client/src/scenario_entity_pose.rs::零件的矩阵` |
| 渲染状态和摆姿势 | 带缩放的零件 | `crates/client/src/scenario_entity_pose.rs::带缩放的零件` |
| 渲染状态和摆姿势 | 整只的摆放 | `crates/client/src/scenario_entity_pose.rs::整只的摆放` |
| 贴图从模组 jar 读 | 贴图进了图集 | `crates/client/src/scenario_entity_rendering.rs::贴图进了图集` |
| 贴图从模组 jar 读 | 按状态换贴图 | `crates/client/src/scenario_entity_rendering.rs::按状态换贴图` |
| 贴图从模组 jar 读 | 读不到的贴图 | `crates/client/src/scenario_entity_rendering.rs::读不到的贴图` |
| 贴图从模组 jar 读 | 回答了没声明的贴图 | `crates/client/src/scenario_entity_rendering.rs::回答了没声明的贴图` |

场景总数 26，有测试 26，无测试 0。

无测试的场景：无。

### waddles

| 需求 | 场景 | 测试（文件::函数） |
|---|---|---|
| 模组和资源 | 在模组列表里 | `crates/modlist/tests/scenario_mod_loading.rs::waddles_在模组列表里` |
| 模组和资源 | 刷怪蛋的名字从 jar 的语言文件来 | `mods/waddles/tests/jar_waddles.rs::spawn_egg_name_from_jar_lang` |
| 模组和资源 | 刷怪蛋的图标从 jar 来 | `mods/waddles/tests/jar_waddles.rs::spawn_egg_icon_from_jar` |
| 模组和资源 | jar 不在 | `crates/modlist/tests/scenario_mod_loading.rs::waddles_jar_不在` |
| 实体类型和属性 | 类型的尺寸 | `mods/waddles/tests/scenario_waddles.rs::type_size` |
| 实体类型和属性 | 血量和速度 | `mods/waddles/tests/scenario_waddles.rs::health_and_speed` |
| 实体类型和属性 | 幼体的尺寸 | `mods/waddles/tests/scenario_waddles.rs::baby_size` |
| Goal 清单 | 成体受惊 | `mods/waddles/tests/scenario_waddles.rs::adult_panic` |
| Goal 清单 | 幼体受惊 | `mods/waddles/tests/scenario_waddles.rs::baby_panic` |
| Goal 清单 | 鳕鱼和鲑鱼引得动 | `mods/waddles/tests/scenario_waddles.rs::tempt_cod_and_salmon` |
| Goal 清单 | 别的东西引不动 | `mods/waddles/tests/scenario_waddles.rs::tempt_ignores_cooked_cod` |
| Goal 清单 | 幼体跟成体 | `mods/waddles/tests/scenario_waddles.rs::baby_follows_adult` |
| Goal 清单 | 走向配偶 | `mods/waddles/tests/scenario_waddles.rs::mate_speed` |
| Goal 清单 | 北极熊那一条写警告 | `mods/waddles/tests/scenario_waddles.rs::polar_bear_goal_warns` |
| 喂食和繁殖 | 喂鳕鱼进入求偶 | `mods/waddles/tests/scenario_waddles.rs::feed_cod_enters_love` |
| 喂食和繁殖 | 喂鲑鱼也行 | `mods/waddles/tests/scenario_waddles.rs::feed_salmon_enters_love` |
| 喂食和繁殖 | 熟鳕鱼不行 | `mods/waddles/tests/scenario_waddles.rs::feed_cooked_cod_rejected` |
| 喂食和繁殖 | 生出小企鹅 | `mods/waddles/tests/scenario_waddles.rs::breed_makes_baby_penguin` |
| 刷怪蛋 | 在刷怪蛋物品页里 | `mods/waddles/tests/scenario_waddles.rs::egg_in_spawn_egg_tab` |
| 刷怪蛋 | 用蛋放一只企鹅 | `crates/client/src/scenario_waddles.rs::用蛋放一只企鹅` |
| 刷怪蛋 | 蛋点在企鹅身上 | `crates/client/src/scenario_waddles.rs::蛋点在企鹅身上` |
| 掉落 | 死了什么都不掉 | `mods/waddles/tests/scenario_waddles.rs::adult_drops_nothing` |
| 掉落 | 幼体也不掉 | `mods/waddles/tests/scenario_waddles.rs::baby_drops_nothing` |
| 模型 | 成体的 8 个零件 | `mods/waddles/tests/scenario_waddles_model.rs::adult_layer_has_eight_parts` |
| 模型 | 幼体的层 | `mods/waddles/tests/scenario_waddles_model.rs::baby_layer_moves_and_scales_parts` |
| 模型 | 一共多少个面 | `crates/client/src/scenario_waddles.rs::一共多少个面` |
| 动作 | 站着不动 | `mods/waddles/tests/scenario_waddles_model.rs::standing_still` |
| 动作 | 走路时 | `mods/waddles/tests/scenario_waddles_model.rs::walking` |
| 动作 | 鳍不拍动 | `mods/waddles/tests/scenario_waddles_model.rs::flippers_do_not_flap` |
| 动作 | 幼体的头 | `mods/waddles/tests/scenario_waddles_model.rs::baby_head_position` |
| 贴图 | 成体和幼体的贴图 | `mods/waddles/tests/scenario_waddles_model.rs::adult_and_baby_textures` |
| 贴图 | 贴图从 jar 读进图集 | `crates/client/src/scenario_waddles.rs::jar_贴图从jar读进图集` |
| 叫声 | 挨打和死亡的声音 | `mods/waddles/tests/scenario_waddles_sounds.rs::hurt_and_death_sounds` |
| 叫声 | 幼体的平常叫声 | `mods/waddles/tests/scenario_waddles_sounds.rs::baby_ambient_sound` |
| 叫声 | 四个声音都解得出来 | `crates/audio/tests/jar_waddles_sounds.rs::four_sounds_decode` |
| 自然生成 | 寒冷带的名单多了企鹅 | `mods/waddles/tests/jar_waddles.rs::cold_band_list_gains_penguin` |
| 自然生成 | 草方块上亮的地方能生成 | `mods/waddles/tests/scenario_waddles_spawn.rs::spawns_on_bright_grass` |
| 自然生成 | 雪块上不生成 | `mods/waddles/tests/scenario_waddles_spawn.rs::no_spawn_on_snow_block` |
| 自然生成 | 暗的地方不生成 | `mods/waddles/tests/scenario_waddles_spawn.rs::no_spawn_in_dark` |
| 自然生成 | jar 不在就不自然生成 | `mods/waddles/tests/scenario_waddles_spawn.rs::no_jar_no_natural_spawn` |

场景总数 40，有测试 40，无测试 0。

无测试的场景：无。

### 总计

| 能力 | 场景数 | 有测试 | 无测试 |
|---|---|---|---|
| entity-types | 46 | 46 | 0 |
| entity-rendering | 26 | 26 | 0 |
| waddles | 40 | 40 | 0 |
| 合计 | 112 | 112 | 0 |

关于被拿掉的需求：规格文件里没有 `## REMOVED Requirements` 段。提交 8bf28d9（「mod-entities 砍掉第 13 组」）直接把两条需求从 ADDED 段删掉了，所以上面的数字里本来就不含它们：
- entity-types「给生物起名」：4 个场景（起名、没改名的命名牌、名字随存档、旧存档）。删之前 entity-types 共 50 个。
- waddles「按名字换贴图」：5 个场景（叫 joshie 的、叫 joshiejack 和 darkosto 的、叫 girafi 的幼体、别的名字、起了名的企鹅画出来换了贴图）。删之前 waddles 共 45 个。

备注：名字以 `jar_` 开头的测试，以及 mods/waddles/tests/jar_waddles.rs、crates/audio/tests/jar_waddles_sounds.rs 里的测试，要读本机的模组 jar。按踩坑记录，这类测试在 CI 上可能找不到文件就直接返回、空跑也算通过。本表只核对了测试存在，没有核对它们找不到 jar 时会不会失败。

## 14.2 收尾自查（主代理一次，不派审查子代理）

通读 `git diff origin/main...HEAD` 的 crates、mods 部分（56 个文件），对着 14.1 的对照表看了每个场景的测试都在、没有被削弱的测试（没有 `#[ignore]`、没有改旧断言，旧测试只跟着接口改了 `Herd::load(None)`、`Kind::count()`、`k.index()` 的写法）。

查的点和结论：

- `Kind` 改成编号后的 `match`：原有种类的分支都写关联常量（`Kind::Cow`）或 `use kind::names::*`；`look()`、`animate()`、掉落的穷举 `match` 补了通配分支，注释写明模组类型到不了。裸名字被当成绑定的情况要看编译警告，14.4 合 main 后编译时一起看（`unreachable pattern`、`non_snake_case`）。结论：没问题。
- 没有模组注册时各条路径：`spec()` 下标在 23 以内直接取原表；受惊速度 `panic_speed` 对原有种类仍是 `spec.panic.max(1.2)`；求偶速度取 `spec.mate`，原有种类都是 1.0；`locals` 没装生成表时走 `builtin_locals`，五个带的名单逐项和原来一样；`Herd::load` 没有模组类型、没有登记时 `modded` 是 None，`frame` 不进模组分支；刷怪蛋 `of_spawn_egg` 对原有种类等于原来的去后缀查名。结论：一样。
- 读档遇到没注册的名字：`save.rs` 先按名字数一遍写警告，`MobData::back` 查不到名字返回 None 被滤掉，不崩，存档文件本身不改（下次保存时这些生物不在了，这是规格写明的行为）。结论：不崩。
- 模组类型编号越界：`spec()` 越界给 `UNKNOWN` 空表；`types::get` 用 `checked_sub` 加 `get`；计数表按 `Kind::count()` 建，`count_alive` 的生物都来自已装的类型；`Ctx::count` 用 `get`。结论：不崩。
- 图集加长后原有皮的位置：模组贴图接在原图集下面（只加高、宽不变），原有皮的像素位置不动；显卡里 UV 是像素，按图集实际大小归一（gfx `mobs.rs` 的 `atlas = 1/extent`），加高不影响原有的。结论：不变。
- 渲染器回答没声明的贴图：换成声明的第一张、同一个名字只警告一次；连一张都没声明时用缺失贴图；模型对不上任何层时警告一次、不画。结论：不崩。
- 模组生物加载出错（渲染器工厂返回错误、层的零件多于 `MAX_JOINTS`）：`Herd::load` 里 `panic!`，客户端启动时崩，日志写明是哪个类型。Waddles 不会走到；属于模组本身写错，和注册出错一样停在启动，只是用 panic 而不是返回错误。结论：记 debt。
- Waddles 数值和 jar 字节码抽查（javap 读 0.15.0 的 jar）：`PenguinRegistry` 的 0.4×0.95、追踪 64、眼高 0.9；`AdeliePenguinEntity` 的 Goal 和参数（Float、Panic 1.5、Breed 0.8、AvoidEntity 北极熊 6/1.0/1.2、Tempt 1.0、FollowParent 1.1、Stroll 1.0、LookAtPlayer 6、RandomLookAround）和属性 8.0、0.16；`PenguinModel` 的 8 个零件（贴图偏移、方块、位置、旋转、两处 `mirror`）和 `setupAnim` 的常数（幼体头和喙 y+1.5、z−1.5，1.3324、1.4、6.0、1.2、π、0.6662）；`PenguinRenderer` 的贴图名（adelie、adelie_child 和几个按名字的）和影子 0.5。结论：都对得上。

只改三类（会崩、坏存档、展示看得出）：本次自查没有要改的；顺手修的三处（modjar 表头、模组物品语言键、方块面暂存区）在发现时已经各自提交。

## 14.5 全量测试、14.6 端到端

- 14.4：合进 mod-item-blockentity（ace12be）和 mod-client-ui（b0ce8fd），冲突都是两边并列；`cargo build --workspace --all-targets` 没有 unreachable pattern、non_snake_case 警告。
- 14.5 CI：`b0ce8fd47c0820c30d7680f0f58138e20612c10a` 的运行 51470580100，success（合 mod-client-ui 之前的 `8d50cc7` 也跑过一次 success）。本机：`pwsh tools/ci/test.ps1 -Local` 全部通过；`jar_waddles` 3 个（1.17 秒）、`jar_waddles_sounds` 1 个（0.17 秒）、`scenario_waddles::jar_` 1 个都实际跑了。合进 mod-item-blockentity 后第一次跑时 `scenario_ls_spooky_foods::模型贴图和名字从jar读` 失败，原因是本 worktree 的 `run/mods/` 里没有 Spooky Foods 的 jar；照 14.5 从 `rust-mc-wt\jars\` 复制进来后通过。
- 14.6：release（09:18 编）带 `--offscreen --preset 上次` 跑 `mobs`、`carry:beast`、`entities:show`、`entities-play:tab|egg|tempt|hit`，看了全部截图。`mobs` 第一次加载用了 6.2 秒、错过第 60 刻的截图超时（mod-client-ui 记的那条踩坑），重跑一次加载 0.63 秒通过。原有生物和以前一样；6 只企鹅的姿势、成体幼体比例（幼体头大身子小、贴图灰）、走到一半的鳍张开脚一前一后、倒下变红都对；刷怪蛋页第 23 格是企鹅蛋，图标不是缺失贴图，提示"阿德利企鹅刷怪蛋"；用蛋放出 1 只 8 血；拿鳕鱼两只跟到 2.4 格、喂了生出 1 只小企鹅；打一下剩 2 血逃开，打死倒下、掉落物 0 个。截图里没有紫黑格子，没有用户信息。
