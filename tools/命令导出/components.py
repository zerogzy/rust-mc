"""导出原版 26.3 的物品组件 crates/sim/data/vanilla_components.txt（openspec 变更 commands-items，design.md D2、D3）。

用法：python tools/命令导出/components.py <26.3.jar> <原版源码-26.3 目录> <数据生成的输出目录>
第三个参数是官方数据生成跑出来的（JDK 25，类路径是 26.3.jar 加 libraries 里的全部 jar）：
  java -cp … net.minecraft.data.Main --reports --output <目录>

每行用制表符分开：
  `component` 名字…            能写在命令里的组件
  `predicate` 名字…            `~` 用的谓词
  `enchantment` 名字…          附魔
  `common` 组件 值             每种物品都有的默认组件，值是 json
  `item` 组件 值 物品…         这些物品的默认组件是这个值（盖过 common）
名字不带 `minecraft:`。`item_model`、`item_name` 按物品 id 就能算出来，不写；哪种物品不合规律就非 0 退出。
"""
import json
import re
import sys
import zipfile
from collections import Counter, defaultdict
from pathlib import Path

if len(sys.argv) != 4:
    sys.exit("用法：python tools/命令导出/components.py <26.3.jar> <原版源码-26.3 目录> <数据生成的输出目录>")
files = zipfile.ZipFile(sys.argv[1]).namelist()
source = Path(sys.argv[2]) / "net/minecraft/core/component/DataComponents.java"
reports = Path(sys.argv[3]) / "reports"
for p in (source, reports / "registries.json"):
    if not p.is_file():
        sys.exit(f"没有 {p}")


def short(name):
    if not name.startswith("minecraft:"):
        sys.exit(f"{name} 不是原版的名字")
    return name.removeprefix("minecraft:")


registries = json.loads((reports / "registries.json").read_text(encoding="utf-8"))
names = {short(k) for k in registries["minecraft:data_component_type"]["entries"]}
predicates = sorted(short(k) for k in registries["minecraft:data_component_predicate_type"]["entries"])
enchantments = sorted(m[1] for f in files if (m := re.fullmatch(r"data/minecraft/enchantment/(.+)\.json", f)))

# 没有 `persistent` 的组件不能写在命令里（DataComponentType.isTransient）
calls = re.findall(r'register\(\s*"([a-z0-9_/]+)"(.*?)\);', source.read_text(encoding="utf-8"), re.S)
if {c[0] for c in calls} != names:
    sys.exit(f"源码里的组件和注册表对不上：{sorted({c[0] for c in calls} ^ names)}")
components = sorted(c[0] for c in calls if ".persistent(" in c[1])

items = {}
for f in sorted((reports / "minecraft/components/item").glob("*.json")):
    d = json.loads(f.read_text(encoding="utf-8"))
    items[f.stem] = {short(k): v for k, v in d["components"].items()}
for name, d in items.items():
    if d.pop("item_model", None) != f"minecraft:{name}":
        sys.exit(f"{name} 的 item_model 不是它自己")
    if d.pop("item_name", None) not in ({"translate": f"item.minecraft.{name}"}, {"translate": f"block.minecraft.{name}"}):
        sys.exit(f"{name} 的 item_name 不是它自己的语言键")

for what, got, least in [("组件", components, 110), ("谓词", predicates, 15), ("附魔", enchantments, 43), ("物品", items, 1600)]:
    if len(got) < least:
        sys.exit(f"{what}只有 {len(got)} 个，至少该有 {least} 个：jar、源码或报告的写法和脚本对不上")
    print(what, len(got))


def text(v):
    return json.dumps(v, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


by = defaultdict(lambda: defaultdict(list))
for name, d in items.items():
    for k, v in d.items():
        by[k][text(v)].append(name)
lines = [["component", *components], ["predicate", *predicates], ["enchantment", *enchantments]]
for k in sorted(by):
    # 每种物品都有的，最常见的值写成 common
    skip = None
    if sum(map(len, by[k].values())) == len(items):
        skip = Counter({v: len(l) for v, l in by[k].items()}).most_common(1)[0][0]
        lines.append(["common", k, skip])
    lines += [["item", k, v, *l] for v, l in sorted(by[k].items()) if v != skip]
if any("\t" in w or "\n" in w for l in lines for w in l):
    sys.exit("有一项里带制表符或换行，写不进去")
dst = Path(__file__).resolve().parents[2] / "crates/sim/data/vanilla_components.txt"
dst.write_text("".join("\t".join(l) + "\n" for l in lines), encoding="utf-8", newline="\n")
print("写好", dst.name, dst.stat().st_size, "字节")
