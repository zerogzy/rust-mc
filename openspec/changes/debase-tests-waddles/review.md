# 审查记录

## 场景自查

waddles / 叫声 / 四个声音都解得出来 在 mods/waddles/tests/integration/jar_waddles_sounds.rs 的 four_sounds_decode。迁移前模组无此文件。9fcde189d 的文件与原件都是 721fe2393fed0c13a4a63ffce4d7642cfe8c8609，后续只改注释，剔除注释后全部 45 行逐字节相同。四个事件仍检查路径、文件字节、采样数和采样率，缺 jar 失败不变。原入口只声明这一个模块，新入口增加同名声明，CI 同步更新所有者。本机 cargo test --locked -p waddles --test integration 四项全过。

## 第一轮 f395b0527..b60a2f37f

统一审查通过。三个叫声场景均有覆盖，开发依赖、锁文件、入口和本机清单一致。局部 Jars 不依赖全局状态，无生产代码和稳定性能变化。

既有风险：指定 jar 损坏但另有同 ID 的可用文件时，扫描路径与指定文件可能不同。此轮保留测试行为，后续可核对实际选中文件名和版本。
