# 任务

所有 cargo 命令走排队脚本 `demo/plan/cargo-slot.ps1`，一次只排一条，`-j 8`。每组做完跑该 crate 的单项测试再提交。

## 1. 界面的内容（`crates/shaderpack`，不碰显卡）

- [x] 1.1 `options.rs`：预设按"写的多的在前"排，给出现在的、下一个、上一个（D2）；`OptionSet` 盖上一张改动表
- [x] 1.2 `menu.rs`：一屏的内容（标题、返回、列数、每一格）、显示的字和语言回退、前后缀、说明、改过的标记（D1、D3）
- [x] 1.3 `menu.rs`：操作——下一个、上一个、回默认、滑条取值、换预设（D2）
- [x] 1.4 场景测试 `scenario_shaderpack_options`：版面、三种控件、预设、文字各场景

## 2. 选项文件和缓存

- [x] 2.1 `options.rs`：把改动并进选项文件（含重置）；场景「手改的文件」
- [x] 2.2 `cache.rs`：清理（D6）；场景「超过上限」「用过的算新的」

## 3. 客户端

- [x] 3.1 `shaderpacks.rs`：读选项文件改用 `read_config`；`Loader` 留着读好的 `Pack`、加「应用选项」、编不过时留着上一份（D4、D5）。测试：client `scenario_shaderpack_choose`
- [x] 3.2 `gui/menu`：选项页、三种控件的画法和输入、标题栏、应用、完成、取消、重置（D2、D3）
- [x] 3.3 入口：视频设置「光影包」旁的「选项」（D4）
- [x] 3.4 场景测试（client，不开窗口）：入口、应用才生效、取消、重置、新的值编不过

## 4. 视图

- [x] 4.1 测试包加选项、版面、预设、语言文件；默认值下原有的像素断言不变
- [x] 4.2 视图 `shaderpack:options`：界面一张，改选项前后各一张，断言「重编不卡画面」（D7）
- [x] 4.3 Derivative、Complementary 各打开界面看一遍，截图

## 5. 收尾

- [x] 5.1 自查写 `review.md`、`debt.md`；每个场景对上测试
- [x] 5.2 没选包的 16 个视图和 main 逐张比
- [x] 5.3 合最新的 main，全量测试两半（CI、本机 `tools/ci/test.ps1 -Local`）：都在 `83e5d772` 上通过
- [x] 5.4 归档、合回、收尾说明
