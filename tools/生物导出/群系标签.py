"""把 NeoForge 自带的 `c:` 群系标签导成一份 json。

官方 jar 和模组 jar 里都没有这些标签，它们在 NeoForge 自己的资源里；模组的群系修改器却几乎都用它们。
用法：python tools/生物导出/群系标签.py <NeoForge 源码目录> （参考里的 reference/NeoForge-26.3，commit 4dfee609）
写到 crates/world/data/neoforge_biome_tags.json：{标签全名: [值]}，值是群系名或 `#标签`，按名字排好序。
"""
import json
import pathlib
import sys

if len(sys.argv) != 2:
    sys.exit(__doc__)
root = pathlib.Path(sys.argv[1]) / "src/generated/resources/data/c/tags/worldgen/biome"
if not root.is_dir():
    sys.exit(f"没有这个目录：{root}")
tags = {}
for f in sorted(root.rglob("*.json")):
    j = json.loads(f.read_text(encoding="utf-8"))
    if set(j) - {"values", "replace"} or j.get("replace"):
        sys.exit(f"{f} 有没见过的写法：{sorted(j)}")
    values = []
    for v in j["values"]:
        # {"id", "required": false} 的也收：找不到的名字展开时自然没有
        values.append(v if isinstance(v, str) else v["id"])
    tags["c:" + f.relative_to(root).with_suffix("").as_posix()] = values
if not tags:
    sys.exit(f"{root} 里一个标签也没有")
out = pathlib.Path(__file__).resolve().parents[2] / "crates/world/data/neoforge_biome_tags.json"
lines = ",\n".join(f"{json.dumps(k)}: {json.dumps(v)}" for k, v in sorted(tags.items()))
out.write_text("{\n" + lines + "\n}\n", encoding="utf-8", newline="\n")
print(f"{len(tags)} 个标签 -> {out}")
