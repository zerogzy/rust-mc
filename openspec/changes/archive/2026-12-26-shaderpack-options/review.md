# shaderpack-options 自查

照冲刺的做法不派审查子代理，主代理自己对一遍：每个场景有没有测试、和 Iris 对不对得上、有没有顺手改坏别的。

## 场景和测试

`S` 是 `crates/shaderpack/tests/scenario_shaderpack_options.rs`（不碰显卡），`C` 是 `crates/client/src/scenario_shaderpack_options.rs`（不开窗口，鼠标走菜单的 `mouse_down`、`mouse_move`、`mouse_up`），`V` 是视图 `--ui-test shaderpack:options[:apply|cancel]`（release 客户端，走窗口事件）。

| 需求 | 场景 | 测试 |
|---|---|---|
| 选项界面的入口 | 打开 | C `打开` |
| | 没有包可调 | C `没有包可调`（没选、没读好、包里没有选项三种） |
| 版面照包的写法 | 主屏和子屏 | S `main_screen_and_sub_screen`，C `点进子屏再返回` |
| | 列数 | S `columns`，C `一行三格` |
| 三种控件 | 开关 | S `toggle`，C `鼠标点开关和取值` |
| | 取值列表 | S `value_list_wraps_both_ways`，C `鼠标点开关和取值` |
| | 滑条 | S `slider`，C `拖滑条` |
| | 回到默认值 | S `shift_click_goes_back_to_default`，C `鼠标点开关和取值` |
| 预设 | 换预设 | S `next_profile_sets_what_it_names`，C `点预设` |
| | 自定义 | S `no_matching_profile_is_custom`，C `点预设` |
| 显示的文字 | 语言回退 | S `labels_fall_back_to_english_then_the_name` |
| | 前后缀和说明 | S `prefix_suffix_and_comment`，C `提示里有名字和说明` |
| 应用、取消、重置 | 应用才生效 | C `应用才生效`、`完成先应用再走`，V `apply` |
| | 取消 | C `取消`，V `cancel` |
| | 重置 | C `重置要按住_shift` |
| | 重编不卡画面 | V `apply`：后台在编时每帧多久、画了几帧、用的是不是原来那个包，换上以后截图里上面三成是反色 |
| | 新的值编不过 | C `编不过时界面还能打开`；画面回到内置画法、日志写原因是原有的 `scenario_shaderpack_choose::坏包` |
| 选项文件 | 手改的文件 | S `hand_edited_option_file`，C `手改的选项文件` |
| 翻译缓存的清理 | 超过上限 | S `cache_drops_the_least_recently_used` |
| | 用过的算新的 | S `a_cache_hit_counts_as_use` |

## 自己查出来、改了的

1. **页脚按钮点不到**：「完成」「应用」「取消」原来摆在列表结束之后，被算成列表里的控件、跟着滚动裁掉，鼠标点不到。挪到开始列表之前摆。是 C 的三个测试（`应用才生效`、`完成先应用再走`、`取消`）真的拿鼠标去点才查出来的。
2. **测试之间串了全局的包**：「正在用的包」是进程里的一份，两个测试在拿到串行的锁之前就去写它。改成先拿锁。
3. **截图里提示框挡着格子**：视图点完「选项…」鼠标正好停在第二格上，提示框盖住了名字。截图前把鼠标挪开；提示框的内容由 C `提示里有名字和说明` 管。

## 和 Iris 对过的

- 一屏的格子：`ShaderPackOptionList` 的行宽 `min(400, 宽 − 12)`、格宽 `(行宽 − 2(n−1) − 3)/n`、第 i 格的位置 `x0 + (int)((格宽+2)·i)`。
- 预设：`ProfileSet.scan`，写的条目多的排前面，第一个全对上的就是现在的；下一个、上一个绕着走，对不上的时候下一个是第一个、上一个是最后一个。
- 取值的字：`value.<选项>.<值>` 有就用它（不加后缀），没有就 `prefix.<选项>` + 值 + `suffix.<选项>`。
- 滑条：`min(n−1, floor(比例 × n))`。
- 选项文件：`key=value` 一行一条，只写和默认不一样的；重置是删文件（Iris 是写空的）。

出入都记在 `debt.md`。

4. **`§` 格式码被当成字画出来**：Derivative、iterationT 的语言文件里用 `§b`、`§e§l` 上色加粗，界面上原来画成了字。格子和标题改用字体带格式的画法。是拍真包的界面看图看出来的。

5. **全量测试失败一次**：CI 在 `e116eba0` 上 S `a_cache_hit_counts_as_use` 失败（前两次 CI 都过）。两个并行的测试共用了辅助函数里一个写死名字的临时目录。改成各用各的（`4b59700e`），测试程序连跑 40 遍全过；记进了 `docs/lessons.md`。断言没动。

没有做变异检查（逐处去掉实现、看测试会不会失败）。

## 没查到问题的

- 没选包时的画法没动：改的是菜单、`Loader` 读选项文件的那一步、缓存存完以后的清理。16 个视图和 main 的对照见 `e2e.md`。
- `Loader::load`（读包加建一帧）现在只有测试用，后台线程走 `read` 再 `finish`，为的是建管线失败时也能把读好的包交回来。
