"""导出原版 26.3 自带的实体类型标签 crates/sim/data/vanilla_entity_tags.txt（openspec 变更 commands-entity-data，design.md D7）。

用法：python tools/命令导出/entity_tags.py <26.3.jar>
每行 `标签 成员 成员 …`，都不带 `minecraft:`；标签里引用别的标签（`#…`）的已经展开，空标签只有名字。
读到不认识的写法、引用了没有的标签、标签个数少于预期时非 0 退出。
"""
import json
import re
import sys
import zipfile
from pathlib import Path

if len(sys.argv) != 2:
    sys.exit("用法：python tools/命令导出/entity_tags.py <26.3.jar>")
FOLDER = "data/minecraft/tags/entity_type/"
jar = zipfile.ZipFile(sys.argv[1])
raw = {}
for f in jar.namelist():
    if f.startswith(FOLDER) and f.endswith(".json"):
        body = json.loads(jar.read(f).decode("utf-8"))
        if not isinstance(body, dict) or not isinstance(body.get("values"), list):
            sys.exit(f"{f} 不是 {{values: […]}} 的写法")
        raw[f[len(FOLDER):-len(".json")]] = body["values"]
if len(raw) < 30:
    sys.exit(f"只找到 {len(raw)} 个实体类型标签，至少该有 30 个：jar 不对")


def short(entry, where):
    if isinstance(entry, dict):
        # {"id": …, "required": false}：原版自带的标签里成员都在，照普通成员算
        entry = entry.get("id")
    if not isinstance(entry, str) or not re.fullmatch(r"#?minecraft:[a-z0-9_/]+", entry):
        sys.exit(f"标签 {where} 里有不认识的成员：{entry!r}")
    return entry.replace("minecraft:", "")


def members(tag, path=()):
    if tag in path:
        sys.exit(f"标签互相引用：{' → '.join(path + (tag,))}")
    if tag not in raw:
        sys.exit(f"标签 {path[-1] if path else '?'} 引用了没有的标签 {tag}")
    out = []
    for entry in raw[tag]:
        name = short(entry, tag)
        for m in members(name[1:], path + (tag,)) if name.startswith("#") else [name]:
            if m not in out:
                out.append(m)
    return out


lines = [" ".join([tag, *members(tag)]) for tag in sorted(raw)]
dst = Path(__file__).resolve().parents[2] / "crates" / "sim" / "data" / "vanilla_entity_tags.txt"
dst.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
print(f"{len(lines)} 个标签，写到 {dst}")
