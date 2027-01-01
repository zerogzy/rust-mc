"""导出原版 26.3 能学会的配方 crates/sim/data/vanilla_recipes.txt（openspec 变更 commands-items，design.md D11）。

用法：python tools/命令导出/recipes.py <26.3.jar>

每行：配方名 几条显示 [合成出来的物品 [材料;材料…]]。不带 `minecraft:`；只有工作台的配方写后两样。
材料一格一份，能用几种物品的用 `|` 隔开，标签换成里面的物品；个数不固定的（`material_count`）不写材料。
特殊配方（`Recipe.isSpecial`：`crafting_special_*`、`crafting_decorated_pot`、`brewing`）学不会，不写。

另写一份烧炼配方的经验 crates/sim/data/vanilla_cooking.txt（openspec 变更 experience-orbs，design.md D7），每行：
配方名 炉子 原料|原料… 成品 经验。烧炼的 #标签 留到运行时和烧炼规则一起展开。
"""
import json
import sys
import zipfile
from pathlib import Path

if len(sys.argv) != 2 or not Path(sys.argv[1]).is_file():
    sys.exit("用法：python tools/命令导出/recipes.py <26.3.jar>")

CRAFTING = {"crafting_shaped", "crafting_shapeless", "crafting_transmute", "crafting_dye", "crafting_imbue"}
OTHER = {"stonecutting", "smelting", "blasting", "smoking", "campfire_cooking", "smithing_trim", "smithing_transform"}
COOKING = {"smelting": "furnace", "blasting": "blast_furnace", "smoking": "smoker", "campfire_cooking": "campfire"}
PREFIX = "data/minecraft/recipe/"


def short(name):
    if not name.startswith("minecraft:"):
        sys.exit(f"{name} 不是原版的名字")
    return name.removeprefix("minecraft:")


def shows(r):
    """`TransmuteRecipe.display`：材料能放几个就有几条，别的配方都是一条。"""
    n = r.get("material_count", 1)
    if isinstance(n, int):
        return 1
    return n.get("max", 8) - n.get("min", 1) + 1


def items(jar, t):
    """一份材料能用的物品：名字、`#标签`，或者一列。"""
    if isinstance(t, list):
        return [i for one in t for i in items(jar, one)]
    if not t.startswith("#"):
        return [short(t)]
    tag = json.loads(jar.read(f"data/minecraft/tags/item/{short(t[1:])}.json"))
    return [i for one in tag["values"] for i in items(jar, one)]


def grid(r):
    """合成格里的每一份材料；个数不固定的是 None。"""
    kind = short(r["type"])
    if kind == "crafting_shaped":
        return [r["key"][c] for row in r["pattern"] for c in row if c != " "]
    if kind == "crafting_shapeless":
        return r["ingredients"]
    return None


lines = []
cooking = []
special = 0
with zipfile.ZipFile(sys.argv[1]) as jar:
    for file in sorted(jar.namelist()):
        if not (file.startswith(PREFIX) and file.endswith(".json")):
            continue
        name = file.removeprefix(PREFIX).removesuffix(".json")
        r = json.loads(jar.read(file))
        kind = short(r["type"])
        if kind.startswith("crafting_special_") or kind in ("crafting_decorated_pot", "brewing"):
            special += 1
        elif kind in CRAFTING:
            # 复制地图的产物是空的：和放进去的是同一种，不写
            made = [short(r["result"]["id"])] if r["result"] else []
            need = grid(r)
            if made and need:
                made.append(";".join("|".join(dict.fromkeys(items(jar, t))) for t in need))
            lines.append(" ".join([name, str(shows(r)), *made]))
        elif kind in OTHER:
            lines.append(f"{name} 1")
            if kind in COOKING:
                raw = r.get("ingredient")
                ingredients = raw if isinstance(raw, list) else [raw]
                if not ingredients or not all(isinstance(t, str) and t.lstrip("#") for t in ingredients):
                    sys.exit(f"{file} 的烧炼原料无效：{raw!r}")
                result = r.get("result")
                if not isinstance(result, dict) or not isinstance(result.get("id"), str) or not result["id"]:
                    sys.exit(f"{file} 的烧炼产物无效：{result!r}")
                xp = r.get("experience")
                if type(xp) not in (int, float) or not 0 <= xp < 2**31 - 1:
                    sys.exit(f"{file} 的烧炼经验无效：{xp!r}")
                need = "|".join("#" + short(t[1:]) if t.startswith("#") else short(t) for t in ingredients)
                cooking.append(f"{name} {COOKING[kind]} {need} {short(r['result']['id'])} {r['experience']}")
        else:
            sys.exit(f"{file} 是没见过的种类 {kind}")
if len(lines) < 1700 or special < 280 or len(cooking) < 116:
    sys.exit(f"只有 {len(lines)} 个配方、{special} 个特殊的、{len(cooking)} 个烧炼的：这不是 26.3 的 jar")
data = Path(__file__).resolve().parents[2] / "crates/sim/data"
for name, out in (("vanilla_recipes.txt", lines), ("vanilla_cooking.txt", cooking)):
    (data / name).write_text("".join(l + "\n" for l in out), encoding="utf-8", newline="\n")
    print("写好", name, len(out), "行")
print("特殊的", special, "个，不写")
