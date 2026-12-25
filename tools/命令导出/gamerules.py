"""导出原版 26.3 的游戏规则表 crates/sim/data/gamerules.txt（openspec 变更 commands-rules，design.md D2）。

用法：python tools/命令导出/gamerules.py <原版源码-26.3 目录>
每行 `名字 类型 默认值 最小 最大 分类`，布尔的最小、最大写 `-`。照注册的先后。要求特性开关的规则不导出：
默认特性下原版不注册它们。抽到的条数少于预期、有读不懂的注册语句时非 0 退出。
"""
import re
import sys
from pathlib import Path

if len(sys.argv) != 2:
    sys.exit("用法：python tools/命令导出/gamerules.py <原版源码-26.3 目录>")
src = Path(sys.argv[1]) / "net" / "minecraft" / "world" / "level" / "gamerules" / "GameRules.java"
if not src.is_file():
    sys.exit(f"没有 {src}")
text = src.read_text(encoding="utf-8")
# 只看常量的声明；后面 registerBoolean、registerInteger 自己的定义不算
calls = re.findall(r"public static final GameRule<\w+> \w+ = (registerBoolean|registerInteger)\(([^;]*)\);", text)
lines = []
for call, args in calls:
    parts = [a.strip() for a in re.sub(r"\s+", " ", args).split(",")]
    name, category = parts[0].strip('"'), parts[1].removeprefix("GameRuleCategory.").lower()
    if not re.fullmatch(r"[a-z_]+", name) or not re.fullmatch(r"[a-z]+", category):
        sys.exit(f"读不懂：{call}({args})")
    if call == "registerBoolean":
        if len(parts) != 3:
            sys.exit(f"读不懂：{call}({args})")
        # 两条的默认值写的是 !SharedConstants.DEBUG_WORLD_RECREATE：调试开关，不带启动参数时是 false
        value = {"true": "true", "false": "false", "!SharedConstants.DEBUG_WORLD_RECREATE": "true"}.get(parts[2])
        if value is None:
            sys.exit(f"读不懂默认值：{call}({args})")
        lines.append(f"{name} bool {value} - - {category}")
    else:
        if len(parts) > 5:
            # 第六个参数是要求的特性
            print("跳过（要特性开关）", name)
            continue
        if len(parts) not in (4, 5) or not all(re.fullmatch(r"-?\d+", p) for p in parts[2:]):
            sys.exit(f"读不懂：{call}({args})")
        top = parts[4] if len(parts) == 5 else "2147483647"
        lines.append(f"{name} int {parts[2]} {parts[3]} {top} {category}")
if 'DEBUG_WORLD_RECREATE = debugFlag("WORLD_RECREATE")' not in (src.parents[3] / "SharedConstants.java").read_text(encoding="utf-8"):
    sys.exit("SharedConstants.DEBUG_WORLD_RECREATE 不是调试开关了，默认值要重新看")
if len(lines) < 55:
    sys.exit(f"只抽到 {len(lines)} 条，至少该有 55 条：源码的写法和脚本对不上")
dst = Path(__file__).resolve().parents[2] / "crates" / "sim" / "data" / "gamerules.txt"
dst.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
print(len(lines), "条 →", dst)
