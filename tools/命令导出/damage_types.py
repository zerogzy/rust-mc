"""导出原版 26.3 的伤害种类 crates/sim/data/vanilla_damage_types.txt（openspec 变更 commands-entity-actions，design.md D1）。

用法：python tools/命令导出/damage_types.py <26.3.jar>
每行 `名字 message_id exhaustion scaling effects 死亡消息的种类 标签,标签,…`，名字和标签不带 `minecraft:`，没有标签写 `-`。
标签里套的标签展开。个数不对、标签里有不认识的种类时非 0 退出。
"""
import json
import re
import sys
import zipfile
from pathlib import Path

if len(sys.argv) != 2:
    sys.exit("用法：python tools/命令导出/damage_types.py <26.3.jar>")
jar = zipfile.ZipFile(sys.argv[1])


def read(folder):
    pat = re.compile(re.escape(f"data/minecraft/{folder}/") + r"(.+)\.json")
    return {m[1]: json.loads(jar.read(f)) for f in jar.namelist() if (m := pat.fullmatch(f))}


types = read("damage_type")
tags = read("tags/damage_type")
if len(types) != 51 or len(tags) < 30:
    sys.exit(f"有 {len(types)} 种、{len(tags)} 个标签，应该是 51 种、30 个以上：jar 不是 26.3")


def members(tag, seen=()):
    if tag in seen:
        sys.exit(f"标签 {tag} 绕回自己")
    if tag not in tags:
        sys.exit(f"没有标签 {tag}")
    out = set()
    for v in tags[tag]["values"]:
        v = v if isinstance(v, str) else v["id"]
        name = v.removeprefix("#").removeprefix("minecraft:")
        if v.startswith("#"):
            out |= members(name, (*seen, tag))
        elif name in types:
            out.add(name)
        else:
            sys.exit(f"标签 {tag} 里的 {v} 不是伤害种类")
    return out


of = {t: members(t) for t in tags}
lines = []
for name, d in sorted(types.items()):
    mine = ",".join(sorted(t for t in tags if name in of[t])) or "-"
    fields = [name, d["message_id"], d["exhaustion"], d["scaling"], d.get("effects", "hurt"), d.get("death_message_type", "default"), mine]
    lines.append(" ".join(map(str, fields)))
dst = Path(__file__).resolve().parents[2] / "crates" / "sim" / "data" / "vanilla_damage_types.txt"
dst.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
print(len(lines))
