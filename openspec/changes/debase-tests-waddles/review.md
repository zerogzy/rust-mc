# 审查记录

## 场景自查

waddles / 叫声 / 四个声音都解得出来 在 mods/waddles/tests/integration/jar_waddles_sounds.rs 的 four_sounds_decode。迁移前模组无此文件。9fcde189d 的文件与原件都是 721fe2393fed0c13a4a63ffce4d7642cfe8c8609，后续只改注释，剔除注释后全部 45 行逐字节相同。四个事件仍检查路径、文件字节、采样数和采样率，缺 jar 失败不变。原入口只声明这一个模块，新入口增加同名声明，CI 同步更新所有者。本机 cargo test --locked -p waddles --test integration 四项全过。
