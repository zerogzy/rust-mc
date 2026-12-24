"""导出原版 26.3 的 id 清单 crates/sim/data/vanilla_ids.txt（openspec 变更 vanilla-commands，design.md D5）。

用法：python tools/命令导出/ids.py <26.3.jar> <原版源码-26.3 目录>
每行 `种类 名字 名字 …`，名字不带 `minecraft:`。方块、物品、标签从 jar 的文件名取；实体、粒子、效果只在代码里注册，
从反编译源码的注册语句取名字。抽到的个数少于预期时非 0 退出。
"""
import re
import sys
import zipfile
from pathlib import Path

if len(sys.argv) != 3:
    sys.exit("用法：python tools/命令导出/ids.py <26.3.jar> <原版源码-26.3 目录>")
files = zipfile.ZipFile(sys.argv[1]).namelist()
root = Path(sys.argv[2]) / "net" / "minecraft"
if not root.is_dir():
    sys.exit(f"没有 {root}")


def in_jar(folder):
    return [m[1] for f in files if (m := re.fullmatch(re.escape(folder) + r"/(.+)\.json", f))]


def in_source(path, call):
    """`= <call>("名字"`，参数可以换行。"""
    return re.findall(r"=\s*" + call + r'\(\s*"([a-z0-9_/]+)"', (root / path).read_text(encoding="utf-8"))


out = {
    "block": in_jar("assets/minecraft/blockstates"),
    "item": in_jar("assets/minecraft/items"),
    "entity": in_source("world/entity/EntityTypeIds.java", "create"),
    "particle": in_source("core/particles/ParticleTypes.java", "register"),
    "effect": in_source("world/effect/MobEffects.java", "register"),
    "entity_tag": in_jar("data/minecraft/tags/entity_type"),
}
least = {"block": 1100, "item": 1300, "entity": 150, "particle": 110, "effect": 39, "entity_tag": 30}
lines = []
for kind, ids in out.items():
    ids = sorted(set(ids))
    if len(ids) < least[kind]:
        sys.exit(f"{kind} 只抽到 {len(ids)} 个，至少该有 {least[kind]} 个：jar 或源码的写法和脚本对不上")
    lines.append(" ".join([kind, *ids]))
    print(kind, len(ids))
dst = Path(__file__).resolve().parents[2] / "crates" / "sim" / "data" / "vanilla_ids.txt"
dst.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
