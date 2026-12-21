# 重制版家具模组的素材 → 引擎用的文件。用法：python -I 导出.py <资源库\furniture_refurbished>
# - world/data/furniture.bin：方块、物品（外形、硬度、名字……）
# - assets/data/furniture.bin：方块状态、模型、贴图、声音、界面文字（叠在 jar 上的文件，格式同 extra.bin）
# - sim/data/furniture_rules.json：配方、掉落、标签
# MrCrayfish 的代码是 MIT，素材保留所有权利：只自己用，发布前必须拿到授权或换掉。中文来自 CFPA（CC BY-NC-SA）。
import glob, io, json, os, re, struct, sys
from PIL import Image
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.abspath(__file__)))
ENG = "../../engine/crates"
R = SRC + "/源码/common/src/main/resources/assets/refurbished_furniture"
G = SRC + "/源码/neoforge/src/generated/resources"
GA = G + "/assets/refurbished_furniture"
J = SRC + "/源码/common/src/main/java/com/mrcrayfish/furniture/refurbished"
NS = "refurbished_furniture:"
def text(p): return open(p, encoding="utf8").read()
def load(p): return json.loads(text(p))
def short(s): return s.replace(NS, "").replace("minecraft:", "")
skip = lambda n: n.startswith(("crimson_", "warped_"))
facts = load(G + "/horizon_facts.json")
blocks = [b for b in facts["blocks"] if not skip(short(b["id"]))]
items = [i for i in facts["items"] if not skip(short(i["id"]))]
vanilla = load(ENG + "/sim/data/rules.json")
have = set(vanilla["items"])
for m in ("mob_rules", "gun_rules"): have |= set()
names = {short(b["id"]) for b in blocks} | {short(i["id"]) for i in items}
assert not names & have, names & have

# ---- 名字 ----
zh, en = load(SRC + "/汉化/zh_cn-base.json"), load(SRC + "/汉化/en_us.json")
WOOD2 = {"oak": "橡木", "pale_oak": "苍白橡木"}
for e in load(SRC + "/汉化/zh_cn-composition.json")["entries"]:
    ps = [dict(p) for p in e["parameters"]]
    if len(ps) == 1 and "oak" in ps[0]: ps[0]["pale_oak"] = "苍白橡" if "橡木" not in ps[0]["oak"] else "苍白橡木"
    def walk(k, v, rest):
        if not rest: zh.setdefault(k, v); return
        for a, b in rest[0][1].items(): walk(k.replace("{%d}" % rest[0][0], a), v.replace("{%d}" % rest[0][0], b), rest[1:])
    for k, v in e["templates"].items(): walk(k, v, list(enumerate(ps)))
MORE = {"itemGroup.refurbished_furniture": "家具"}
for k in list(zh):  # 汉化比苍白橡木早，照深色橡木的名字写
    if "dark_oak_" in k: zh.setdefault(k.replace("dark_oak_", "pale_oak_"), zh[k].replace("深色橡木", "苍白橡木").replace("深色橡", "苍白橡"))
lost = [(k, v) for k, v in en.items() if k not in zh and not skip(k.split(".")[-1]) and "refurbished" in k]
def name(n):
    for k in ("block." + NS[:-1] + "." + n, "item." + NS[:-1] + "." + n):
        if k in zh: return zh[k], en.get(k, n.replace("_", " ").title())
    return MORE.get(n, ""), n.replace("_", " ").title()

# ---- 外观 ----
files = {}
used = set()
def clean(s): return s.replace(NS, "furniture/").replace("minecraft:", "")
def png(t):
    p = f"{R}/textures/{t}.png"
    if not os.path.exists(p): return None
    return p
WIDE = {}  # 128×64 的图切成左、中、右三张 64×64
def model(n, raw=None):
    """n 带 furniture/ 前缀"""
    if n in used or not n.startswith("furniture/"): return
    used.add(n)
    t = n[len("furniture/"):]
    p = next((q for q in (f"{GA}/models/{t}.json", f"{R}/models/{t}.json") if os.path.exists(q)), None)
    assert p, n
    j = json.loads(clean(text(p)))
    for k in ("loader", "fabric:type", "credit", "groups", "texture_size", "format_version"): j.pop(k, None)
    if "components" in j: j["elements"] = j.pop("components")
    for e in j.get("elements", []):
        e.pop("name", None); e.pop("color", None); e.pop("type", None)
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
            if v.startswith("furniture/block/") and v.endswith("_table"):
                j["textures"].pop(k)
                j["textures"] |= {"left": v + "_left", "right": v + "_right", "middle": v + "_middle", "particle": v + "_left"}
    if j.get("parent"): model(j["parent"])
    for k, v in j.get("textures", {}).items():
        v = v if isinstance(v, str) else v["sprite"]
        if v.startswith("furniture/"): texture(v)
    files[f"models/{n}.json"] = json.dumps(j, separators=(",", ":")).encode()
def texture(v):
    if f"textures/{v}.png" in files: return
    t = v[len("furniture/"):]
    if t.endswith(("_table_left", "_table_right", "_table_middle")):
        a, side = t.rsplit("_", 1)
        im = Image.open(png(a)).convert("RGBA"); assert im.size == (128, 64)
        o = io.BytesIO(); im.crop({"left": (0, 0, 64, 64), "right": (64, 0, 128, 64), "middle": (32, 0, 96, 64)}[side]).save(o, "PNG")
        files[f"textures/{v}.png"] = o.getvalue(); return
    p = png(t); assert p, v
    files[f"textures/{v}.png"] = open(p, "rb").read()
    if os.path.exists(p + ".mcmeta"): files[f"textures/{v}.png.mcmeta"] = open(p + ".mcmeta", "rb").read()
def refs(v):
    if isinstance(v, dict):
        if isinstance(v.get("model"), str): yield v["model"]
        for x in v.values(): yield from refs(x)
    elif isinstance(v, list):
        for x in v: yield from refs(x)
for b in blocks:
    n = short(b["id"]); s = json.loads(clean(text(f"{GA}/blockstates/{n}.json")))
    files[f"blockstates/{n}.json"] = json.dumps(s, separators=(",", ":")).encode()
    for m in refs(s): model(m)
for i in items:
    n = short(i["id"]); s = json.loads(clean(text(f"{GA}/items/{n}.json")))
    files[f"items/{n}.json"] = json.dumps(s, separators=(",", ":")).encode()
    for m in refs(s): model(m)
woods = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "pale_oak"]
for w in woods:
    for c in ("light", "dark"): model(f"furniture/extra/{w}_{c}_ceiling_fan_blade")
for d, pat in (("gui", "**/*.png*"), ("misc", "*.png*"), ("particle", "*.png*"), ("tv_channels", "*.png*")):
    for p in glob.glob(f"{R}/textures/{d}/{pat}", recursive=True):
        t = os.path.relpath(p, R + "/textures").replace("\\", "/")
        files["textures/furniture/" + t] = open(p, "rb").read()
snd = {}
for k, v in load(R + "/sounds.json").items():
    snd["furniture." + k] = {"sounds": [x.replace(NS, "furniture/") for x in v["sounds"]]}
    for x in v["sounds"]: files["sounds/" + x.replace(NS, "furniture/") + ".ogg"] = open(f"{R}/sounds/{x.replace(NS, '')}.ogg", "rb").read()
# 平底锅自己的脚步、敲击声
files["furniture_sounds.json"] = json.dumps(snd).encode()
keep = re.compile(r"^(gui|itemGroup|container|computer_program|smart_device|jei_category|death|filterCategory)\.")
lang = {}
for k, v in en.items():
    if keep.match(k): lang[k.replace("refurbished_furniture.", "").replace("gui.", "furniture.", 1) if k.startswith("gui.") else "furniture." + k.replace("refurbished_furniture.", "")] = [zh.get(k, MORE.get(k, "")), v]
print("界面没译的", [(k, v[1]) for k, v in lang.items() if not v[0]])
files["furniture_lang.json"] = json.dumps(lang, ensure_ascii=False, separators=(",", ":")).encode()
# 门垫的预设图：14 × 10，每格一个颜色编号
pre = []
for body in re.split(r"public static final PaletteImage ", text(glob.glob(SRC + "/源码/common/src/main/java/**/ImagePresets.java", recursive=True)[0]))[2:]:
    im = [0] * 140
    for x, y, c in re.findall(r"image\.set\((\d+), (\d+), (\d+)\)", body): im[int(x) + int(y) * 14] = int(c)
    if any(im): pre.append(im)
print("门垫预设", len(pre))
files["furniture_mats.json"] = json.dumps(pre, separators=(",", ":")).encode()
o = bytearray(struct.pack("<H", len(files)))
for k, v in files.items(): o += struct.pack("<H", len(k)) + k.encode() + struct.pack("<I", len(v)) + v
open(ENG + "/assets/data/furniture.bin", "wb").write(o)
print("文件", len(files), "字节", len(o), "没译的", lost)

# ---- 标签 ----
def tags(kind):
    out = {}
    for ns in ("refurbished_furniture", "minecraft"):
        root = f"{G}/data/{ns}/tags/{kind}/"
        for p in glob.glob(root + "**/*.json", recursive=True):
            t = os.path.relpath(p, root).replace("\\", "/")[:-5]
            out.setdefault(t, []).extend(x if isinstance(x, str) else x["id"] for x in load(p)["values"])
    def full(t, seen=()):
        r = []
        for v in out.get(t, []):
            r += full(short(v[1:]), (*seen, t)) if v[0] == "#" and short(v[1:]) in out and short(v[1:]) not in seen else [] if v[0] == "#" else [short(v)]
        return r
    return {t: [x for x in full(t) if not skip(x)] for t in out}
btags, itags = tags("block"), tags("item")

# ---- 方块 ----
out = bytearray()
def w(f, *a): out.extend(struct.pack("<" + f, *a))
def s(t): t = t.encode(); w("H", len(t)); out.extend(t)
shapes = []
def shape(bs):
    bs = [tuple(round(v, 5) for v in b) for b in bs]
    if bs not in shapes: shapes.append(bs)
    return shapes.index(bs)
DIRS = ["east", "west", "up", "down", "south", "north"]
def clip(bs):
    """碰撞只算自己这一格里的（浴缸两半各写了整个浴缸）；竖直方向留到 1.5 格（栅栏）。"""
    r = []
    for b in bs:
        c = [max(b[0], 0), b[1], max(b[2], 0), min(b[3], 1), b[4], min(b[5], 1)]
        if c[0] < c[3] - 1e-6 and c[2] < c[5] - 1e-6: r.append(c)
    return r
def faces(bs):
    """六个面盖住了哪些像素（16×16）"""
    r = []
    for d in range(6):
        a = d // 2; hi = d % 2 == 0
        u, v = [x for x in range(3) if x != a]
        g = [[False] * 16 for _ in range(16)]
        for b in bs:
            if (b[3 + a] >= 1 - 1e-6) if hi else (b[a] <= 1e-6):
                for i in range(16):
                    for k in range(16):
                        if b[u] <= i / 16 + 1e-6 and b[3 + u] >= (i + 1) / 16 - 1e-6 and b[v] <= k / 16 + 1e-6 and b[3 + v] >= (k + 1) / 16 - 1e-6: g[i][k] = True
        r.append((u, v, g))
    return r
def sturdy(bs):
    bits = 0
    for d, (u, v, g) in enumerate(faces(bs)):
        full = all(map(all, g))
        if d in (2, 3):
            center = all(g[i][k] for i in (7, 8) for k in (7, 8))
            rigid = all(g[i][k] for i in range(16) for k in range(16) if not (2 <= i < 14 and 2 <= k < 14))
        else:
            # 水平面：u、v 里有一个是 y
            center = all(g[i][k] for i in range(16) for k in range(16) if (7 <= (i if u != 1 else k) < 9) and (i if u == 1 else k) < 10)
            rigid = full
        bits |= (full | center << 1 | rigid << 2) << d * 3
    return bits
F = dict(CAN_OCCLUDE=1, SOLID_RENDER=2, COLLISION_FULL=4, SHADE=32, SKY_DOWN=128, SUFFOCATING=512, CONDUCTOR=4096, BLOCKS_MOTION=8192, LAVA=16384, SIGNAL=32768, ANALOG=65536)
body = bytearray()
main = out
ORDER = {"NORMAL": 0, "PUSH_ONLY": 1, "DESTROY": 2, "BLOCK": 3, "IGNORE": 4}
cls = lambda c: c.split(".")[-1].split("$")[-1]
total = 0
w("H", len(blocks))
for b in blocks:
    n = short(b["id"]); s(n); z, e = name(n); s(z); s(e)
    s(">".join(map(cls, b["classes"])))
    snd_like = short(b["sound"]); s({"air": "stone", "?": "lantern", "decorated_pot": "flower_pot", "lodestone": "stone"}.get(snd_like, snd_like))
    props = b["properties"]
    w("B", len(props)); vals = []
    for p in props:
        d = b["default"][p["name"]]; v = [d] + [x for x in p["values"] if x != d]
        vals.append((p["name"], v)); s(p["name"]); w("B", len(v))
        for x in v: s(x)
    w("fB3f", b["destroy_time"], b["requires_tool"], b["friction"], b["speed_factor"], b["jump_factor"])
    own = sorted({t for t, l in btags.items() if n in l} | ({"tuckable"} if n in btags["tuckable"] else set()))
    w("H", len(own)); [s(t) for t in own]
    ent = b["block_entity"] != ""
    w("B", 3 if ent else ORDER[b["push_reaction"]]); s(b["instrument"]); w("f", b["explosion_resistance"])
    byprops = {tuple(sorted(x["props"].items())): x for x in b["states"]}
    def each(i, cur):
        if i == len(vals): yield dict(cur); return
        for v in vals[i][1]: yield from each(i + 1, cur + [(vals[i][0], v)])
    count = 0
    for st in each(0, []):
        x = byprops[tuple(sorted(st.items()))]; count += 1
        col, outl = clip(x["collision"]), x["outline"]
        full = all(all(map(all, g)) for _, _, g in faces(outl)) and len(outl) == 1
        wet = st.get("waterlogged") == "true"
        solid = full and x["occludes"]
        fl = F["BLOCKS_MOTION"] if col else 0
        if solid: fl |= sum(F[k] for k in ("CAN_OCCLUDE", "SOLID_RENDER", "COLLISION_FULL", "SHADE", "SUFFOCATING", "CONDUCTOR"))
        elif not wet and not full: fl |= F["SKY_DOWN"]
        if b["ignited_by_lava"]: fl |= F["LAVA"]
        c0 = cls(b["classes"][0])
        if c0 in ("LightswitchBlock", "DoorbellBlock") or b["block_entity"]: fl |= F["ANALOG"]
        occ = [1 if x["occludes"] and all(map(all, g)) else 0 for _, _, g in faces(clip(outl))] if not solid else [1] * 6
        w("HHBBIB6BI", shape(col), shape(outl), x["light"], 15 if solid else 1 if wet or full else 0, fl, 64 | 32 | 8 if wet else 0, *occ, sturdy(col))
    total += count
w("H", len(shapes))
for sh in shapes:
    w("B", len(sh))
    for b6 in sh: w("6f", *b6)

# ---- 物品，按模组创造栏的顺序 ----
const = {}
for f in ("ModBlocks", "ModItems"):
    for m in re.finditer(r" (\w+) = RegistryEntry\.\w+\(Utils\.id\(\"(\w+)\"\)", text(f"{J}/core/{f}.java")): const[f + "." + m[1]] = m[2]
order = [const[m] for m in re.findall(r"accept\((Mod\w+\.\w+)\.get", text(J + "/core/ModCreativeTabs.java"))]
byid = {short(i["id"]): i for i in items}
order = [n for n in dict.fromkeys(order) if n in byid] + [n for n in byid if n not in order]
one = {"package", "wrench", "television_remote", "spatula", "knife"}
w("H", len(order))
for n in order:
    i = byid[n]; z, e = name(n)
    s(n); s(z); s(e); s(short(i.get("block") or "")); w("BH", 1 if n in one else 64, 256 if n in ("spatula", "knife") else 0)
    if not z: print("没有中文：", n, e)
open(ENG + "/world/data/furniture.bin", "wb").write(main)
print("方块", len(blocks), "状态", total, "外形", len(shapes), "物品", len(order), "字节", len(main))

# ---- 配方 ----
SWAP = {"quartz": "amethyst_shard", "quartz_block": "amethyst_block", "glowstone": "torch", "glowstone_dust": "torch", "blast_furnace": "furnace"}
vt = vanilla["tags"]; needt = {}; missing = {}
def ing(v, who):
    if isinstance(v, list):
        l = [x for x in (ing(x, who) for x in v) if x]; return "|".join(l) or None
    v = short(v)
    if v[0] == "#":
        t = v[1:]
        if t in itags: needt[t] = itags[t]; return v
        if t in vt: return v
        missing.setdefault(v, who); return None
    if skip(v): return None
    if v not in have and v not in names: v = SWAP.get(v, v)
    if v in have or v in names: return v
    missing.setdefault(v, who); return None
rules = {k: [] for k in ("shaped", "loose", "workbench", "oven", "freeze", "fry", "microwave", "toast", "slice", "combine")}
KEY = {"oven_baking": "oven", "freezer_solidifying": "freeze", "frying_pan_cooking": "fry", "microwave_heating": "microwave", "toaster_heating": "toast"}
for p in sorted(glob.glob(f"{G}/data/refurbished_furniture/recipe/**/*.json", recursive=True)):
    j = load(p); t = short(j["type"]); res = j.get("result", {}); o = short(res.get("id", "")); k = res.get("count", 1)
    if skip(o) or not (o in have or o in names): continue
    if t == "crafting_shaped":
        key = {a: ing(b, o) for a, b in j["key"].items()}
        if None in key.values(): continue
        pat = j["pattern"]; wide = max(map(len, pat))
        rules["shaped"].append([wide, [key.get(c, "") for row in pat for c in row.ljust(wide)], o, k, "misc", ""])
    elif t == "crafting_shapeless":
        l = [ing(x, o) for x in j["ingredients"]]
        if None not in l: rules["loose"].append([l, o, k, "misc", ""])
    elif t == "workbench_constructing":
        l = [[ing(m["ingredient"], o), m["count"]] for m in j["materials"]]
        if all(x[0] for x in l): rules["workbench"].append([l, o, k])
        else: print("工作站做不了", o, j["materials"])
    elif t in KEY:
        a = ing(j["ingredient"], o)
        if a: rules[KEY[t]].append([a, o, k, j["time"]])
    elif t == "cutting_board_slicing":
        a = ing(j["ingredient"], o)
        if a: rules["slice"].append([a, o, k])
    elif t == "cutting_board_combining":
        l = [ing(x, o) for x in j["ingredients"]]
        if None not in l: rules["combine"].append([l, o, k])
rules["workbench"].sort(key=lambda r: order.index(r[1]) if r[1] in order else 9999)
for t in ("bathroom", "bedroom", "electronics", "food", "general", "items", "kitchen", "outdoors", "storage"): needt[t] = itags[t]
rules["tags"] = needt
rules["loot"] = {}
for b in blocks:
    n = short(b["id"])
    if n.endswith("_bath"): rules["loot"][n] = [{"if": {"block": n, "state": {"type": "bottom"}}, "e": [{"item": n}]}]
    elif "freezer" in n: rules["loot"][n] = [{"e": [{"item": n.replace("freezer", "fridge")}]}]
    elif "fridge" in n: rules["loot"][n] = []
    else: rules["loot"][n] = 1
rules["remain"] = {"wheat_flour": "bowl"}
json.dump(rules, open(ENG + "/sim/data/furniture_rules.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
print({k: len(v) for k, v in rules.items()}, "缺原料：", missing)
