# 自查：refurbished-furniture-mod

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| refurbished-furniture / 默认不装 | 默认的游戏、装上 | `off_by_default`、`everything_is_there` |
| 连起来的样子 | 三张沙发 | `three_sofas` |
| 供电 | 接上灯、存盘 | `electricity`、`wires_survive_a_save`；另有 `overload`、`wrench_links_and_cuts` |
| 厨房 | 烤面包片、切菜板 | `cooking`、`board_and_grill` |
| 工作站 | 做椅子 | `make_a_chair`、`bench_uses_the_chest_next_to_it` |
| 邮件 | 寄到、地址不对、邮箱满了 | `mail`、`mail_from_the_screen` |
| 画门垫 | 画完再搬 | `drawing_a_mat` |
| 电脑 | 开一台电器、不在网里的 | `toggling_a_device`、`not_in_the_net` |
| 坐、弹和冲水 | 蹦床、冲马桶 | `trampoline_bounces`、`flushing` |
| 联机时看得见 | 别人的烤架、抽屉 | `what_others_see` |
| mod-block-physics / 坐 | 坐下和站起来、凳子拆了 | `sitting`、`one_seat_one_person`、`the_seat_is_gone` |
| 弹、掉、挨打 | 落下来弹起、起跳更高、底下空了、吊扇打人 | `trampoline_bounces`、`trampoline_jumps_higher`、`a_plate_falls`、`fan_blades_hurt` |
| 人拆方块以前先告诉方块 | 拆上半格的冰箱 | `water_and_halves` 的后一半 |
| 掉东西时看得到方块实体 | 画过的门垫 | `drawing_a_mat` |
| net-screens / 面板跟着服务端 | 玻璃罩的进度 | `client` `scenario_net_screens.rs`；发电机面板 `generator_panel_follows` |

没写程序名的都在 `mods/refurbished_furniture/tests/`。引擎里拿家具当样品的测试（编号表、方块实体同步、表现）换成了别的方块。

## 变异检查

在 CI 上做了 1 处（运行 `52172651343`），该失败的那条失败了。

## 视图

没在自己的分支上截图：按 2026-12-28 07:0x 用户定的做法，截图、读本机文件的测试由合车在整趟上跑一次，要看的列在合并说明里。
