# 把 jar 里的配方、掉落表、物品标签压成一份 rules.json（只留引擎里有的东西）。由 导出.sh 调用。
import sys, json, zipfile, re, struct
from pathlib import Path
jar, blk, items_txt, out = sys.argv[1:5]
z = zipfile.ZipFile(jar)
names = z.namelist()
def short(s): return s.replace("minecraft:", "")
def load(p): return json.loads(z.read(p))

items, remain, fuel, compost = [], {}, {}, {}
fuel_sources = {}
time = {}
for n in names:
    m = re.match(r"data/minecraft/context_int_provider/cooking/(time_\w+)\.json", n)
    if m: time[m[1]] = load(n)["left"]
chance = {"always_add_one": 100, "low": 30, "low_medium": 50, "medium": 65, "medium_high": 85}
for l in open(items_txt, encoding="utf8"):
    n, r, f, c = l.rstrip("\n").split("\t")
    items.append(n)
    if r != "-": remain[n] = r
    if m := re.search(r"cooking/(time_\w+)", f):
        fuel[n] = time[m[1]]
        fuel_sources.setdefault(m[1], []).append(n)
    if m := re.search(r"compostable/(\w+)", c): compost[n] = chance[m[1]]
have = set(items)

tags = {}
def tag(n):
    if n in tags: return tags[n]
    tags[n] = r = []
    for v in load(f"data/minecraft/tags/item/{n}.json")["values"]:
        v = short(v if isinstance(v, str) else v["id"])
        for x in (tag(v[1:]) if v[0] == "#" else [v]):
            if x in have and x not in r: r.append(x)
    return r

def ing(v):
    """原料 → 'a|b' 或 '#标签'；一个都没有返回 None"""
    if isinstance(v, list):
        l = [x for x in map(ing, v) if x]
        return "|".join(l) if l else None
    v = short(v)
    if v[0] == "#": return v if tag(v[1:]) else None
    return v if v in have else None

shaped, loose, trans, smelt, camp, cut = [], [], [], [], [], []
ids = {k: [] for k in ("shaped", "loose", "transmute", "smelt", "campfire", "cut")}
fast = {}
skipped = []
for n in sorted(names):
    if not re.match(r"data/minecraft/recipe/.*\.json$", n): continue
    j = load(n)
    name = n.removeprefix("data/minecraft/recipe/").removesuffix(".json")
    t = short(j["type"])
    res = j.get("result", {})
    o, k = short(res.get("id", "")), res.get("count", 1)
    book = [j.get("category", "misc"), j.get("group", "")]  # 配方书的页签和合并组
    if o not in have or res.get("components"): continue
    if t == "crafting_shaped":
        key = {a: ing(b) for a, b in j["key"].items()}
        if None in key.values(): skipped.append((o, j["key"])); continue
        pat = j["pattern"]
        shaped.append([len(pat[0]), [key.get(c, "") for row in pat for c in row], o, k] + book)
        ids["shaped"].append(name)
    elif t == "crafting_shapeless":
        l = [ing(x) for x in j["ingredients"]]
        if None in l: skipped.append((o, j["ingredients"])); continue
        loose.append([l, o, k] + book)
        ids["loose"].append(name)
    elif t == "crafting_transmute":
        a, b = ing(j["input"]), ing(j["material"])
        if a and b:
            trans.append([a, b, o] + book)
            ids["transmute"].append(name)
    elif t in ("blasting", "smoking"):
        a = ing(j["ingredient"])
        if a:
            if isinstance(j["ingredient"], list): a = "|".join(map(short, j["ingredient"]))
            fast[name] = ["blast_furnace" if t == "blasting" else "smoker", a, o, j["cookingtime"]] + book
    elif t in ("smelting", "campfire_cooking"):
        a = ing(j["ingredient"])
        # 一列物品里有引擎的，就整列照写：没有的读的时候略过，模组补上（盔甲）以后就能烧
        if a and isinstance(j["ingredient"], list): a = "|".join(map(short, j["ingredient"]))
        if a:
            (smelt if t == "smelting" else camp).append([a, o, j["cookingtime"]] + book)
            ids["smelt" if t == "smelting" else "campfire"].append(name)
    elif t == "stonecutting":
        a = ing(j["ingredient"])
        if a:
            cut.append([a, o, k])
            ids["cut"].append(name)
# 世界数据包按资源名覆盖。各列顺序和 rules.json 对应，无覆盖时无需读这份表。
Path(out).with_name("recipe_ids.json").write_text(json.dumps(ids, separators=(",", ":")), encoding="utf8")
Path(out).with_name("cooking_sources.json").write_text(json.dumps({"fast": fast, "fuel": fuel_sources}, separators=(",", ":")), encoding="utf8")
print("缺原料做不了：", " ".join(sorted({o for o, _ in skipped})))

# ---- 掉落 ----
def cond(c):
    if isinstance(c, str):
        return {"minecraft:tool/can_shear": "shears", "minecraft:tool/can_silk_touch": False}[c]
    t = short(c["type"])
    if t in ("all_of", "any_of"):
        a = t == "all_of"
        l = [cond(x) for x in c["terms"]]
        if (not a) in l: return not a
        l = [x for x in l if x is not a]
        return a if not l else l[0] if len(l) == 1 else {"all" if a else "any": l}
    if t == "inverted":
        x = cond(c["term"])
        return (not x) if isinstance(x, bool) else {"not": x}
    if t == "match_block": return {"block": short(c["blocks"]) if isinstance(c["blocks"], str) else [short(x) for x in c["blocks"]], "state": c.get("state", {})}
    if t == "location_check":
        b = c["predicate"]["block"]
        return {"dy": c.get("offsetY", 0), "block": short(b["blocks"]), "state": b.get("state", {})}
    if t == "table_bonus": return {"chance": c["chances"][0]}
    if t == "random_chance": return {"chance": c["chance"]}
    if t == "match_tool": return "pickaxe"
    return True  # survives_explosion（TNT 不减掉落）、entity_properties
def num(n):
    if isinstance(n, (int, float)): return int(n)
    t = short(n.get("type", "uniform"))
    return ["u", n["min"], n["max"]] if t == "uniform" else ["b", n["n"], n["p"]]
def mods(o):
    m = o.get("modifier", [])
    r = []
    for f in m if isinstance(m, list) else [m]:
        t, c = short(f["type"]), cond(f["condition"]) if "condition" in f else True
        if c is False: continue
        if t == "set_count": x = ["add" if f.get("add") else "set", num(f["count"])]
        elif t == "apply_bonus" and f["formula"].endswith("binomial_with_bonus_count"): x = ["add", ["b", f["parameters"]["extra"], f["parameters"]["probability"]]]
        elif t == "limit_count": x = ["max", f["limit"].get("max", 64) if isinstance(f["limit"], dict) else f["limit"]]
        else: continue
        r.append(x + [c] if c is not True else x)
    return r
def entry(e, extra):
    c = cond(e["condition"]) if "condition" in e else True
    if c is False: return None
    t = short(e["type"])
    if t == "alternatives":
        l = [x for x in (entry(q, extra) for q in e["children"]) if x]
        r = {"alt": l}
        if not l: return None
    elif t == "item":
        n = short(e["name"])
        r = {"item": n if n in have else None}
        f = mods(e) + extra
        if f: r["mod"] = f
    else: return None
    if c is not True: r["if"] = c
    return r
d = open(blk, "rb").read()
loot = {}
blocks = {}
for n in names:
    m = re.match(r"assets/minecraft/blockstates/(\w+)\.json$", n)
    if not m: continue
    b = m[1]
    if struct.pack("<H", len(b)) + b.encode() not in d: continue
    p = f"data/minecraft/loot_table/blocks/{b}.json"
    if p not in names: continue
    j = load(p)
    pools = []
    for q in j.get("pools", []):
        c = cond(q["condition"]) if "condition" in q else True
        if c is False: continue
        l = [x for x in (entry(e, mods(q) + mods(j)) for e in q["entries"]) if x]
        if not l: continue
        r = {"e": l}
        if q.get("rolls", 1) != 1: r["n"] = num(q["rolls"])
        if c is not True: r["if"] = c
        pools.append(r)
    if pools == [{"e": [{"item": b}]}]: loot[b] = 1
    elif pools: loot[b] = pools

# ---- 斧头：去皮、刮铜锈、刮蜡 ----
axe = {}
for e in load("data/minecraft/block_transformer/axe.json"):
    for r in e["block_state_provider"]["rules"]:
        a = r["if_true"].get("blocks")
        b = r["then"].get("source", r["then"])
        b = b.get("id") if isinstance(b, dict) else b
        for x in a if isinstance(a, list) else [a]:
            if x: axe[short(x)] = [short(b), short(e["sound"])]
for t in ("planks", "logs", "shovels", "pickaxes", "axes", "hoes", "swords", "dyes", "wool", "shulker_boxes", "bookshelf_books", "furnace_fuel_bottom_takeable"): tag(t)
used = {x[1:] for l in [shaped, loose, trans, smelt, camp, cut] for x in re.findall(r"#[a-z_/]+", json.dumps(l))} | {"dyes", "wool", "shulker_boxes", "bookshelf_books"}
json.dump({"items": items, "remain": remain, "fuel": fuel, "compost": compost, "tags": {k: v for k, v in tags.items() if k in used},
    "shaped": shaped, "loose": loose, "transmute": trans, "smelt": smelt, "campfire": camp, "cut": cut, "loot": loot, "axe": axe},
    open(out, "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
print("有序", len(shaped), "无序", len(loose), "染色", len(trans), "烧", len(smelt), "切石", len(cut), "掉落", len(loot), "去皮", len(axe))
