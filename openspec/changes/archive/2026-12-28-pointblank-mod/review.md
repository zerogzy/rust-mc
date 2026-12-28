# 自查：pointblank-mod

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| pointblank / 可选的模组 | 默认不装、装上 | `off_by_default`（装上的样子由同一个文件里别的测试守着） |
| 枪由服务端结算 | 打中动物、没有弹药 | `hits_an_animal`、`no_ammo` |
| | 装弹不能凭空来、不合理的开火 | `loads_only_what_it_has`、`refuses_impossible_shots` |
| | 火箭自己飞 | `rockets_fly_by_themselves` |
| 联机时开枪 | 联机开火、装弹和换模式、扔手雷 | `client` 的 `联机开火`、`联机装弹和换模式`、`联机扔手雷` |
| | 帧里开枪、按发出的先后 | `client` 的 `帧里开枪同一帧画出弹道`、`按发出的先后_点格子`、`按发出的先后_创造模式` |
| 枪和飞行物打得到玩家 | 八个场景 | `players.rs` 里同名的八条 |
| 枪的样子跟着物品走 | 存下再读 | `builds_survive_text_and_the_wire` |
| 改枪和武器打印机 | 三个场景 | `parts_that_do_not_fit`、`prints_only_with_materials`、`printer_opens` |
| lag-compensation | 没说时刻、打玩家不倒回 | `client` 同名；模组倒回的 `hits_where_it_was_seen` |
| mod-models、mod-client-frame、mod-payloads | 画在三层、掉在地上、歪头、角标、最终的视野、收好再换、两刻之间 | `client` `scenario_mod_models.rs` 里同名 |
| game-authority | 没有整格覆盖的动作 | `client` 同名 |

没写程序名的都在 `mods/pointblank/tests/`。

## 变异检查

在 CI 上做了 1 处（运行 `52172642064`），该失败的那条失败了。

## 视图

没在自己的分支上截图：按 2026-12-28 07:0x 用户定的做法，截图、读本机文件的测试由合车在整趟上跑一次，要看的 9 张列在合并说明里。
