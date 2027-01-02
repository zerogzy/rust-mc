# 单包工具随模组交付

| 规格场景 | 测试文件 | 方法 |
|---|---|---|
| 独立维护的导出入口 | mods/test_export_tools.py | ExportToolsTest.test_export_tools |
| 在别处生成护甲表 | mods/warbornrenewed/tools/test_export.py | ArmorExportTest.test_export_from_another_directory |

## 验证记录

新场景在原布局分别因找不到入口和抽表脚本失败。a4c01d5c9 的 90 项均为 R100。调整后按 CI 的 Python 命令运行两场景均通过。

在 target 下隔离旧版和新版，各从本机资源库重导七份资源及农夫模型。地图用同一张测试图复制成 4096 格，打包的 5461 块 SHA-256 均为 39c36209b43ca32bb4916228cedf8f037ba2334d64e0d18189989fc259fedeef。两侧共各 9695 个输出，路径集合相同。逐文件 SHA-256 有 9693 个一致，另两个是农夫 models.txt、枪械 src/table.rs，逐行比对仅首行的生成脚本路径注释变化。未改真实游戏数据。

## 第 1 轮

审查 e9e253a6c..dd8a35ffe，功能与稳定性能一并检查。

1. 采纳。脚本文件链接可能使旧资源清理指向错误父目录。2daed7906 对七个入口解析真实路径，核对上级模组目录名和 Cargo.toml。脱离模组的反例在改前七项都失败，改后三个测试全过。
2. 范围外。WarBorn 抽表在零匹配时仍会写空表。旧版本已有，修改输入校验会改变导出行为，另报。
3. 范围外。农夫模型解析器原先就用 eval 处理外部源码，后续宜限制为算术表达式。本次不改变解析器。
