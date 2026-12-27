# 自查：effortless-mod

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| effortless / 可选的模组 | 默认不装 | `modlist` `mod_loading` |
| | 装上以后没选模式 | `effortless` `no_mode_leaves_keys_alone` |
| effortless / 成片放置由权威一侧结算 | 放一条线再撤销、太大的不做、预览和真做一样 | `effortless` `building` 里同名的三条 |
| effortless / 选点和预览 | 接管点击、手里换成放不了的 | `first_click_previews_second_builds` |
| | 被动模式 | `passive_needs_its_key` |
| effortless / 轮盘和设置 | 换模式、设置存下来 | `wheel_picks_a_mode`、`settings_are_saved_and_survive_damage` |
| mod-client-events / 按下攻击键和使用键 | 取消攻击、不取消照常 | `client` `scenario_mod_input` |
| mod-client-events / 提交自己的几何 | 半透明的四边形 | `client` `modgeom` 的单元测试 |
| mod-client-events / 每刻事件里读世界 | 预演不改世界 | `client` `scenario_mod_input` |
| mod-events / 模组自己做一批改动 | 两条 | `game` `mod_edit` |
| effortless / 联机时走消息 | 放一排（QUIC、WebSocket）、撤销和重做、复制和粘贴、转身就放 | `client` `scenario_effortless_net` 里同名的 |
| effortless / 成片放置由权威一侧结算 | 撤销的结果发回来 | `effortless` `building` 里同名的 |

原来在 `game-mods` 里的三条成片放置跟着搬进了模组，断言没有放宽；`game-authority` 里的那条需求换到 `effortless`。

## 看过的

- 引擎里不再有轻松建造的动作、历史、按键、设置、界面；模组只依赖 `modapi`。
- 客户端发来的一批，权威一侧重新核对下数、距离、坐标是不是数、格数和阵列倍数，超过的整批不做。
- 每刻的预演写不进世界：给模组的世界只能读，`Edits` 里的改动不取出来，预演里产生的声音和粒子也去掉。

## 变异检查

挑的是规格核心要求的三处，每处一次只改坏一处：

- 不核对格数上限：`太大的不做` 失败。
- 做完不记历史：`放一条线再撤销` 失败。
- 取消了的点击照样挖：`cancelled_attack_does_not_dig` 失败。

## 单项测试查出来的

- `mirror_asks_block_behaviour` 先碰了注册表才装测试模组，谁先跑到就把同一个程序里别的测试都带倒。改成先装。

## 视图

调试客户端看了十三个：轮盘、摆放预览、设置、图案、剪贴板、随机器、快照历史等都画得出来。查出提示框只有框没有字（颜色少了透明度，搬之前就这样），已改，加了 `tooltip_text_is_opaque`。
