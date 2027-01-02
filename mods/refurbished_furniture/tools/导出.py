# 重制版家具模组的素材 → mods/refurbished_furniture。用法：python -I 导出.py <资源库\furniture_refurbished>
# - assets/、data/：方块状态、模型、贴图、声音、文字、掉落、合成、标签，命名空间照原模组
# - tables/blocks.json：方块表（类、属性、每个状态的外形和光照）；tables/recipes.json：工作站、烤箱、切菜板这些自己的配方
# - tables/mats.json：门垫的预设图；src/resources.in：上面这些文件的清单
# MrCrayfish 的代码是 MIT，素材保留所有权利：只自己用，发布前必须拿到授权或换掉。中文来自 CFPA（CC BY-NC-SA）。
import collections, glob, io, json, os, re, shutil, sys
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.realpath(__file__)))
# 下文会清空旧资源，拒绝在脱离所属模组的副本里运行。
if os.path.basename(os.path.dirname(os.getcwd())) != "refurbished_furniture" or not os.path.isfile("../Cargo.toml"):
    sys.exit("导出脚本不在 refurbished_furniture 模组目录下")
from PIL import Image
ENG = "../../../crates"
MOD = ".."
R = SRC + "/源码/common/src/main/resources/assets/refurbished_furniture"
G = SRC + "/源码/neoforge/src/generated/resources"
GA = G + "/assets/refurbished_furniture"
J = SRC + "/源码/common/src/main/java/com/mrcrayfish/furniture/refurbished"
ID = "refurbished_furniture"
NS = ID + ":"
def text(p): return open(p, encoding="utf8").read()
def load(p): return json.loads(text(p))
def mini(v): return json.dumps(v, ensure_ascii=False, separators=(",", ":")).encode()
def short(s): return s.replace(NS, "").replace("minecraft:", "")
skip = lambda n: n.startswith(("crimson_", "warped_"))
facts = load(G + "/horizon_facts.json")
blocks = [b for b in facts["blocks"] if not skip(short(b["id"]))]
items = [i for i in facts["items"] if not skip(short(i["id"]))]
have = set(load(ENG + "/sim/data/rules.json")["items"])
names = {short(b["id"]) for b in blocks} | {short(i["id"]) for i in items}
assert not names & have, names & have
out = {}  # 模组目录里的文件

# ---- 文字 ----
zh, en = load(SRC + "/汉化/zh_cn-base.json"), load(SRC + "/汉化/en_us.json")
WOOD2 = {"oak": "橡木", "pale_oak": "苍白橡木"}
for e in load(SRC + "/汉化/zh_cn-composition.json")["entries"]:
    ps = [dict(p) for p in e["parameters"]]
    if len(ps) == 1 and "oak" in ps[0]: ps[0]["pale_oak"] = "苍白橡" if "橡木" not in ps[0]["oak"] else "苍白橡木"
    def walk(k, v, rest):
        if not rest: zh.setdefault(k, v); return
        for a, b in rest[0][1].items(): walk(k.replace("{%d}" % rest[0][0], a), v.replace("{%d}" % rest[0][0], b), rest[1:])
    for k, v in e["templates"].items(): walk(k, v, list(enumerate(ps)))
for k in list(zh):  # 汉化比苍白橡木早，照深色橡木的名字写
    if "dark_oak_" in k: zh.setdefault(k.replace("dark_oak_", "pale_oak_"), zh[k].replace("深色橡木", "苍白橡木").replace("深色橡", "苍白橡"))
en = {k: v for k, v in en.items() if not skip(k.split(".")[-1])}
print("没译的", [(k, v) for k, v in en.items() if k not in zh])
out[f"assets/{ID}/lang/en_us.json"] = mini(en)
out[f"assets/{ID}/lang/zh_cn.json"] = mini({k: zh[k] for k in en if k in zh})

# ---- 外观 ----
used = set()
def put(k, v): out[f"assets/{ID}/{k}"] = v
def png(t): return f"{R}/textures/{t}.png"
def model(n):
    if n in used or not n.startswith(NS): return
    used.add(n)
    t = short(n)
    p = next((q for q in (f"{GA}/models/{t}.json", f"{R}/models/{t}.json") if os.path.exists(q)), None)
    assert p, n
    j = load(p)
    for k in ("loader", "fabric:type", "credit", "groups", "texture_size", "format_version"): j.pop(k, None)
    if "components" in j: j["elements"] = j.pop("components")
    for e in j.get("elements", []):
        for k in ("name", "color", "type"): e.pop(k, None)
    if re.search(r"/(\w+_)?table(_\w+)?$", n):
        # 桌子的贴图是 128×64：面上的 uv 落在哪一半就换成哪一半
        for e in j.get("elements", []):
            for f in e["faces"].values():
                u = f["uv"]; lo, hi = min(u[0], u[2]), max(u[0], u[2])
                side, at = ("left", 0) if hi <= 8 else ("right", 8) if lo >= 8 else ("middle", 4)
                assert at <= lo and hi <= at + 8, (n, u)
                f["uv"] = [(u[0] - at) * 2, u[1], (u[2] - at) * 2, u[3]]
                f["texture"] = "#" + side
        for k, v in list(j.get("textures", {}).items()):
            if v.startswith(NS + "block/") and v.endswith("_table"):
                j["textures"].pop(k)
                j["textures"] |= {"left": v + "_left", "right": v + "_right", "middle": v + "_middle", "particle": v + "_left"}
    if j.get("parent"): model(j["parent"])
    for v in j.get("textures", {}).values():
        v = v if isinstance(v, str) else v["sprite"]
        if v.startswith(NS): texture(short(v))
    put(f"models/{t}.json", mini(j))
def texture(t):
    if f"assets/{ID}/textures/{t}.png" in out: return
    if t.endswith(("_table_left", "_table_right", "_table_middle")):
        a, side = t.rsplit("_", 1)
        im = Image.open(png(a)).convert("RGBA"); assert im.size == (128, 64)
        o = io.BytesIO(); im.crop({"left": (0, 0, 64, 64), "right": (64, 0, 128, 64), "middle": (32, 0, 96, 64)}[side]).save(o, "PNG")
        put(f"textures/{t}.png", o.getvalue()); return
    p = png(t); assert os.path.exists(p), t
    put(f"textures/{t}.png", open(p, "rb").read())
    if os.path.exists(p + ".mcmeta"): put(f"textures/{t}.png.mcmeta", open(p + ".mcmeta", "rb").read())
def refs(v):
    if isinstance(v, dict):
        if isinstance(v.get("model"), str): yield v["model"]
        for x in v.values(): yield from refs(x)
    elif isinstance(v, list):
        for x in v: yield from refs(x)
for d, l in (("blockstates", blocks), ("items", items)):
    for b in l:
        n = short(b["id"]); s = load(f"{GA}/{d}/{n}.json")
        put(f"{d}/{n}.json", mini(s))
        for m in refs(s): model(m)
for w in ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "pale_oak"]:
    for c in ("light", "dark"): model(f"{NS}extra/{w}_{c}_ceiling_fan_blade")
for d, pat in (("gui", "**/*.png*"), ("misc", "*.png*"), ("particle", "*.png*"), ("tv_channels", "*.png*")):
    for p in glob.glob(f"{R}/textures/{d}/{pat}", recursive=True):
        put("textures/" + os.path.relpath(p, R + "/textures").replace("\\", "/"), open(p, "rb").read())
for p in glob.glob(R + "/particles/*.json"): put("particles/" + os.path.basename(p), mini(load(p)))
snd = load(R + "/sounds.json")
put("sounds.json", mini(snd))
for v in snd.values():
    for x in v["sounds"]: put(f"sounds/{short(x)}.ogg", open(f"{R}/sounds/{short(x)}.ogg", "rb").read())
# 门垫的预设图：14 × 10，每格一个颜色编号
pre = []
for body in re.split(r"public static final PaletteImage ", text(glob.glob(SRC + "/源码/common/src/main/java/**/ImagePresets.java", recursive=True)[0]))[2:]:
    im = [0] * 140
    for x, y, c in re.findall(r"image\.set\((\d+), (\d+), (\d+)\)", body): im[int(x) + int(y) * 14] = int(c)
    if any(im): pre.append(im)
out["tables/mats.json"] = mini(pre)

# ---- 方块 ----
shapes = []
def shape(bs):
    bs = [[round(v, 5) for v in b] for b in bs]
    if bs not in shapes: shapes.append(bs)
    return shapes.index(bs)
def clip(bs):
    """碰撞只算自己这一格里的（浴缸两半各写了整个浴缸）；竖直方向留到 1.5 格（栅栏）。"""
    r = []
    for b in bs:
        c = [max(b[0], 0), b[1], max(b[2], 0), min(b[3], 1), b[4], min(b[5], 1)]
        if c[0] < c[3] - 1e-6 and c[2] < c[5] - 1e-6: r.append(c)
    return r
cls = lambda c: c.split(".")[-1].split("$")[-1]
rows, total = [], 0
for b in blocks:
    n = short(b["id"]); props = []
    for p in b["properties"]:
        d = b["default"][p["name"]]; props.append([p["name"], [d] + [x for x in p["values"] if x != d]])
    byprops = {tuple(sorted(x["props"].items())): x for x in b["states"]}
    def each(i, cur):
        if i == len(props): yield dict(cur); return
        for v in props[i][1]: yield from each(i + 1, cur + [(props[i][0], v)])
    states = []
    for st in each(0, []):
        x = byprops[tuple(sorted(st.items()))]
        states.append([shape(clip(x["collision"])), shape(x["outline"]), x["light"], int(x["occludes"])])
    total += len(states)
    if len({tuple(s) for s in states}) == 1: states = states[:1]
    classes = [cls(c) for c in b["classes"]]
    own = classes[:next(i for i, c in enumerate(b["classes"]) if c.startswith("net.minecraft.world."))]
    rows.append(dict(name=n, classes=own, props=props, states=states, hardness=b["destroy_time"], resistance=b["explosion_resistance"], sound=short(b["sound"]),
        color=b["map_color"], tool=b["requires_tool"], entity=b["block_entity"] != "", lava=b["ignited_by_lava"], instrument=b["instrument"],
        vanilla=classes[len(own)], friction=b["friction"], speed=b["speed_factor"], jump=b["jump_factor"]))
print("原版父类", collections.Counter((r["classes"][0], r["vanilla"]) for r in rows if r["vanilla"] not in ("Block", "BaseEntityBlock")))
print("声音", sorted({r["sound"] for r in rows}))

# ---- 物品，按模组创造栏的顺序 ----
const = {}
for f in ("ModBlocks", "ModItems"):
    for m in re.finditer(r" (\w+) = RegistryEntry\.\w+\(Utils\.id\(\"(\w+)\"\)", text(f"{J}/core/{f}.java")): const[f + "." + m[1]] = m[2]
order = [const[m] for m in re.findall(r"accept\((Mod\w+\.\w+)\.get", text(J + "/core/ModCreativeTabs.java"))]
byid = {short(i["id"]): i for i in items}
order = [n for n in dict.fromkeys(order) if n in byid] + [n for n in byid if n not in order]
out["tables/blocks.json"] = mini(dict(shapes=shapes, blocks=rows, items=order))

# ---- 掉落、标签 ----
def data(kind):
    for p in glob.glob(f"{G}/data/*/{kind}/**/*.json", recursive=True): yield "data/" + os.path.relpath(p, G + "/data").replace("\\", "/"), load(p)
for k, j in data("loot_table"):
    n = os.path.basename(k)[:-5]
    if skip(n): continue
    # 占两格的：拆哪半都只掉一个（原模组拆的时候先去掉另一半）
    # 旧键 copy_name 引擎不认、整张表都不要；名字由方块实体的 copies_name 抄
    for q in j["pools"]:
        for e in q["entries"]: e.pop("functions", None)
    if n.endswith("_bath"): j["pools"][0]["condition"] = {"type": "minecraft:match_block", "blocks": NS + n, "state": {"type": "bottom"}}
    if n.endswith("_fridge"): j["pools"] = []
    if n == "door_mat": j["pools"][0]["entries"][0].pop("functions", None)  # 画由模组自己带
    out[k] = mini(j)
def real(v):
    """这一项认不认得：别的模组的、引擎没有的方块不写。"""
    v = v if isinstance(v, str) else v["id"]
    return v[0] == "#" or (short(v) in names if v.startswith(NS) else v.startswith("minecraft:") and v[10:] in have)
itags = set()
for k, j in data("tags"):
    if not k.startswith((f"data/{ID}/", "data/minecraft/", "data/c/", "data/carryon/")): continue
    j["values"] = [v for v in j["values"] if real(v)]
    if k.startswith(f"data/{ID}/tags/item/"): itags.add(NS + k[len(f"data/{ID}/tags/item/"):-5])
    if j["values"]: out[k] = mini(j)

# ---- 配方 ----
# 引擎还没有的原料换成有的（下界的石英、萤石、高炉）
SWAP = {"quartz": "amethyst_shard", "quartz_block": "amethyst_block", "glowstone": "torch", "glowstone_dust": "torch", "blast_furnace": "furnace"}
vt = load(ENG + "/sim/data/rules.json")["tags"]; missing = {}
def ing(v, who):
    if isinstance(v, list):
        l = [x for x in (ing(x, who) for x in v) if x]; return l or None
    if v[0] == "#": 
        if v[1:] in itags or short(v[1:]) in vt: return v
        missing.setdefault(v, who); return None
    n = short(v)
    if skip(n): return None
    if v.startswith(NS): return v if n in names else None
    n = n if n in have else SWAP.get(n, n)
    if n in have: return "minecraft:" + n
    missing.setdefault(n, who); return None
KEY = {"oven_baking": "oven", "freezer_solidifying": "freeze", "frying_pan_cooking": "fry", "microwave_heating": "microwave", "toaster_heating": "toast"}
rules = {k: [] for k in ("workbench", *KEY.values(), "slice", "combine")}
count = collections.Counter()
for k, j in sorted(data("recipe")):
    t = short(j["type"]); res = j.get("result", {}); o = short(res.get("id", "")); n = res.get("count", 1)
    if skip(o) or not (o in have or o in names): continue
    if t == "crafting_shaped":
        j["key"] = {a: ing(b, o) for a, b in j["key"].items()}
        if None in j["key"].values(): continue
        out[k] = mini(j); count[t] += 1
    elif t == "crafting_shapeless":
        j["ingredients"] = [ing(x, o) for x in j["ingredients"]]
        if None in j["ingredients"]: continue
        out[k] = mini(j); count[t] += 1
    elif t == "workbench_constructing":
        l = [[ing(m["ingredient"], o), m["count"]] for m in j["materials"]]
        if all(x[0] for x in l): rules["workbench"].append([l, res["id"], n])
        else: print("工作站做不了", o, j["materials"])
    elif t in KEY:
        if a := ing(j["ingredient"], o): rules[KEY[t]].append([a, res["id"], n, j["time"]])
    elif t == "cutting_board_slicing":
        if a := ing(j["ingredient"], o): rules["slice"].append([a, res["id"], n])
    elif t == "cutting_board_combining":
        l = [ing(x, o) for x in j["ingredients"]]
        if None not in l: rules["combine"].append([l, res["id"], n])
rules["workbench"].sort(key=lambda r: order.index(short(r[1])) if short(r[1]) in order else 9999)
out["tables/recipes.json"] = mini(rules)

for d in ("assets", "data", "tables"): shutil.rmtree(f"{MOD}/{d}", ignore_errors=True)
os.makedirs(MOD + "/src", exist_ok=True)
for k, v in out.items():
    os.makedirs(os.path.dirname(f"{MOD}/{k}"), exist_ok=True)
    open(f"{MOD}/{k}", "wb").write(v)
with open(f"{MOD}/src/resources.in", "w", encoding="utf8", newline="\n") as f:
    f.write("[\n" + "".join(f'    ("{k}", include_bytes!("../{k}")),\n' for k in sorted(out) if not k.startswith("tables/")) + "]\n")
print("方块", len(blocks), "状态", total, "外形", len(shapes), "物品", len(order), "文件", len(out), "字节", sum(map(len, out.values())))
print("合成", dict(count), {k: len(v) for k, v in rules.items()}, "缺原料", missing)
