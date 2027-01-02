# 审查记录

## 场景自查

waddles / 叫声 / 四个声音都解得出来 在 mods/waddles/tests/integration/jar_waddles_sounds.rs 的 four_sounds_decode。迁移前模组无此文件。9fcde189d 的文件与原件都是 721fe2393fed0c13a4a63ffce4d7642cfe8c8609，后续只改注释，剔除注释后全部 45 行逐字节相同。四个事件仍检查路径、文件字节、采样数和采样率，缺 jar 失败不变。原入口只声明这一个模块，新入口增加同名声明，CI 同步更新所有者。本机 cargo test --locked -p waddles --test integration 四项全过。

## 第一轮 f395b0527..b60a2f37f

统一审查通过。三个叫声场景均有覆盖，开发依赖、锁文件、入口和本机清单一致。局部 Jars 不依赖全局状态，无生产代码和稳定性能变化。

既有风险：指定 jar 损坏但另有同 ID 的可用文件时，扫描路径与指定文件可能不同。此轮保留测试行为，后续可核对实际选中文件名和版本。

## 全量失败与修复

首轮 CI 53252595687 的 no_graphics::依赖里没有图形声音窗口 在 f5ca746fe 发现 game 可达 audio 和 cpal。首轮审查漏查开发依赖的传递闭包，本机 209 项和 release 通过不足以放行。规划同意隔离依赖，原检查已覆盖此回归。

改为独立测试包，原 Waddles 集成测试仍有三项。原声音场景除了注释和祖先目录层数 2 改为 3，逐行字节一致。保持原 no_graphics 不变，单项测试 1+3+1 全过。

## 第二轮 f395b0527..455a3874e

依赖隔离通过，game 依赖闭包没有七个禁用包。采纳测试布局问题，独立声音目标不能放在合并程序的 integration 目录，那里每个模块都要在 main.rs 声明。07e18ffb0 原样移至 mods/waddles/tests/audio/jar_waddles_sounds.rs，保留所有布局检查，补独立编译原因。旧版同 ID jar 风险见第一轮。
