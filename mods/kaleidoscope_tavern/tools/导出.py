# 森罗酒馆（Kaleidoscope Tavern）的素材 → mods/kaleidoscope_tavern。用法：python -I 导出.py <资源库\kaleidoscope_tavern>（里面有 原始文件/*.jar、反编译源码/）
# - assets/、data/：方块状态、模型、贴图、声音、粒子、文字、掉落、合成、标签，命名空间照原模组
# - tables/blocks.json：方块表（类、属性、每个状态的外形和光照）和物品表；tables/recipes.json：酒桶、压榨桶、雪克杯的配方和喝酒的效果
# - tables/boxes.json：盒子模型和关键帧动画；src/resources.in：上面这些文件的清单
import collections, glob, gzip, json, math, os, re, shutil, sys, zipfile
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.realpath(__file__)))
# 下文会清空旧资源，拒绝在脱离所属模组的副本里运行。
if os.path.basename(os.path.dirname(os.getcwd())) != "kaleidoscope_tavern" or not os.path.isfile("../Cargo.toml"):
    sys.exit("导出脚本不在 kaleidoscope_tavern 模组目录下")
ENG = "../../../crates"
MOD = ".."
ID = "kaleidoscope_tavern"
NS = ID + ":"
VJAR = zipfile.ZipFile(os.path.expandvars(r"%USERPROFILE%/horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"))
JAR = zipfile.ZipFile(glob.glob(SRC + "/原始文件/*.jar")[0])
VN, JN = set(VJAR.namelist()), JAR.namelist()
def mini(v): return json.dumps(v, ensure_ascii=False, separators=(",", ":")).encode()
def js(p): return json.loads(JAR.read(p).decode("utf-8-sig"))
def short(s): return s.replace(NS, "").replace("minecraft:", "")
facts = json.load(gzip.open("../../../tools/食物导出/food_facts.json.gz", "rt", encoding="utf8"))
blocks = [b for b in facts["blocks"] if b["id"].startswith(NS)]
items = [i for i in facts["items"] if i["id"].startswith(NS)]
base = json.load(open(ENG + "/sim/data/rules.json", encoding="utf8"))
have, vtags = set(base["items"]), set(base["tags"])
# rules.json 里没有的（展示框这些）看引擎的名字表
have |= {l.split()[1] for l in open("../../../tools/食物导出/现有名字.txt", encoding="utf8") if l.strip()}
names = {short(b["id"]) for b in blocks} | {short(i["id"]) for i in items}
item_names = {short(i["id"]) for i in items}
out, missing = {}, collections.Counter()

# ---- 文字 ----
zh, en = js(f"assets/{ID}/lang/zh_cn.json"), js(f"assets/{ID}/lang/en_us.json")
out[f"assets/{ID}/lang/en_us.json"], out[f"assets/{ID}/lang/zh_cn.json"] = mini(en), mini(zh)
print("没译的", [k for k in en if k not in zh])

# ---- 外观 ----
done = set()
def split(ref): return ref.split(":", 1) if ":" in ref else ("minecraft", ref)
MOVED = {"block/chain": "block/iron_chain"}  # 26.3 改了名的贴图
def texture(ref):
    """要用的贴图带上；返回写进模型的名字。"""
    ns, t = split(ref)
    if ns == "minecraft": t = MOVED.get(t, t)
    p = f"assets/{ns}/textures/{t}.png"
    if ns == "minecraft":
        if p not in VN: missing["贴图 " + ref] += 1
        return "minecraft:" + t
    if p not in JN: missing["贴图 " + ref] += 1; return ref
    out[p] = JAR.read(p)
    if p + ".mcmeta" in JN: out[p + ".mcmeta"] = JAR.read(p + ".mcmeta")
    return ref
def tidy(j):
    for k in ("credit", "groups", "texture_size", "render_type", "format_version", "overrides"): j.pop(k, None)
    for e in j.get("elements", []):
        for k in ("name", "color", "uuid", "box_uv"): e.pop(k, None)
    if "textures" in j: j["textures"] = {k: v if v[0] == "#" else texture(v) for k, v in j["textures"].items()}
    if "parent" in j: model(j["parent"])
    return j
def model(ref):
    ns, p = split(ref)
    if ns != ID or p in done: return
    done.add(p); j = js(f"assets/{ID}/models/{p}.json")
    if j.get("loader") == "neoforge:separate_transforms":
        # 拿在手里是立体的，界面、展示框里是平的
        for k, v in j["perspectives"].items(): out[f"assets/{ID}/models/{p}__{k}.json"] = mini(tidy(v))
        out[f"assets/{ID}/models/{p}.json"] = mini(tidy(j["base"])); return
    assert "loader" not in j, p
    out[f"assets/{ID}/models/{p}.json"] = mini(tidy(j))
def refs(v):
    if isinstance(v, dict):
        if isinstance(v.get("model"), str): yield v["model"]
        for x in v.values(): yield from refs(x)
    elif isinstance(v, list):
        for x in v: yield from refs(x)
def blank(v):
    if isinstance(v, dict): return {k: "minecraft:block/air" if k == "model" else blank(x) for k, x in v.items()}
    return [blank(x) for x in v] if isinstance(v, list) else v
# RenderShape.INVISIBLE：方块本身不画，全靠方块实体
INVISIBLE = {"barrel", "chalkboard", "signature_cocktail"}
for b in blocks:
    n = short(b["id"]); p = f"assets/{ID}/blockstates/{n}.json"
    s = js(p)
    if n in INVISIBLE: s = blank(s)
    out[p] = mini(s)
    for m in refs(s): model(m)
def item_model(n):
    m = {"type": "minecraft:model", "model": NS + "item/" + n}
    # SignatureCocktailColor.Item：layer1 染成调出来的颜色
    if n == "signature_cocktail": m["tints"] = [{"type": "minecraft:constant", "value": -1}, {"type": "minecraft:constant", "value": 0x01FE01}]
    if n == "shaker": m = {"type": "minecraft:select", "property": "minecraft:display_context", "cases": [{"when": k, "model": {"type": "minecraft:model", "model": f"{NS}item/shaker__{k}"}} for k in ("gui", "fixed")], "fallback": m}
    return m
for i in items:
    n = short(i["id"])
    if f"assets/{ID}/models/item/{n}.json" not in JN: missing["物品模型 " + n] += 1; continue
    model(NS + "item/" + n)
    out[f"assets/{ID}/items/{n}.json"] = mini({"model": item_model(n)})
model(NS + "block/mixology/signature_cocktail")
for n in JN:
    if re.match(rf"assets/{ID}/textures/(mob_effect|entity|particle|gui/\w+\.png|block/\w+_juice_still)", n) and n.endswith((".png", ".mcmeta")): out[n] = JAR.read(n)
    if re.match(rf"assets/{ID}/(particles/\w+\.json|sounds/.+\.ogg)$", n): out[n] = JAR.read(n)
# 原模组借用原版粒子的四种：引擎里没有那几种，自己登记，图还是原版的
for n, t in {"spore_incense_large": ["minecraft:generic_0"], "sakura_incense_large": ["minecraft:cherry_0", "minecraft:cherry_1", "minecraft:cherry_2", "minecraft:cherry_3", "minecraft:cherry_4", "minecraft:cherry_5", "minecraft:cherry_6", "minecraft:cherry_7", "minecraft:cherry_8", "minecraft:cherry_9", "minecraft:cherry_10", "minecraft:cherry_11"], "water_tap_fall": ["minecraft:drip_fall"], "lava_tap_fall": ["minecraft:drip_fall"]}.items():
    out[f"assets/{ID}/particles/{n}.json"] = mini({"textures": t})
out[f"assets/{ID}/sounds.json"] = mini(js(f"assets/{ID}/sounds.json"))
# 液面（RenderUtils.renderSurface）：酒桶 16 宽、压榨桶 12 宽，贴图取左上角 size/16，水要染色
JUICES = ["grape_juice", "ice_grape_juice", "gold_grape_juice", "green_grape_juice", "sweet_berries_juice", "glow_berries_juice"]
for f, t in {"water": "minecraft:block/water_still", "lava": "minecraft:block/lava_still", **{f: f"{NS}block/{f}_still" for f in JUICES}}.items():
    for size in (16, 12):
        m = (16 - size) // 2
        face = {"uv": [0, 0, size, size], "texture": "#t"} | ({"tintindex": 0} if f == "water" else {})
        out[f"assets/{ID}/models/surface/{f}_{size}.json"] = mini({"textures": {"t": t, "particle": t}, "elements": [{"from": [m, 0, m], "to": [16 - m, 0, 16 - m], "faces": {"up": face}}]})

# ---- 盒子模型、关键帧动画（照食物导出里的写法） ----
def java(src):
    for path in glob.glob(src + "/**/*.java", recursive=True): yield os.path.basename(path)[:-5], open(path, encoding="utf8").read()
def java_boxes(src):
    res = {}
    for cls, t in java(src):
        m = re.search(r"LayerDefinition createBodyLayer\(\)\s*\{(.*?)return LayerDefinition\.create\(\w+,\s*(\d+),\s*(\d+)\)", t, re.S)
        if not m: continue
        body = m[1]; root = re.search(r"PartDefinition (\w+) = \w+\.getRoot\(\);", body)
        var_of = {root[1]: ""} if root else {}
        parts = []
        for s in re.finditer(r"(?:PartDefinition (\w+) = )?(\w+)\.addOrReplaceChild\(\s*\"(\w+)\",\s*(CubeListBuilder\.create\(\).*?),\s*(PartPose\.\w+(?:\([^)]*\))?)\s*\);", body, re.S):
            var, parent, name, cubes, pose = s.groups()
            boxes = []; u = v = 0; mirror = False
            for c in re.finditer(r"\.texOffs\((-?\d+),\s*(-?\d+)\)|\.mirror\((\w*)\)|\.addBox\(([^;]*?)\)(?=\s*(?:\.|,\s*PartPose|$))", cubes, re.S):
                if c[1] is not None: u, v = int(c[1]), int(c[2])
                elif c[3] is not None: mirror = c[3] != "false"
                else:
                    a = re.sub(r"^\s*\"\w+\",\s*", "", c[4])
                    g = re.search(r"new CubeDeformation\((-?[\d.]+)F?(?:,\s*(-?[\d.]+)F?,\s*(-?[\d.]+)F?)?\)", a)
                    infl = [float(g[1])] * 3 if g and not g[2] else ([float(g[1]), float(g[2]), float(g[3])] if g else [0.0] * 3)
                    nums = [float(x) for x in re.findall(r"-?\d+(?:\.\d+)?", re.sub(r"new CubeDeformation\([^)]*\)|CubeDeformation\.NONE", "", a))]
                    if len(nums) < 6: continue
                    boxes.append([u, v] + nums[:6] + [infl, mirror])
            pv = [float(x) for x in re.findall(r"-?\d+(?:\.\d+)?", pose)] if "(" in pose else []
            piv = pv[:3] if pose.startswith("PartPose.offset") else [0, 0, 0]
            rot = pv[3:6] if "offsetAndRotation" in pose else (pv[:3] if pose.startswith("PartPose.rotation") else [0, 0, 0])
            parts.append([name, var_of.get(parent, parent), piv + [0] * (3 - len(piv)), rot + [0] * (3 - len(rot)), boxes])
            if var: var_of[var] = name
        res[cls] = {"tex": [int(m[2]), int(m[3])], "parts": parts}
    return res
# {类名.字段名: {"len": 秒, "loop", "ch": [[部件, "rotation"|"position"|"scale", [[时刻, [x, y, z], 0 线性 1 CATMULLROM]…]]]}}，
# 数值照 KeyframeAnimations：degreeVec 换弧度，posVec 的 y 取反，scaleVec 减 1
def java_anims(src):
    res, num = {}, r"(-?[\d.]+)F?"
    for cls, t in java(src):
        if "AnimationDefinition" not in t: continue
        for d in re.finditer(r"AnimationDefinition (\w+) = Builder\.withLength\(" + num + r"\)(.*?)\.build\(\);", t, re.S):
            chans = []
            for c in re.finditer(r"\.addAnimation\(\s*\"(\w+)\",\s*new AnimationChannel\(\s*Targets\.(\w+),\s*new Keyframe\[\]\s*\{(.*?)\}\s*\)\s*\)", d[3], re.S):
                keys = []
                for k in re.finditer(r"new Keyframe\(\s*" + num + r",\s*KeyframeAnimations\.(\w+)\(\s*" + num + r",\s*" + num + r",\s*" + num + r"\),\s*Interpolations\.(\w+)\)", c[3]):
                    x, y, z = float(k[3]), float(k[4]), float(k[5])
                    v = [math.radians(x), math.radians(y), math.radians(z)] if k[2] == "degreeVec" else [x, -y, z] if k[2] == "posVec" else [x - 1, y - 1, z - 1]
                    keys.append([float(k[1]), [round(a, 6) for a in v], 1 if k[6] == "CATMULLROM" else 0])
                chans.append([c[1], c[2].lower(), keys])
            res[f"{cls}.{d[1]}"] = {"len": float(d[2]), "loop": ".looping()" in d[3], "ch": chans}
    return res
J = SRC + "/反编译源码"
BOXES, ANIMS = java_boxes(J), java_anims(J)
out["tables/boxes.json"] = mini({"boxes": BOXES, "anims": ANIMS})
print("盒子", {k: sum(len(p[4]) for p in v["parts"]) for k, v in BOXES.items()}, "动画", {k: len(v["ch"]) for k, v in ANIMS.items()})

# ---- 方块 ----
shapes = []
def shape(bs):
    bs = [[round(v, 5) for v in b] for b in bs]
    if bs not in shapes: shapes.append(bs)
    return shapes.index(bs)
def clss(l): return [n for n in (c.split(".")[-1].split("$")[-1] for c in l) if not n.isdigit()]
rows, total = [], 0
for b in blocks:
    props = []
    for p in b["properties"]:
        d = b["default"][p["name"]]; props.append([p["name"], [d] + [x for x in p["values"] if x != d]])
    byprops = {tuple(sorted(x["props"].items())): x for x in b["states"]}
    def each(i, cur):
        if i == len(props): yield dict(cur); return
        for v in props[i][1]: yield from each(i + 1, cur + [(props[i][0], v)])
    states = []
    for st in each(0, []):
        x = byprops[tuple(sorted(st.items()))]
        states.append([shape(x["collision"]), shape(x["outline"]), x["light"], int(x["occludes"])])
    total += len(states)
    if len({tuple(s) for s in states}) == 1: states = states[:1]
    k = next(i for i, c in enumerate(b["classes"]) if c.startswith("net.minecraft.world."))
    rows.append(dict(name=short(b["id"]), classes=clss(b["classes"][:k]), vanilla=clss(b["classes"][k:]), props=props, states=states, hardness=b["destroy_time"],
        resistance=b["explosion_resistance"], sound=short(b["sound"]), color=b["map_color"], tool=b["requires_tool"], lava=b["ignited_by_lava"], instrument=b["instrument"]))

# ---- 物品，按创造栏的次序 ----
tabs = [t for t in facts["tabs"] if t["id"].startswith(NS)]
byid = {i["id"]: i for i in items}
block_ids = {b["id"] for b in blocks}
def item(rid, tab):
    i = byid[rid]; c = i["components"] if isinstance(i["components"], dict) else {}
    r = {"name": short(rid), "classes": clss(k for k in i["classes"] if "kaleidoscope" in k), "tab": tab}
    if i.get("block") in block_ids: r["block"] = short(i["block"])
    if (m := c.get("minecraft:max_stack_size", 64)) != 64: r["stack"] = m
    if i.get("remainder"): r["left"] = i["remainder"]
    f = c.get("minecraft:food")
    if f:
        assert not f.get("using_converts_to"), rid
        if f.get("effects"): r["effects"] = [[short(e["effect"]["id"]), e["effect"].get("duration", 0), e["effect"].get("amplifier", 0), e.get("probability", 1.0)] for e in f["effects"]]
        r["food"] = [f["nutrition"], f["saturation"], bool(f.get("can_always_eat")), f.get("eat_seconds", 1.6)]
    return r
order, seen = [], set()
for k, t in enumerate(tabs):
    for i in t["items"]:
        if i["id"] in byid and i["id"] not in seen: seen.add(i["id"]); order.append(item(i["id"], k))
order += [item(i, None) for i in byid if i not in seen]
out["tables/blocks.json"] = mini(dict(shapes=shapes, blocks=rows, items=order, tabs=[[short(t["id"]), short(t["icon"])] for t in tabs]))

# ---- 标签 ----
def real(v):
    v = v if isinstance(v, str) else v["id"]
    return v[0] == "#" or (short(v) in names if v.startswith(NS) else v.startswith("minecraft:") and v[10:] in have)
tags = {}
for p in JN:
    if not re.match(r"data/(kaleidoscope_tavern|c|minecraft)/tags/(item|block)/(.+)\.json$", p): continue
    j = js(p); j["values"] = [v for v in j["values"] if real(v)]; tags[p] = j
itags = {f"{m[1]}:{m[2]}" for p in tags if (m := re.match(r"data/(\w+)/tags/item/(.+)\.json$", p))}
for p, j in tags.items():
    # 空的也要写：别的标签引用着它，缺了那一个整个不加载
    if j["values"] or p.startswith(f"data/{ID}/"): out[p] = mini(j)

# ---- 配方 ----
def vanilla(t):
    p = f"data/minecraft/tags/item/{t}.json"
    if p not in VN: return []
    l = []
    for v in json.loads(VJAR.read(p))["values"]:
        v = v if isinstance(v, str) else v["id"]
        l += vanilla(short(v[1:])) if v[0] == "#" else [v]
    return l
# 引擎还没有的原料换成有的（和食物导出一样）；水瓶在引擎里叫这个
SWAP = {"chain": "iron_chain", "potion": "farmers_dislikes:water_bottle", "glowstone_dust": "torch", "blaze_powder": "torch"}
def ing(v):
    if isinstance(v, list): return [x for x in map(ing, v) if x] or None
    if "tag" in v:
        if v["tag"] in itags or short(v["tag"]) in vtags: return "#" + v["tag"]
        if l := [x for x in vanilla(short(v["tag"])) if short(x) in have]: return l
        # NeoForge 自带的 c: 标签
        k = v["tag"].split(":")[1]
        if v["tag"].startswith("c:") and (l := {"ingots/iron": ["minecraft:iron_ingot"], "ingots/gold": ["minecraft:gold_ingot"], "ingots/copper": ["minecraft:copper_ingot"], "nuggets/iron": ["minecraft:iron_nugget"],
            "nuggets/gold": ["minecraft:gold_nugget"], "rods/wooden": ["minecraft:stick"], "dusts/glowstone": ["minecraft:glowstone_dust"], "dusts/redstone": ["minecraft:redstone"], "glass_blocks/colorless": ["minecraft:glass"],
            "crops/wheat": ["minecraft:wheat"], "crops/sugar_cane": ["minecraft:sugar_cane"], "leathers": ["minecraft:leather"], "strings": ["minecraft:string"]}.get(k)): return l
        if k == "glass_panes": return ["minecraft:" + n for n in sorted(have) if n.endswith("glass_pane")]
        if k.startswith("dyes/"): return [f"minecraft:{k[5:]}_dye"]
        missing["标签 " + v["tag"]] += 1; return None
    n = v["item"]
    if n.startswith(NS): return n if short(n) in names else None
    k = SWAP.get(short(n), short(n))
    if ":" in k: return k
    if k in have: return "minecraft:" + k
    missing["原料 " + n] += 1; return None
rules, count = {"barrel": [], "pressing_tub": [], "shaker": []}, collections.Counter()
for p in sorted(JN):
    if not re.match(rf"data/{ID}/recipe/.*\.json$", p): continue
    j = js(p); t = j["type"]
    if t.startswith(NS):
        k = short(t)
        extra = set(j) - {"type", "ingredients", "ingredient", "fluid", "fluid_amount", "carrier", "result", "unit_time", "category", "group"}
        assert not extra, (p, extra)
        ins = [ing(x) for x in j.get("ingredients", [j["ingredient"]] if "ingredient" in j else [])]
        if None in ins: missing["配方 " + p] += 1; continue
        if k == "barrel": rules[k].append([ins, j["fluid"], ing(j["carrier"]), j["result"]["id"], j["result"].get("count", 1), j.get("unit_time", 2400)])
        elif k == "pressing_tub": rules[k].append([ins[0], j["fluid"], j.get("fluid_amount", 125)])
        else: rules[k].append([ins, j["result"]["id"], j["result"].get("count", 1)])
        continue
    if "key" in j: j["key"] = {a: ing(b) for a, b in j["key"].items()}; ok = None not in j["key"].values()
    else: j["ingredients"] = [ing(x) for x in j["ingredients"]]; ok = None not in j["ingredients"]
    if ok: out[p] = mini(j); count[t] += 1
# 喝酒的效果：[效果, 秒, 等级, 概率]，按酿造等级 1..6 各一组
rules["drinks"] = {}
for p in sorted(JN):
    if re.match(rf"data/{ID}/datamap/drink_effect/\w+\.json$", p):
        j = js(p); rules["drinks"][short(j["item"])] = [[[short(e["effect"]), e["duration"], e.get("amplifier", 0), e.get("probability", 1.0)] for e in l] for l in j["effects"]]
out["tables/recipes.json"] = mini(rules)

# ---- 掉落、堆肥、燃料 ----
def loot(v):
    """战利品表换成 26.3 的写法。"""
    if isinstance(v, list): return [loot(x) for x in v]
    if not isinstance(v, dict): return v
    v = {k: loot(x) if k not in ("conditions", "functions") else x for k, x in v.items()}
    if l := v.pop("conditions", None):
        assert all(c["condition"] == "minecraft:survives_explosion" for c in l), l
        v["condition"] = {"type": "minecraft:survives_explosion"}
    if l := v.pop("functions", None): v["modifier"] = [{"type": f["function"]} | {k: x for k, x in f.items() if k != "function"} for f in l]
    return v
for p in JN:
    m = re.match(rf"data/{ID}/loot_table/blocks/(\w+)\.json$", p)
    if not m or m[1] == "water_bottle": continue  # 水瓶在 blocks.rs 里给（这边的水瓶不是 minecraft:potion）
    j = js(p)
    # 葡萄多掉青葡萄那一池（三成）方块表里表示不了，在 grapes.rs 里给
    j["pools"] = [q for q in j["pools"] if not any(c["condition"] == "minecraft:random_chance" for c in q.get("conditions", []))]
    for q in j["pools"]:
        for e in q["entries"]:
            n = e["name"]
            if not (short(n) in (item_names if n.startswith(NS) else have)): missing["掉落 " + n] += 1
    out[p] = mini(loot(j))
for k in ("compostables", "furnace_fuels"):
    p = f"data/neoforge/data_maps/item/{k}.json"
    j = js(p); j["values"] = {a: b for a, b in j["values"].items() if real(a)}; j.pop("remove", None)
    out[p] = mini(j)

for d in ("assets", "data", "tables"): shutil.rmtree(f"{MOD}/{d}", ignore_errors=True)
os.makedirs(MOD + "/src", exist_ok=True)
for k, v in out.items():
    os.makedirs(os.path.dirname(f"{MOD}/{k}"), exist_ok=True)
    open(f"{MOD}/{k}", "wb").write(v)
with open(f"{MOD}/src/resources.in", "w", encoding="utf8", newline="\n") as f:
    f.write("[\n" + "".join(f'    ("{k}", include_bytes!("../{k}")),\n' for k in sorted(out) if not k.startswith("tables/")) + "]\n")
print("方块", len(blocks), "状态", total, "外形", len(shapes), "物品", len(order), "文件", len(out), "字节", sum(map(len, out.values())))
print("合成", dict(count), {k: len(v) for k, v in rules.items()})
print("缺的", dict(missing))
