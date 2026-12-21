import os
# 食物农业 6 个模组 → 引擎用的文件。用法：python -I 导出.py
# 模组：农夫乐事、玉米乐事、森罗物语（厨房 / 烧烤 / 酒馆）、屠宰工艺，1.21.1 NeoForge jar 在 资源库\<名字>\原始文件\。
# 方块形状、硬度、物品组件、创造栏来自 food_facts.json.gz（Dump\ 那个导出模组在 1.21.1 服务端跑出来的）。
# 写出：
# - world/data/food.bin：页签、方块、状态、外形、物品、名字（格式见 world/src/pack.rs）
# - assets/data/food.bin：方块状态、模型、贴图、声音、文字（叠在 jar 上，格式同 extra.bin）
# - sim/data/food_rules.json：工作台 / 熔炉 / 营火配方、掉落、标签（并进 rules）
# - sim/data/food_items.json：能吃的东西（营养、饱和、效果、吃完剩什么）
# - sim/data/food_recipes.json：各模组自己的配方（厨锅、砧板、炒锅……），做到哪台机器再用
# 改名：和游戏里已有的同一样东西合并（煎蛋、牛奶瓶）；其余重名的加模组前缀（森罗厨房 cookery_ ……），显示名照原样。
# 授权：农夫乐事 MIT；森罗物语美术 CC BY-NC-SA；其余待查。只自己用。
import glob, gzip, io, json, os, re, struct, sys, zipfile
os.chdir(os.path.dirname(os.path.abspath(__file__)))
ENG = "../../engine/crates"
LIB = "C:/Users/12953/Documents/CraftSim/资源库"
VJAR = zipfile.ZipFile(os.path.expandvars(r"%USERPROFILE%/horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"))
VNAMES = set(VJAR.namelist())
# 1.21.1 原版（用户自己的），只取 26.3 里没有的旧贴图
OLD = zipfile.ZipFile("C:/Users/12953/Desktop/MC-1.21.1-底层改写/纯净版/1.21.1-client.jar")
NEO = zipfile.ZipFile("C:/Users/12953/Desktop/MC-1.21.1-底层改写/测试服/libraries/net/neoforged/neoforge/21.1.266-rewrite/neoforge-21.1.266-rewrite-universal.jar")
# (命名空间, 资源前缀, 类名前缀)
MODS = [("farmersdelight", "fd", "Fd"), ("corn_delight", "corn", "Cd"), ("kaleidoscope_cookery", "cookery", "Kc"),
        ("kaleidoscope_grilling", "grilling", "Kg"), ("kaleidoscope_tavern", "tavern", "Kt"), ("butchercraft", "butcher", "Bc")]
SHORT = {ns: s for ns, s, _ in MODS}
CLS = {ns: c for ns, _, c in MODS}
DIRS = {"farmersdelight": "farmersdelight", "corn_delight": "corn_delight", "kaleidoscope_cookery": "kaleidoscope_cookery",
        "kaleidoscope_grilling": "kaleidoscope_grilling", "kaleidoscope_tavern": "kaleidoscope_tavern", "butchercraft": "butchercraft"}
JARS = {ns: zipfile.ZipFile(glob.glob(f"{LIB}/{d}/原始文件/*.jar")[0]) for ns, d in DIRS.items()}
facts = json.load(gzip.open("food_facts.json.gz", "rt", encoding="utf-8"))
have_lines = [l.split() for l in open("现有名字.txt", encoding="utf-8")]
have_blocks = {n for k, n in have_lines if k == "b"}
have_items = {n for k, n in have_lines if k == "i"}
have = have_blocks | have_items

def js(b): return json.loads(b.decode("utf-8-sig") if isinstance(b, bytes) else b)
def jread(ns, path):
    """先找本模组的 jar，再找别的模组（烧烤带了厨房的贴图）"""
    for z in [JARS[ns]] + [j for n, j in JARS.items() if n != ns]:
        try: return z.read(path)
        except KeyError: pass
    return None

# ---------------- 改名 ----------------
MERGE = {"farmersdelight:fried_egg": "fried_egg", "kaleidoscope_cookery:fried_egg": "fried_egg", "farmersdelight:milk_bottle": "milk_bottle"}
ids = [b["id"] for b in facts["blocks"]] + [i["id"] for i in facts["items"]]
paths = {}
for i in ids:
    ns, p = i.split(":"); paths.setdefault(p, set()).add(ns)
NAME = {}
for i in dict.fromkeys(ids):
    ns, p = i.split(":")
    if i in MERGE: NAME[i] = MERGE[i]; continue
    clash = p in have or (len(paths[p]) > 1 and ns != "farmersdelight")
    NAME[i] = f"{SHORT[ns]}_{p}" if clash else p
def our(rid):
    """资源 id → 咱们的名字；原版的去掉 minecraft:"""
    if ":" not in rid: rid = "minecraft:" + rid
    if rid.startswith("minecraft:"): return rid[10:]
    return NAME.get(rid)
dups = {}
for k, v in NAME.items(): dups.setdefault(v, set()).add(k)
bad = {v: ks for v, ks in dups.items() if len({x.split(":")[0] for x in ks}) > 1 and v not in MERGE.values()}
assert not bad, bad
print("改名：", {k: v for k, v in NAME.items() if v != k.split(":")[1]})

# ---------------- 名字 ----------------
lang = {}  # 键 → [中文, 英文]
for ns in DIRS:
    for path in [f"assets/{ns}/lang/en_us.json"]:
        en = js(JARS[ns].read(path)) if path in JARS[ns].namelist() else {}
        zp = f"assets/{ns}/lang/zh_cn.json"
        zh = js(JARS[ns].read(zp)) if zp in JARS[ns].namelist() else {}
        for k, v in en.items(): lang.setdefault(k, [zh.get(k, ""), v])
        for k, v in zh.items(): lang.setdefault(k, [v, en.get(k, v)])
def name_of(rid):
    ns, p = rid.split(":")
    for k in (f"block.{ns}.{p}", f"item.{ns}.{p}"):
        if k in lang: return lang[k][0] or lang[k][1], lang[k][1]
    return "", p.replace("_", " ").title()

# ---------------- 外观 ----------------
files = {}
def res(ref, kind):
    """模型 / 贴图引用 → 咱们的路径（不带命名空间）：fd/block/x、block/x（原版）"""
    ns, p = (ref.split(":", 1) if ":" in ref else ("minecraft", ref))
    if ns == "minecraft": return p
    return f"{SHORT[ns]}/{p}" if ns in SHORT else None
def fix(v):
    if isinstance(v, dict): return {k: fix(x) for k, x in v.items()}
    if isinstance(v, list): return [fix(x) for x in v]
    return v
import math
def mmul(a, b): return [[sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
def mvec(a, v): return [sum(a[i][k] * v[k] for k in range(3)) for i in range(3)]
def rx(t): c, s_ = math.cos(t), math.sin(t); return [[1, 0, 0], [0, c, -s_], [0, s_, c]]
def ry(t): c, s_ = math.cos(t), math.sin(t); return [[c, 0, s_], [0, 1, 0], [-s_, 0, c]]
def rz(t): c, s_ = math.cos(t), math.sin(t); return [[c, -s_, 0], [s_, c, 0], [0, 0, 1]]
def quat(q):
    x, y, z, w = q
    return [[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)], [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)], [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]]
def elem_rot(e):
    r = e.get("rotation")
    if not r: return [[1, 0, 0], [0, 1, 0], [0, 0, 1]], [8, 8, 8]
    o = r.get("origin", [8, 8, 8])
    if "axis" in r: return {"x": rx, "y": ry, "z": rz}[r["axis"]](math.radians(r.get("angle", 0))), o
    return mmul(rz(math.radians(r.get("z", 0))), mmul(ry(math.radians(r.get("y", 0))), rx(math.radians(r.get("x", 0))))), o
def euler(m):
    """M = Rz * Ry * Rx → (x, y, z) 度"""
    y = math.asin(max(-1, min(1, -m[2][0])))
    if abs(m[2][0]) < 0.99999: x, z = math.atan2(m[2][1], m[2][2]), math.atan2(m[1][0], m[0][0])
    else: x, z = math.atan2(-m[1][2], m[1][1]), 0
    return [round(math.degrees(v), 4) for v in (x, y, z)]
def bake_transform(elements, t):
    """NeoForge 的整体 transform（绕中心转）烘进每个元素：咱们的元素支持任意 xyz 旋转"""
    c = [8, 8, 8] if t.get("origin", "center") == "center" else t["origin"]
    q = quat(t.get("rotation", [0, 0, 0, 1]))
    out = []
    for e in elements:
        r, o = elem_rot(e)
        m = mmul(q, r)
        # 点 p → q(r(p - o) + o - c) + c = m p + tr
        tr = [a + b for a, b in zip(mvec(q, [oi - ci for oi, ci in zip(mvec(r, [-x for x in o]), [0, 0, 0])]), [0, 0, 0])]
        tr = [v + qv + ci for v, qv, ci in zip(mvec(q, [-x for x in mvec(r, o)]), mvec(q, [oi - ci for oi, ci in zip(o, c)]), c)]
        # 改写成 m (p + s - o) + o：m s = tr + m o - o
        mo = mvec(m, o)
        rhs = [tr[i] + mo[i] - o[i] for i in range(3)]
        mt = [list(x) for x in zip(*m)]
        sft = mvec(mt, rhs)
        n = dict(e)
        n["from"] = [a + b for a, b in zip(e["from"], sft)]
        n["to"] = [a + b for a, b in zip(e["to"], sft)]
        x, y, z = euler(m)
        n["rotation"] = {"origin": o, "x": x, "y": y, "z": z}
        n["faces"] = {k: {kk: vv for kk, vv in f.items() if kk != "cullface"} for k, f in e.get("faces", {}).items()}
        out.append(n)
    return out
def mod_json(ref):
    ns, p = ref.split(":", 1) if ":" in ref else ("minecraft", ref)
    b = jread(ns, f"assets/{ns}/models/{p}.json") if ns != "minecraft" else None
    return js(b) if b else None
def inherited_elements(j):
    while j is not None:
        if "elements" in j: return j["elements"]
        j = mod_json(j["parent"]) if "parent" in j else None
    return None
done_models, missing = set(), set()
TEX_FIX = {"farmersdelight:block/tray_top": "farmersdelight:block/tray", "farmersdelight:block/shepherds_pie_block_leftover": "farmersdelight:block/shepherds_pie_leftovers"}
def texture(ref):
    if ref.startswith("#"): return ref
    ref = TEX_FIX.get(ref, ref)
    t = res(ref, "textures")
    ns = ref.split(":", 1)[0] if ":" in ref else "minecraft"
    if t is None: missing.add(ref); return ref
    key = f"textures/{t}.png"
    if ns == "minecraft" and f"assets/minecraft/textures/{t}.png" not in VNAMES:
        # 26.3 里没有（改了名或改了布局）：模组自己带的原版路径贴图，或 1.21.1 原版的旧贴图，放到 food_mc/ 下，不动 26.3 的
        b = next((z.read(f"assets/minecraft/textures/{t}.png") for z in JARS.values() if f"assets/minecraft/textures/{t}.png" in z.namelist()), None)
        if b is None and f"assets/minecraft/textures/{t}.png" in OLD.namelist(): b = OLD.read(f"assets/minecraft/textures/{t}.png")
        if b is None: missing.add(ref); return t
        files[f"textures/food_mc/{t}.png"] = b
        return f"food_mc/{t}"
    if ns != "minecraft" and key not in files:
        p = ref.split(":", 1)[1]
        b = jread(ns, f"assets/{ns}/textures/{p}.png")
        if b is None: missing.add(ref)
        else:
            files[key] = b
            m = jread(ns, f"assets/{ns}/textures/{p}.png.mcmeta")
            if m: files[key + ".mcmeta"] = m
    return t
# 模组自己引用错的模型：玉米乐事 nachos_block 吃剩那格写的是 shepherds_pie_block_leftover，农夫乐事里叫 ..._leftovers
#（原版游戏里这格也是紫黑缺模型；这里指向它本来想要的那个）
MODEL_FIX = {"farmersdelight:block/shepherds_pie_block_leftover": "farmersdelight:block/shepherds_pie_block_leftovers"}
def model(ref):
    """写出模型，返回咱们的路径"""
    ref = MODEL_FIX.get(ref, ref)
    m = res(ref, "models")
    if m is None: missing.add(ref); return ref
    ns = ref.split(":", 1)[0] if ":" in ref else "minecraft"
    if ns == "minecraft" or m in done_models: return m
    done_models.add(m)
    p = ref.split(":", 1)[1]
    b = jread(ns, f"assets/{ns}/models/{p}.json")
    if b is None: missing.add(ref); return m
    j = js(b)
    for k in ("credit", "groups", "texture_size", "render_type", "format_version"): j.pop(k, None)
    if j.get("loader") == "neoforge:separate_transforms":
        j = j["base"] | {k: v for k, v in j.items() if k not in ("loader", "base", "perspectives")}
    j.pop("loader", None)
    if "transform" in j:
        el = inherited_elements(j)
        if el is not None: j["elements"] = bake_transform(el, j["transform"])
        j.pop("transform")
    for e in j.get("elements", []):
        for k in ("name", "color", "uuid", "box_uv"): e.pop(k, None)
    if "parent" in j and not j["parent"].startswith("builtin/") and not j["parent"].startswith("minecraft:builtin/"): j["parent"] = model(j["parent"])
    if "textures" in j: j["textures"] = {k: texture(v) if isinstance(v, str) else v for k, v in j["textures"].items()}
    j.pop("overrides", None)
    files[f"models/{m}.json"] = json.dumps(j, separators=(",", ":")).encode()
    return m
def remap_state(s):
    def walk(v):
        if isinstance(v, dict):
            out = {}
            for k, x in v.items():
                out[k] = model(x) if k == "model" and isinstance(x, str) else walk(x)
            return out
        if isinstance(v, list): return [walk(x) for x in v]
        return v
    return walk(s)

# 帆布告示牌：原模组用方块实体画 1.21.1 的告示牌模型（entity/signs/canvas*.png，64×32）。26.3 的告示牌改成了方块模型
# （template_*sign* + block/*_sign.png，32×32），这里把帆布贴图照 26.3 的排法搬成 32×32，模型、方块状态照抄橡木的。
# 排法已对过：1.21.1 原版各木头的旧贴图这样搬过去和 26.3 的新贴图逐像素一样。
from PIL import Image
SIGN_MAP = [((0, 2, 24, 12), (2, 2), ""), ((0, 16, 24, 12), (28, 2), ""), ((0, 0, 24, 2), (2, 0), ""), ((0, 28, 24, 2), (26, 0), "v"), ((24, 2, 2, 12), (26, 2), ""), ((24, 16, 2, 12), (0, 2), ""),
            ((28, 0, 2, 14), (2, 16), ""), ((28, 16, 2, 14), (6, 16), ""), ((30, 0, 2, 14), (4, 16), ""), ((30, 16, 2, 14), (0, 16), ""), ((28, 30, 2, 2), (4, 14), "v")]
HANG_MAP = [((2, 16, 14, 10), (2, 14), ""), ((18, 16, 14, 10), (18, 14), ""), ((16, 16, 2, 10), (16, 14), ""), ((0, 16, 2, 10), (0, 14), ""), ((2, 14, 14, 2), (2, 12), ""), ((2, 26, 14, 2), (16, 12), "v"),
            ((0, 0, 16, 4), (4, 0), ""), ((0, 4, 16, 2), (4, 4), ""), ((0, 7, 16, 2), (24, 4), ""), ((16, 4, 4, 2), (20, 4), ""), ((16, 7, 4, 2), (0, 4), ""), ((0, 9, 16, 4), (20, 0), "hv"),
            ((22, 7, 3, 6), (0, 6), ""), ((28, 8, 3, 4), (6, 7), ""), ((20, 0, 12, 6), (14, 6), "")]
def sign_tex(src, table):
    im = Image.open(io.BytesIO(src)).convert("RGBA")
    k = im.width // 64
    out = Image.new("RGBA", (32 * k, 32 * k), (0, 0, 0, 0))
    for (x, y, w, h), (sx, sy), f in table:
        r = im.crop((sx * k, sy * k, (sx + w) * k, (sy + h) * k))
        if "h" in f: r = r.transpose(Image.FLIP_LEFT_RIGHT)
        if "v" in f: r = r.transpose(Image.FLIP_TOP_BOTTOM)
        out.paste(r, (x * k, y * k))
    b = io.BytesIO(); out.save(b, "PNG"); return b.getvalue()
DYES = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]
SIGN_RE = re.compile(r"^(?:(" + "|".join(DYES) + r")_)?(wall_hanging_canvas_sign|hanging_canvas_sign|canvas_wall_sign|canvas_sign)$")
SIGN_LIKE = {"canvas_sign": "oak_sign", "canvas_wall_sign": "oak_wall_sign", "hanging_canvas_sign": "oak_hanging_sign", "wall_hanging_canvas_sign": "oak_wall_hanging_sign"}
def canvas_sign_state(p):
    m = SIGN_RE.match(p)
    if not m: return None
    color, kind = m.groups()
    hanging = "hanging" in kind
    tex = f"fd/block/{'hanging_' if hanging else ''}canvas_sign{'_' + color if color else ''}"
    if f"textures/{tex}.png" not in files:
        src = jread("farmersdelight", f"assets/farmersdelight/textures/entity/signs/{'hanging/' if hanging else ''}canvas{'_' + color if color else ''}.png")
        files[f"textures/{tex}.png"] = sign_tex(src, HANG_MAP if hanging else SIGN_MAP)
        # 编辑界面的背景：吊牌原模组自带 gui/hanging_signs；立牌照 26.3 的 gui/signs（24×26：牌面 + 杆子正面）
        gui = f"fd/gui/{'hanging_signs' if hanging else 'signs'}/canvas{'_' + color if color else ''}"
        if hanging:
            files[f"textures/{gui}.png"] = jread("farmersdelight", f"assets/farmersdelight/textures/gui/hanging_signs/canvas{'_' + color if color else ''}.png")
        else:
            im = Image.open(io.BytesIO(src)).convert("RGBA"); k = im.width // 64
            g = Image.new("RGBA", (24 * k, 26 * k), (0, 0, 0, 0))
            g.paste(im.crop((2 * k, 2 * k, 26 * k, 14 * k)), (0, 0)); g.paste(im.crop((2 * k, 16 * k, 4 * k, 30 * k)), (11 * k, 12 * k))
            bb = io.BytesIO(); g.save(bb, "PNG"); files[f"textures/{gui}.png"] = bb.getvalue()
    def walk(v):
        if isinstance(v, dict):
            out = {}
            for k, x in v.items():
                if k == "model" and isinstance(x, str):
                    vm = js(VJAR.read(f"assets/minecraft/models/{x.split(':', 1)[1]}.json"))
                    mine = f"fd/block/{p}__{x.rsplit('/', 1)[1].replace('oak_', '')}"
                    files[f"models/{mine}.json"] = json.dumps({"parent": vm["parent"].split(":", 1)[1], "textures": {"all": tex, "particle": "block/spruce_planks"}}, separators=(",", ":")).encode()
                    out[k] = mine
                else:
                    out[k] = walk(x)
            return out
        if isinstance(v, list): return [walk(x) for x in v]
        return v
    return walk(js(VJAR.read(f"assets/minecraft/blockstates/{SIGN_LIKE[kind]}.json")))

# 血液流体方块不要（咱们没有模组流体）
blocks = [b for b in facts["blocks"] if b["id"] != "butchercraft:blood_fluid_block"]
for b in blocks:
    ns, p = b["id"].split(":")
    if ns == "farmersdelight" and (cs := canvas_sign_state(p)) is not None:
        files[f"blockstates/{NAME[b['id']]}.json"] = json.dumps(cs, separators=(",", ":")).encode()
        continue
    s = jread(ns, f"assets/{ns}/blockstates/{p}.json")
    if s is None: print("没有方块状态：", b["id"]); continue
    files[f"blockstates/{NAME[b['id']]}.json"] = json.dumps(remap_state(js(s)), separators=(",", ":")).encode()
# RenderShape.INVISIBLE 的方块（调料瓶、酒桶、黑板）：方块本身不画，全靠方块实体渲染
INVISIBLE = ["kaleidoscope_grilling:seasoning_bottle", "kaleidoscope_tavern:barrel", "kaleidoscope_tavern:chalkboard", "kaleidoscope_tavern:signature_cocktail"]
for rid in INVISIBLE:
    if rid in NAME:
        st = js(files[f"blockstates/{NAME[rid]}.json"])
        def blank(v):
            if isinstance(v, dict): return {k: ("block/air" if k == "model" else blank(x)) for k, x in v.items()}
            if isinstance(v, list): return [blank(x) for x in v]
            return v
        files[f"blockstates/{NAME[rid]}.json"] = json.dumps(blank(st), separators=(",", ":")).encode()
no_item_model = []
for i in facts["items"]:
    if i["id"] in MERGE: continue
    ns, p = i["id"].split(":")
    raw = jread(ns, f"assets/{ns}/models/item/{p}.json")
    if raw is None: no_item_model.append(i["id"]); continue
    j = js(raw)
    if j.get("parent", "").endswith("builtin/entity"):
        # 物品渲染器画的：空的时候就是 <名字>_base 模型，用原来的手持角度
        if jread(ns, f"assets/{ns}/models/item/{p}_base.json") is None: no_item_model.append(i["id"]); continue
        files[f"models/{SHORT[ns]}/item/{p}__item.json"] = json.dumps({"parent": model(f"{ns}:item/{p}_base"), "display": j.get("display", {})}).encode()
        files[f"items/{NAME[i['id']]}.json"] = json.dumps({"model": {"type": "model", "model": f"{SHORT[ns]}/item/{p}__item"}}).encode()
        continue
    if j.get("loader") == "neoforge:separate_transforms" and "gui" in j.get("perspectives", {}):
        gui = j["perspectives"]["gui"]
        gref = f"{ns}:item/{p}__gui"
        g = dict(gui)
        if "parent" in g: g["parent"] = model(g["parent"])
        if "textures" in g: g["textures"] = {k: texture(v) for k, v in g["textures"].items()}
        files[f"models/{SHORT[ns]}/item/{p}__gui.json"] = json.dumps(g, separators=(",", ":")).encode()
        base = model(f"{ns}:item/{p}")
        files[f"items/{NAME[i['id']]}.json"] = json.dumps({"model": {"type": "select", "property": "display_context", "cases": [{"when": "gui", "model": {"type": "model", "model": f"{SHORT[ns]}/item/{p}__gui"}}], "fallback": {"type": "model", "model": base}}}).encode()
        continue
    ref = f"{ns}:item/{p}"
    if not any(k in j for k in ("parent", "elements", "textures")) and j.get("overrides"):
        # 只有 overrides 的：用默认状态（各属性都是 0）那一条
        ok = [o for o in j["overrides"] if all(v <= 0 for v in o["predicate"].values())]
        ref = (ok or j["overrides"])[-1 if ok else 0]["model"]
    files[f"items/{NAME[i['id']]}.json"] = json.dumps({"model": {"type": "model", "model": model(ref)}}).encode()
print("没有物品模型（要单独画的）：", no_item_model)
# 串盘（SkewerPlateItemRenderer）：builtin/entity，画的是 skewer_plate_base（森罗的盘子）+ 盘里的串；这里拼成一个带盘子的模型，串画的时候加
_sp = js(jread("kaleidoscope_grilling", "assets/kaleidoscope_grilling/models/item/skewer_plate.json"))
files["models/grilling/item/skewer_plate__full.json"] = json.dumps({"parent": model("kaleidoscope_grilling:item/skewer_plate_base"), "gui_light": _sp.get("gui_light", "front"), "display": _sp["display"]}, separators=(",", ":")).encode()
# SignatureCocktailColor.Item：layer1 染成调出来的颜色（先烘成记号色，画的时候换）
files[f"items/{NAME['kaleidoscope_tavern:signature_cocktail']}.json"] = json.dumps({"model": {"type": "model", "model": model("kaleidoscope_tavern:item/signature_cocktail"), "tints": [{"type": "constant", "value": -1}, {"type": "constant", "value": 0x01FE01}]}}).encode()
files[f"items/{NAME['kaleidoscope_grilling:skewer_plate']}.json"] = json.dumps({"model": {"type": "model", "model": "grilling/item/skewer_plate__full"}}).encode()
# 引擎里单独画的模型（world/src/food.rs 的 models() 按 world/data/food_models.txt 的顺序挂到 alts 后面）
EXTRA = []
# SignatureCocktailColor.Block：方块不画，方块实体渲染时用这个模型按颜色画（tintindex 0 烘成记号色）
EXTRA.append(model("kaleidoscope_tavern:block/mixology/signature_cocktail"))
def plane(name, tex, tint=False, uv=(0, 0, 10, 10)):
    face = {"uv": list(uv), "texture": "#t"}
    if tint: face["tintindex"] = 0
    files[f"models/kc/extra/{name}.json"] = json.dumps({"textures": {"t": tex, "particle": tex}, "elements": [{"from": [3, 0, 3], "to": [13, 0, 13], "faces": {"up": face}}]}).encode()
    EXTRA.append(f"kc/extra/{name}")
# 汤锅的汤面（ISoupBaseRender.renderSurface：3/16..13/16，贴图取 0..0.625）
for t in ["default_cooking", "default_finished", "rice_finished"]:
    plane("stockpot_" + t, texture(f"kaleidoscope_cookery:stockpot/{t}"))
plane("stockpot_water", texture("minecraft:block/water_still"), True)
plane("stockpot_lava", texture("minecraft:block/lava_still"))
# 蘸了油的厨房铲
EXTRA.append(model("kaleidoscope_cookery:item/kitchen_shovel_has_oil"))
# 记了菜的菜谱（RecipeItem has_recipe = 1）
EXTRA.append(model("kaleidoscope_cookery:item/recipe_item_has_recipe"))
EXTRA.append(model("kaleidoscope_cookery:item/transmutation_lunch_bag_has_items"))
# 拉面团（RawDoughItem pull = 用了几刻 / 10）
for k in range(1, 5): EXTRA.append(model(f"kaleidoscope_cookery:item/raw_dough_{k}"))
# 森罗烧烤的串：物品模型 overrides 的熟度（skewer_cooking_stage 0.2..1，在烤架上）和吃到第几口（skewer_bite_stage 0.25..1）
KG_OV = {}
_kgm = f"{LIB}/kaleidoscope_grilling/反编译源码/assets/kaleidoscope_grilling/models/item"
for f in sorted(os.listdir(_kgm)):
    if not f.endswith(".json"): continue
    j = json.load(open(f"{_kgm}/{f}", encoding="utf8"))
    ov = {"cook": [], "bite": []}
    for o in j.get("overrides", []):
        pr = o.get("predicate", {})
        k = "cook" if "kaleidoscope_grilling:skewer_cooking_stage" in pr else "bite" if "kaleidoscope_grilling:skewer_bite_stage" in pr else None
        if k and len(pr) == 1:
            m = model(o["model"]); EXTRA.append(m); ov[k].append(m)
    if ov["cook"] or ov["bite"]:
        KG_OV[our("kaleidoscope_grilling:" + f[:-5])] = ov
json.dump(KG_OV, open(ENG + "/client/data/kg_overrides.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
print("串的分阶段模型", len(KG_OV))
# 调料瓶（SeasoningBottleBlockItem 等）：装了几样调料、还剩几次、哪种瓶子的模型；每层颜色是 SeasoningColorProvider 从调料贴图里取的
for k in range(1, 9): EXTRA.append(model(f"kaleidoscope_grilling:item/seasoning_states/pending_{k}"))
EXTRA.append(model("kaleidoscope_grilling:item/seasoning_special_states/remaining_0"))
for k in range(1, 9):
    for v in range(8): EXTRA.append(model(f"kaleidoscope_grilling:item/seasoning_special_states/remaining_{k}_variant_{v}"))
def spice_colors(png):
    im = Image.open(io.BytesIO(png)).convert("RGBA"); w, h = im.size; cnt = {}
    for y in range(h // 4, h * 3 // 4):
        for x in range(w // 4, w * 3 // 4):
            r, g, b, a = im.getpixel((x, y))
            if a >= 48: cnt[(r << 16) | (g << 8) | b] = cnt.get((r << 16) | (g << 8) | b, 0) + 1
    top = [c for c, _ in sorted(cnt.items(), key=lambda t: -t[1])[:2]]
    if not top: return [12086085, 14722410]
    if len(top) == 1: c = top[0]; top.append(int((c >> 16 & 255) * 0.78) << 16 | int((c >> 8 & 255) * 0.78) << 8 | int((c & 255) * 0.78))
    return top
SPICE = {}
for rid in ["kaleidoscope_grilling:green_chili_powder", "kaleidoscope_grilling:sichuan_pepper", "kaleidoscope_grilling:onion_powder", "minecraft:redstone", "minecraft:gunpowder",
            "kaleidoscope_grilling:houttuynia_powder", "kaleidoscope_grilling:totem_powder", "kaleidoscope_grilling:dragon_egg_powder"]:
    ns, n = rid.split(":")
    if ns == "minecraft": png = VJAR.read(f"assets/minecraft/textures/item/{n}.png")
    else:
        t = js(jread(ns, f"assets/{ns}/models/item/{n}.json"))["textures"]["layer0"].split(":", 1)[1]
        png = jread(ns, f"assets/{ns}/textures/{t}.png")
    SPICE[n if ns == "minecraft" else our(rid)] = spice_colors(png)
json.dump(SPICE, open(ENG + "/client/data/kg_spice.json", "w", encoding="utf8"), ensure_ascii=False)
print("调料颜色", SPICE)
# BigVatRenderer：缸里的液面（0.125..0.875，贴图取 1/16..15/16），颜色画的时候染
for n, t in [("water", "minecraft:block/water_still"), ("lava", "minecraft:block/lava_still")]:
    face = {"uv": [1, 1, 15, 15], "texture": "#t", "tintindex": 0}
    files[f"models/kc/extra/vat_{n}.json"] = json.dumps({"textures": {"t": texture(t), "particle": texture(t)}, "elements": [{"from": [2, 0, 2], "to": [14, 0, 14], "faces": {"up": face}}]}).encode()
    EXTRA.append(f"kc/extra/vat_{n}")
# 盒子模型用的整张贴图（取它的层和 UV 范围）
for t in ["millstone", "cold_cut_ham_slices", "teapot", "trash_can"]:
    plane("tex_" + t, texture(f"kaleidoscope_cookery:block/{t}"), uv=(0, 0, 16, 16))
# 森罗酒馆：酒桶、黑板、吧台凳（盒子模型的整张贴图）
for t in ["entity/brew/barrel", "entity/deco/large_chalkboard", "entity/deco/small_chalkboard"] + [f"entity/deco/bar_stool/{c}" for c in ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]]:
    plane("tex_kt_" + t.split("/", 2)[-1].replace("/", "_"), texture(f"kaleidoscope_tavern:{t}"), uv=(0, 0, 16, 16))
# ShakerBlockEntityRender：雪克杯的盒子模型贴图
plane("tex_kt_shaker", texture("kaleidoscope_tavern:block/mixology/shaker"), uv=(0, 0, 16, 16))
# RenderUtils.renderSurface：酒桶（16 宽）、压榨桶（12 宽）里的液面；贴图取左上角 size/16，水要染色
KT_FLUIDS = {"water": "minecraft:block/water_still", "lava": "minecraft:block/lava_still"} | {f: f"kaleidoscope_tavern:block/{f}_still" for f in ["grape_juice", "ice_grape_juice", "gold_grape_juice", "green_grape_juice", "sweet_berries_juice", "glow_berries_juice"]}
for f, t in KT_FLUIDS.items():
    for size in (16, 12):
        m = (16 - size) // 2
        face = {"uv": [0, 0, size, size], "texture": "#t"}
        if f == "water": face["tintindex"] = 0
        files[f"models/kc/extra/kt_fluid{size}_{f}.json"] = json.dumps({"textures": {"t": texture(t), "particle": texture(t)}, "elements": [{"from": [m, 0, m], "to": [16 - m, 0, 16 - m], "faces": {"up": face}}]}).encode()
        EXTRA.append(f"kc/extra/kt_fluid{size}_{f}")
# 草帽（models/armor/straw_hat*.png，戴在头上的 StrawHatModel）
for t in ["straw_hat", "straw_hat_flower"]:
    plane("tex_" + t, texture(f"kaleidoscope_cookery:models/armor/{t}"), uv=(0, 0, 16, 16))
# 茶旗：十六色底布、九种图案（entity/banner、entity/pattern）
for c in ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]:
    plane("tex_banner_" + c, texture(f"kaleidoscope_cookery:entity/banner/{c}"), uv=(0, 0, 16, 16))
for t in ["tea", "creeper", "skull", "flower", "mojang", "globe", "piglin", "flow", "guster"]:
    plane("tex_pattern_" + t, texture(f"kaleidoscope_cookery:entity/pattern/{t}"), uv=(0, 0, 16, 16))
# ItemRenderReplacer：锅里的蜂蜜、鸡蛋，石磨上的油壶
for m in ["honey", "egg", "oil_in_millstone"]:
    EXTRA.append(model(f"kaleidoscope_cookery:item/{m}"))
# ChairBlockEntityRender / TableBlockEntityRender：铺的地毯
DYES = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]
for c in DYES:
    EXTRA.append(model(f"kaleidoscope_cookery:block/carpet/chair/{c}"))
    for pos in ["single", "left", "middle", "right"]:
        EXTRA.append(model(f"kaleidoscope_cookery:block/carpet/table/{c}_{pos}"))
# ChoppingBoardBlockEntityRender：砧板上切到第几刀的模型 chopping_board/<名字>/<刀数>
for ns, z in JARS.items():
    for n in sorted(z.namelist()):
        m = re.match(rf"assets/{ns}/models/(chopping_board/.+)\.json$", n)
        if m: EXTRA.append(model(f"{ns}:{m[1]}"))
# 屠宰工艺：肉钩 / 屠宰台上各阶段的整只模型（ButchercraftClient.RegisterExtraModels 把 models/meathook 下的全注册成独立模型），绞肉机的摇把
for n in sorted(JARS["butchercraft"].namelist()):
    m = re.match(r"assets/butchercraft/models/(meathook/.+)\.json$", n)
    # rabbit_head 贴图写的是不存在的 "rabbit"，配方里也没用到（配方写的 meathook/black_rabbit_head 等都没有模型）
    if m and m[1] != "meathook/rabbit_head": EXTRA.append(model(f"butchercraft:{m[1]}"))
# 屠宰工艺的动物头（SkullBlockRenderer.SKIN_BY_TYPE）：活的照 1.21.1 原版的生物贴图（头的 UV 是照旧排法做的，一律取 1.21.1 的），骷髅用模组自己的
def old_tex(path):
    files[f"textures/food_mc/{path}.png"] = OLD.read(f"assets/minecraft/textures/{path}.png")
    return f"food_mc/{path}"
BC_HEADS = {"cow": old_tex("entity/cow/cow"), "chicken": old_tex("entity/chicken"), "goat": old_tex("entity/goat/goat"), "pig": old_tex("entity/pig/pig"), "sheep": old_tex("entity/sheep/sheep"),
            "rabbit_black": old_tex("entity/rabbit/black"), "rabbit_brown": old_tex("entity/rabbit/brown"), "rabbit_gold": old_tex("entity/rabbit/gold"), "rabbit_salt": old_tex("entity/rabbit/salt"),
            "rabbit_splotched": old_tex("entity/rabbit/white_splotched"), "rabbit_white": old_tex("entity/rabbit/white")}
for a in ["cow", "chicken", "goat", "pig", "rabbit", "sheep"]: BC_HEADS[f"{a}_skull"] = texture(f"butchercraft:entity/{a}")
for k, t in BC_HEADS.items(): plane("tex_bc_head_" + k, t, uv=(0, 0, 16, 16))
# 屠宰工艺的穿戴（ArmorMaterial.Layer：头、胸、脚 layer_1，腿 layer_2）
for n in sorted(JARS["butchercraft"].namelist()):
    m = re.match(r"assets/butchercraft/textures/models/armor/(\w+_layer_\d)\.png$", n)
    if m: plane("tex_bc_armor_" + m[1], texture(f"butchercraft:models/armor/{m[1]}"), uv=(0, 0, 16, 16))
open(ENG + "/world/data/food_models.txt", "w", encoding="utf8").write("\n".join(EXTRA))
# 界面、粒子、实体、盔甲贴图（后面做机器、界面时用）
for ns, z in JARS.items():
    for n in z.namelist():
        m = re.match(rf"assets/{ns}/textures/((gui|particle|entity|models|mob_effect|item)/.*\.png(\.mcmeta)?)$", n)
        if m: files.setdefault(f"textures/{SHORT[ns]}/{m[1]}", z.read(n))
# 声音
snd = {}
for ns, z in JARS.items():
    p = f"assets/{ns}/sounds.json"
    if p not in z.namelist(): continue
    for k, v in js(z.read(p)).items():
        out = []
        for x in v["sounds"]:
            name = x if isinstance(x, str) else x["name"]
            sns, sp = name.split(":", 1) if ":" in name else ("minecraft", name)
            if sns == "minecraft": out.append(sp); continue
            o = f"{SHORT[sns]}/{sp}"
            b = jread(sns, f"assets/{sns}/sounds/{sp}.ogg")
            if b is None: missing.add("sound " + name); continue
            files[f"sounds/{o}.ogg"] = b
            out.append(o if isinstance(x, str) else dict(x, name=o))
        snd[f"{SHORT[ns]}.{k}"] = {"sounds": out}
files["food_sounds.json"] = json.dumps(snd).encode()
files["food_lang.json"] = json.dumps({k: v for k, v in lang.items() if not re.match(r"(block|item)\.", k)}, ensure_ascii=False, separators=(",", ":")).encode()
print("找不到的资源：", sorted(missing)[:40], len(missing))
o = bytearray(struct.pack("<H", len(files)))
for k, v in files.items(): o += struct.pack("<H", len(k.encode())) + k.encode() + struct.pack("<I", len(v)) + v
open(ENG + "/assets/data/food.bin", "wb").write(o)
print("外观文件", len(files), "字节", len(o))

# ---------------- 标签 ----------------
def tag_sources(kind):
    """标签名 → 原始值列表；名字：原版的不带命名空间，别的带（c:crops/tomato）"""
    raw = {}
    def add(z, prefix):
        for n in z.namelist():
            m = re.match(rf"data/([a-z0-9_]+)/tags/{kind}/(.+)\.json$", n)
            if not m: continue
            t = m[2] if m[1] == "minecraft" else f"{m[1]}:{m[2]}"
            j = js(z.read(n))
            vals = [x if isinstance(x, str) else x["id"] for x in j["values"]]
            if j.get("replace"): raw[t] = vals
            else: raw.setdefault(t, []).extend(vals)
    add(VJAR, ""); add(NEO, "")
    for z in JARS.values(): add(z, "")
    if kind == "block":
        # 1.21.1 的旧标签名 → 26.3 的；沃土耕地照 canSustainPlant 能种作物
        for old, new in [("mushroom_grow_block", "overrides_mushroom_light_requirement"), ("bamboo_plantable_on", "supports_bamboo")]:
            raw.setdefault(new, []).extend(raw.get(old, []))
        for t in ["supports_crops", "supports_vegetation"]:
            raw.setdefault(t, []).append("farmersdelight:rich_soil_farmland")
    return raw
def resolve(raw, known):
    out = {}
    def full(t, seen):
        if t in out: return out[t]
        r = []
        for v in raw.get(t, []):
            v = v.rstrip("?")
            if v[0] == "#":
                u = v[1:]; u = u[10:] if u.startswith("minecraft:") else u
                if u not in seen: r += full(u, seen | {u})
            else:
                n = our(v)
                if n and n in known and n not in r: r.append(n)
        out[t] = r
        return r
    for t in raw: full(t, {t})
    return out
new_items = {NAME[i["id"]] for i in facts["items"]}
all_items = have_items | new_items
itags = resolve(tag_sources("item"), all_items)
btags_all = resolve(tag_sources("block"), have_blocks | {NAME[b["id"]] for b in blocks})

# ---------------- 方块 ----------------
F = dict(LIGHT_PERMEABLE=64, CAN_OCCLUDE=1, SOLID_RENDER=2, COLLISION_FULL=4, REPLACEABLE=16, SHADE=32, SKY_DOWN=128, SUFFOCATING=512, RANDOM_TICK=2048, CONDUCTOR=4096, BLOCKS_MOTION=8192, LAVA=16384, SIGNAL=32768, ANALOG=65536)
def clip(bs):
    r = []
    for b in bs:
        c = [max(b[0], 0), b[1], max(b[2], 0), min(b[3], 1), b[4], min(b[5], 1)]
        if c[0] < c[3] - 1e-6 and c[2] < c[5] - 1e-6: r.append(c)
    return r
def faces(bs):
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
            center = all(g[i][k] for i in range(16) for k in range(16) if (7 <= (i if u != 1 else k) < 9) and (i if u == 1 else k) < 10)
            rigid = full
        bits |= (full | center << 1 | rigid << 2) << d * 3
    return bits
def cls_chain(classes, ns):
    out = []
    for c in classes:
        short = c.split(".")[-1]
        if re.search(r"\$\d+$", short): continue  # 匿名类
        short = short.split("$")[-1]
        # 1.21.1 → 26.3 改了名的原版类
        if c.startswith("net.minecraft."): short = {"BushBlock": "VegetationBlock", "FarmBlock": "FarmlandBlock"}.get(short, short)
        # 前缀看类在哪个模组里（玉米乐事的方块继承农夫乐事的类）
        own = "Fd" if c.startswith("vectorwing.farmersdelight.") else CLS.get(ns, "Md")
        out.append(short if c.startswith("net.minecraft.") else own + short)
    return ">".join(out)
out = bytearray()
def w(f, *a): out.extend(struct.pack("<" + f, *a))
def s(t): t = t.encode(); w("H", len(t)); out.extend(t)

# 页签
tabs = facts["tabs"]
w("B", len(tabs))
for t in tabs:
    key = t.get("title", t["id"])
    z, e = lang.get(key, ["", t["id"]])
    s(key); s(z or e); s(e); s(our(t["icon"]) or "stone")
shapes = []
def shape(bs):
    bs = [tuple(round(v, 5) for v in b) for b in bs]
    if bs not in shapes: shapes.append(bs)
    return shapes.index(bs)
PUSH = {"NORMAL": 0, "PUSH_ONLY": 1, "DESTROY": 2, "BLOCK": 3, "IGNORE": 4}
# 咱们没有的方块的声音换成最像的（下界木 → 橡木，锁链 → 铁栏杆，下界疣 → 小麦）
SOUND_FIX = {"air": "stone", "?": "lantern", "lodestone": "stone", "decorated_pot": "flower_pot", "crimson_planks": "oak_planks", "chain": "iron_bars", "nether_wart": "wheat"}
# 引燃 / 烧毁几率（FireBlock.setFlammable 和各方块重写的 getFireSpreadSpeed / getFlammability）
def flame(b):
    c = " ".join(b["classes"])
    if "WildCropBlock" in c: return (60, 100)
    if "RiceBaleBlock" in c or "StrawBaleBlock" in c: return (60, 20)
    if b["id"].startswith("butchercraft:") and "barn_wood" in b["id"]: return (5, 20)
    return (0, 0)
total = 0
w("H", len(blocks))
for b in blocks:
    ns = b["id"].split(":")[0]; n = NAME[b["id"]]
    s(n); z, e = name_of(b["id"]); s(z or e); s(e)
    s(cls_chain(b["classes"], ns))
    like = b["sound"].replace("minecraft:", ""); like = SOUND_FIX.get(like, like)
    assert like in have_blocks, (b["id"], like)
    s(like)
    vals = []
    w("B", len(b["properties"]))
    for p in b["properties"]:
        d = b["default"][p["name"]]; v = [d] + [x for x in p["values"] if x != d]
        vals.append((p["name"], v)); s(p["name"]); w("B", len(v))
        for x in v: s(x)
    w("fB3f", b["destroy_time"], b["requires_tool"], b["friction"], b["speed_factor"], b["jump_factor"])
    own = sorted(t for t, l in btags_all.items() if n in l)
    w("H", len(own)); [s(t) for t in own]
    ent = b["block_entity"] != ""
    w("B", 3 if ent and b["push_reaction"] == "NORMAL" else PUSH[b["push_reaction"]]); s(b["instrument"]); w("f", b["explosion_resistance"])
    w("BBB", 1 if b["offset"] else 0, *flame(b))
    byprops = {tuple(sorted(x["props"].items())): x for x in b["states"]}
    def each(i, cur):
        if i == len(vals): yield dict(cur); return
        for v in vals[i][1]: yield from each(i + 1, cur + [(vals[i][0], v)])
    for st in each(0, []):
        x = byprops[tuple(sorted(st.items()))]; total += 1
        col, outl = clip(x["collision"]), x["outline"]
        full = len(outl) == 1 and all(all(map(all, g)) for _, _, g in faces(outl))
        # 水稻（RiceBlock.getFluidState）永远泡在水里
        wet = st.get("waterlogged") == "true" or b["id"] == "farmersdelight:rice"
        solid = full and x["occludes"]
        fl = F["BLOCKS_MOTION"] if col else 0
        if solid: fl |= sum(F[k] for k in ("CAN_OCCLUDE", "SOLID_RENDER", "COLLISION_FULL", "SHADE", "SUFFOCATING", "CONDUCTOR"))
        else:
            fl |= F["LIGHT_PERMEABLE"]
            if not wet and not full: fl |= F["SKY_DOWN"]
        if b["ignited_by_lava"]: fl |= F["LAVA"]
        if b["replaceable"]: fl |= F["REPLACEABLE"]
        if x["random_ticks"]: fl |= F["RANDOM_TICK"]
        if x["signal_source"]: fl |= F["SIGNAL"]
        if ent or any(k in " ".join(b["classes"]) for k in ("FeastBlock", "PieBlock", "OrganicCompostBlock")): fl |= F["ANALOG"]
        occ = [1 if x["occludes"] and all(map(all, g)) else 0 for _, _, g in faces(clip(outl))] if not solid else [1] * 6
        w("HHBBIB6BI", shape(col), shape(outl), x["light"], 15 if solid else 1 if wet or full else 0, fl, 1 if wet else 0, *occ, sturdy(col))
w("H", len(shapes))
for sh in shapes:
    w("B", len(sh))
    for b6 in sh: w("6f", *b6)

# ---------------- 物品（按页签顺序）----------------
tab_of, order = {}, []
for k, t in enumerate(tabs):
    for it in t["items"]:
        if it["id"] not in tab_of: tab_of[it["id"]] = k; order.append(it["id"])
first_tab = {}
for k, t in enumerate(tabs): first_tab.setdefault(t["id"].split(":")[0], k)
byid = {i["id"]: i for i in facts["items"]}
order = [i for i in order if i in byid] + [i for i in byid if i not in tab_of]
block_owner = {}  # 方块 → 第一个指向它的物品；后来的不能再当方块物品（编号会撞）
plain = []
w("H", len(order))
for rid in order:
    i = byid[rid]; n = NAME[rid]; z, e = name_of(rid)
    c = i["components"] if isinstance(i["components"], dict) else {}
    blk = our(i["block"]) if i.get("block") else ""
    if blk and block_owner.setdefault(blk, n) != n: plain.append(n); blk = ""
    if blk and blk not in {NAME[b["id"]] for b in blocks}: blk = ""
    s(n); s(z or e); s(e); s(blk)
    w("BHB", c.get("minecraft:max_stack_size", 64), c.get("minecraft:max_damage", 0), tab_of.get(rid, first_tab.get(rid.split(":")[0], 0)))
open(ENG + "/world/data/food.bin", "wb").write(out)
print("页签", len(tabs), "方块", len(blocks), "状态", total, "外形", len(shapes), "物品", len(order), "字节", len(out))
print("和别的物品共用方块、只能当普通物品的：", plain)

# ---------------- 配方 ----------------
SWAP = {"quartz": "amethyst_shard", "glowstone_dust": "torch", "blaze_powder": "torch"}
needt, miss_ing = {}, {}
def ing(v, who):
    if isinstance(v, list):
        l = [x for x in (ing(x, who) for x in v) if x]
        return "|".join(l) or None
    if isinstance(v, str): v = {"tag": v[1:]} if v.startswith("#") else {"item": v}
    if "tag" in v:
        t = v["tag"]; t = t[10:] if t.startswith("minecraft:") else t
        if itags.get(t): needt[t] = itags[t]; return "#" + t
        miss_ing.setdefault("#" + t, who); return None
    if "item" in v:
        n = our(v["item"]); n = SWAP.get(n, n) if n not in all_items else n
        if n in all_items: return n
        miss_ing.setdefault(v["item"], who); return None
    if v.get("type") == "neoforge:compound": return ing(v["children"], who)
    if v.get("type") == "neoforge:difference":
        base, sub = ing(v["base"], who), ing(v["subtracted"], who)
        if not base: return None
        l = [x for x in (itags[base[1:]] if base[0] == "#" else base.split("|")) if x not in set((itags[sub[1:]] if sub and sub[0] == "#" else (sub or "").split("|")))]
        return "|".join(l) or None
    if "items" in v: return ing(v["items"], who)
    miss_ing.setdefault(json.dumps(v)[:80], who); return None
rules = {k: [] for k in ("shaped", "loose", "smelt", "campfire")}
special = {}
for ns, z in JARS.items():
    for p in sorted(z.namelist()):
        if not re.match(rf"data/{ns}/recipe/.*\.json$", p): continue
        j = js(z.read(p)); t = j.get("type", "")
        if "neoforge:conditions" in j and any("mod_loaded" in str(c) for c in j["neoforge:conditions"]): continue
        res_ = j.get("result", {})
        rid = res_.get("id") or res_.get("item") if isinstance(res_, dict) else res_
        o = our(rid) if isinstance(rid, str) else None
        k = res_.get("count", 1) if isinstance(res_, dict) else 1
        book = [j.get("category", "misc"), j.get("group", "")]
        if t == "minecraft:crafting_shaped":
            if o not in all_items: continue
            key = {a: ing(b, o) for a, b in j["key"].items()}
            if None in key.values(): continue
            pat = j["pattern"]; wide = max(map(len, pat))
            rules["shaped"].append([wide, [key.get(c, "") for row in pat for c in row.ljust(wide)], o, k] + book)
        elif t == "minecraft:crafting_shapeless":
            if o not in all_items: continue
            l = [ing(x, o) for x in j["ingredients"]]
            if None not in l: rules["loose"].append([l, o, k] + book)
        elif t in ("minecraft:smelting", "minecraft:campfire_cooking"):
            a = ing(j["ingredient"], o)
            if a and o in all_items: rules["smelt" if t.endswith("smelting") else "campfire"].append([a, o, j.get("cookingtime", 200)] + book)
        elif t.startswith(ns + ":") or t.startswith("farmersdelight:") or t.startswith("kaleidoscope_cookery:"):
            special.setdefault(t, []).append(j)
print({k: len(v) for k, v in rules.items()}, "模组配方", {k: len(v) for k, v in special.items()})
print("缺原料（配方没要）：", sorted(miss_ing)[:60], len(miss_ing))

# ---------------- 掉落（1.21.1 的写法）----------------
def cond1(c):
    t = c["condition"].replace("minecraft:", "")
    if t in ("all_of", "any_of"):
        a = t == "all_of"; l = [cond1(x) for x in c["terms"]]
        if (not a) in l: return not a
        l = [x for x in l if x is not a]
        return a if not l else l[0] if len(l) == 1 else {"all" if a else "any": l}
    if t == "inverted":
        x = cond1(c["term"]); return (not x) if isinstance(x, bool) else {"not": x}
    if t == "block_state_property": return {"block": our(c["block"]), "state": c.get("properties", {})}
    if t == "location_check":
        b = c.get("predicate", {}).get("block", {}); bl = b.get("blocks")
        return {"dy": c.get("offsetY", 0), "block": [our(x) for x in bl] if isinstance(bl, list) else our(bl or ""), "state": b.get("state", {})} if bl else True
    if t == "table_bonus": return {"chance": c["chances"][0]}
    if t in ("random_chance", "random_chance_with_enchanted_bonus"): return {"chance": c.get("chance", c.get("unenchanted_chance", 1))}
    if t == "match_tool":
        it = c.get("predicate", {}).get("items")
        if isinstance(it, str): return ("#" + (it[11:] if it.startswith("#minecraft:") else it[1:])) if it.startswith("#") else our(it)
        if isinstance(it, list) and it: return {"any": [our(x) for x in it]}
        if c.get("predicate", {}).get("predicates", {}).get("minecraft:enchantments"): return False  # 精准采集
        return True
    return True
def conds(o):
    l = [cond1(x) for x in o.get("conditions", [])]
    if False in l: return False
    l = [x for x in l if x is not True]
    return True if not l else l[0] if len(l) == 1 else {"all": l}
def num1(n):
    if isinstance(n, (int, float)): return int(n)
    t = n.get("type", "minecraft:uniform").replace("minecraft:", "")
    if t == "constant": return int(n["value"])
    return ["u", n["min"], n["max"]] if t == "uniform" else ["b", n["n"], n["p"]]
def funcs(o):
    r = []
    for f in o.get("functions", []):
        t = f["function"].replace("minecraft:", ""); c = conds(f)
        if c is False: continue
        if t == "set_count": x = ["add" if f.get("add") else "set", num1(f["count"])]
        elif t == "apply_bonus" and f.get("formula", "").endswith("binomial_with_bonus_count"): x = ["add", ["b", f["parameters"]["extra"], f["parameters"]["probability"]]]
        elif t == "limit_count": x = ["max", f["limit"].get("max", 64) if isinstance(f["limit"], dict) else f["limit"]]
        else: continue
        r.append(x + [c] if c is not True else x)
    return r
def entry1(e, extra):
    c = conds(e)
    if c is False: return None
    t = e["type"].replace("minecraft:", "")
    if t == "alternatives":
        l = [x for x in (entry1(q, extra) for q in e["children"]) if x]
        if not l: return None
        r = {"alt": l}
    elif t == "item":
        # 酒馆的水瓶方块掉原版的水瓶（minecraft:potion 带水），咱们是 water_bottle
        n = "water_bottle" if e["name"] == "minecraft:potion" else our(e["name"])
        r = {"item": n if n in all_items else None}
        f = funcs(e) + extra
        if f: r["mod"] = f
    else: return None
    if c is not True: r["if"] = c
    return r
loot = {}
for b in blocks:
    ns, p = b["id"].split(":"); n = NAME[b["id"]]
    raw = JARS[ns].read(f"data/{ns}/loot_table/blocks/{p}.json") if f"data/{ns}/loot_table/blocks/{p}.json" in JARS[ns].namelist() else None
    if raw is None: loot[n] = []; continue
    j = js(raw); pools = []
    for q in j.get("pools", []):
        c = conds(q)
        if c is False: continue
        l = [x for x in (entry1(e, funcs(q) + funcs(j)) for e in q["entries"]) if x]
        if not l: continue
        r = {"e": l}
        rolls = q.get("rolls", 1)
        if rolls != 1: r["n"] = num1(rolls)
        if c is not True: r["if"] = c
        pools.append(r)
    loot[n] = 1 if pools == [{"e": [{"item": n}]}] else pools
# 屠宰工艺：肉钩、屠宰台每一刀掉的，屠宰刀宰动物掉的（按 loot_table 名字查，比如 butchercraft:meat_hook/skin_cow）
def pools_of(j):
    pools = []
    for q in j.get("pools", []):
        c = conds(q)
        if c is False: continue
        l = [x for x in (entry1(e, funcs(q) + funcs(j)) for e in q["entries"]) if x]
        if not l: continue
        r = {"e": l}
        rolls = q.get("rolls", 1)
        if rolls != 1: r["n"] = num1(rolls)
        if c is not True: r["if"] = c
        pools.append(r)
    return pools
for n in sorted(JARS["butchercraft"].namelist()):
    m = re.match(r"data/butchercraft/loot_table/((?:meat_hook|butcherblock|butcher_knife)/\w+)\.json$", n)
    if m: loot[f"butchercraft:{m[1]}"] = pools_of(js(JARS["butchercraft"].read(n)))
used_tags = {x[1:] for x in re.findall(r'"#([^"|]+)', json.dumps(rules))} | {x for x in re.findall(r'"#([^"]+)"', json.dumps(loot))}
# 燃料、堆肥（NeoForge 数据表）、合成剩余物
fuel, compost = {}, {}
for ns, z in JARS.items():
    for f, dst, key, mul in (("furnace_fuels", fuel, "burn_time", 1), ("compostables", compost, "chance", 100)):
        p = f"data/neoforge/data_maps/item/{f}.json"
        if p not in z.namelist(): continue
        j = js(z.read(p))
        for k, v in j["values"].items():
            l = itags.get(k[1:] if not k.startswith("#minecraft:") else k[11:], []) if k[0] == "#" else [our(k)]
            for n in l:
                if n in new_items: dst[n] = round(v[key] * mul)
        for k in j.get("remove", []): dst.pop(our(k), None)
fuel["oil"] = 1600  # OilItem.getBurnTime
rules["fuel"], rules["compost"] = fuel, compost
rules["remain"] = {NAME[i["id"]]: our(i["remainder"]) for i in facts["items"] if i.get("remainder") and i["id"] not in MERGE and our(i["remainder"]) in all_items}
old_tags = set()
for f in ("rules", "mob_rules", "gun_rules", "furniture_rules", "backpack_rules", "warborn_rules"):
    old_tags |= set(json.load(open(f"{ENG}/sim/data/{f}.json", encoding="utf8")).get("tags", {}))
MODNS = ("farmersdelight", "corn_delight", "kaleidoscope_cookery", "kaleidoscope_grilling", "kaleidoscope_tavern", "butchercraft")
rules["tags"] = {t: itags[t] for t in sorted(set(needt) | used_tags | {t for t in itags if t.split(":")[0] in MODNS}) if t in itags and itags[t] and t not in old_tags}
rules["loot"] = loot
# 森罗烧烤 StrippingHandler：斧头削花椒原木变去皮橡木原木（axis 照留）
rules["axe"] = {"pepper_log": ["stripped_oak_log", "item.axe.strip"]}
# 模组自己的方块标签（里面有原版方块，food.bin 只给新方块记了标签）：sim 里按名字查
rules["block_tags"] = {t: l for t, l in sorted(btags_all.items()) if t.split(":")[0] in ("farmersdelight", "corn_delight", "kaleidoscope_cookery", "kaleidoscope_grilling", "kaleidoscope_tavern", "butchercraft") and l}
json.dump(rules, open(ENG + "/sim/data/food_rules.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
# 模组配方：原料（含标签）直接换成咱们的物品名列表，产物换成 [名字, 个数]；缺东西的整条不要
ABILITY = {"knife_dig": "farmersdelight:tools/knives", "axe_strip": "axes", "axe_dig": "axes", "shovel_dig": "shovels", "pickaxe_dig": "pickaxes", "shears_dig": "c:tools/shear", "hoe_dig": "hoes", "sword_dig": "swords"}
def names_of(x):
    if not x: return None
    return list(itags.get(x[1:], [])) if x[0] == "#" else x.split("|")
def stack_of(r):
    if isinstance(r, dict) and "item" in r and isinstance(r["item"], dict):
        st = stack_of(r["item"])
        return st and st + ([r["chance"]] if "chance" in r else [])
    rid = r.get("id") or r.get("item") if isinstance(r, dict) else r
    n = our(rid) if isinstance(rid, str) else None
    if n not in all_items: return None
    return [n, r.get("count", 1) if isinstance(r, dict) else 1]
def norm(j):
    o = dict(j)
    for k in ("ingredients",):
        if k in o:
            l = [names_of(ing(x, k)) for x in o[k]]
            if None in l: return None
            o[k] = l
    for k in ("ingredient", "carrier", "attachment", "carcass"):
        if k in o and o[k] != []:
            l = names_of(ing(o[k], k))
            if not l: return None
            o[k] = l
    if "result" in o:
        r = o["result"]
        if isinstance(r, list):
            l = [stack_of(x) for x in r]
            if None in l: return None
            o["result"] = l
        elif isinstance(r, dict) and ("id" in r or "item" in r):
            st = stack_of(r)
            if not st: return None
            o["result"] = st
    if "tool" in o and isinstance(o["tool"], (list, dict)):
        tl = o["tool"] if isinstance(o["tool"], list) else [o["tool"]]
        names = []
        for t in tl:
            if t.get("type") == "farmersdelight:item_ability":
                t = {"tag": ABILITY.get(t["action"], "")}
            names += names_of(ing(t, "tool")) or []
        o["tools"] = sorted(set(names))
    if "container" in o and isinstance(o["container"], dict):
        st = stack_of(o["container"]); o["container"] = st[0] if st else None
    # 屠宰工艺 AnimatedRecipeItemUse：每一步的工具（名字列表）、几个、几下、掉落表、效果 [名字, 刻, 等级, 概率]（缺省 100 / 1 / 0.1）、
    # 模型 [是方块模型, 方块模型路径或物品名, [位置 xyz, 旋转 xyz, 缩放 xyz]]，每个轴 AnimatedFloat = [min, max, offset, speed, loop, pingpong]
    if isinstance(o.get("tools"), list) and o["tools"] and isinstance(o["tools"][0], dict):
        steps = []
        for t in o["tools"]:
            names = names_of(ing(t["tool"], "tool"))
            if not names: return None
            fx = [[e["location"].split(":")[1], e.get("duration", 100), e.get("amplification", 1), e.get("chance", 0.1)] for e in t.get("effects", [])]
            ms = []
            for mo in t.get("models", []):
                a = mo.get("animation", {})
                af = lambda v: [v.get("min", 0.0), v.get("max", 0.0), v.get("offset", 0.0), v.get("speed", 0.0), v.get("loop", False), v.get("pingpong", False)]
                anim = [[af(a.get(k, {}).get(x, {})) for x in "xyz"] for k in ("location", "rotation", "scale")]
                if mo.get("IsBlock"):
                    ms.append([True, model(mo["location"]), anim])
                elif our(mo["location"]) in all_items:
                    ms.append([False, our(mo["location"]), anim])
            steps.append({"tool": names, "count": t["count"], "uses": t["uses"], "loot": t["loot_table"], "effects": fx, "models": ms})
        o["tools"] = steps
    return o
out_r = {}
for t, v in special.items():
    l = [x for x in (norm(fix(x)) for x in v) if x is not None]
    out_r[t] = l
print("模组配方能用的", {t: f"{len(out_r[t])}/{len(v)}" for t, v in special.items() if len(out_r[t]) != len(v)})
json.dump(out_r, open(ENG + "/sim/data/food_recipes.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))

# ---------------- 能吃的 ----------------
foods = {}
for i in facts["items"]:
    c = i["components"] if isinstance(i["components"], dict) else {}
    f = c.get("minecraft:food")
    if not f: continue
    n = NAME[i["id"]]
    if i["id"] in MERGE: continue
    left = f.get("using_converts_to", {}).get("id") if isinstance(f.get("using_converts_to"), dict) else None
    left = our(left) if left else (our(i["remainder"]) if i.get("remainder") else None)
    eff = [[e["effect"]["id"].split(":")[1], e["effect"].get("duration", 0), e["effect"].get("amplifier", 0), e.get("probability", 1.0)] for e in f.get("effects", [])]
    drink = any("Drink" in x for x in i["classes"])
    foods[n] = [f["nutrition"], f["saturation"], bool(f.get("can_always_eat")), round(f.get("eat_seconds", 1.6) * 20), left, drink, eff]
# 没有 minecraft:food 但能喝的：森罗的茶（TeacupRegistry：喝完剩空杯）、陶罐奶茶（剩花盆，解坏效果）；
# IHasContainer.getContainerItem 的竹筒饭（剩竹子）
KC_SRC = f"{LIB}/kaleidoscope_cookery/反编译源码/com/github/ysbbbbbb/kaleidoscopecookery"
VANILLA_FX = {"MOVEMENT_SPEED": "speed", "JUMP": "jump_boost", "DIG_SPEED": "haste", "DIG_SLOWDOWN": "mining_fatigue", "DAMAGE_RESISTANCE": "resistance", "MOVEMENT_SLOWDOWN": "slowness", "CONFUSION": "nausea"}
t = open(KC_SRC + "/init/registry/TeacupRegistry.java", encoding="utf8").read()
for m in re.finditer(r'registerTeacupData\(\s*"(\w+)",(.*?)\s*\);', t, re.S):
    eff = []
    for e in re.finditer(r"new MobEffectInstance\((?:MobEffects|ModEffects)\.(\w+),\s*(\d+)(?:,\s*(\d+))?\)\)(?:,\s*([\d.]+)F)?", m[2]):
        eff.append([VANILLA_FX.get(e[1], e[1].lower()), int(e[2]), int(e[3] or 0), float(e[4] or 1.0)])
    foods[m[1]] = [0, 0.0, True, 32, "empty_cup", True, eff]
foods["clay_pot_milk_tea"] = [0, 0.0, True, 32, "flower_pot", True, []]
foods["bamboo_tube_rice"][4] = "bamboo"
# 森罗烧烤：效果写在物品类里（EffectFoodItem…）和 grilling/skewers.json 里（烤串，数据优先；列了但没写效果的就没有）
KG_SRC = f"{LIB}/kaleidoscope_grilling/反编译源码/cn/breezeth/kaleidoscope_grilling"
mi = open(KG_SRC + "/registry/ModItems.java", encoding="utf8").read()
for m in re.finditer(r'"(\w+)",\s*\(\) -> new (?:EffectFoodItem|DualEffectFoodItem)\((.*?)\)\s*\);', mi, re.S):
    if m[1] in foods:
        foods[m[1]][6] = [[e, int(d), 0, 1.0] for e, d in re.findall(r'(?:cookeryEffect|grillingEffect|withDefaultNamespace)\("(\w+)"\),\s*(\d+)', m[2])]
foods["wedding_candy"][6] = [["invincible", 300, 0, 1.0]]
foods["mysterious_skewer"][6] = [["nausea", 100, 0, 1.0]]
foods["dark_grilling"][6] = [["blindness", 200, 0, 1.0]]
sk = json.load(open(f"{LIB}/kaleidoscope_grilling/反编译源码/data/kaleidoscope_grilling/grilling/skewers.json", encoding="utf8"))
for e in sk["skewers"]:
    n = e["id"].split(":")[1]
    if n in foods and e.get("effect"):
        foods[n][6] = [[e["effect"].split(":")[1], e["effect_seconds"] * 20, 0, 1.0]]
# 烤串配方（SkewerRecipes）：[[生串, 烤好的, [[每格能穿的：物品名 或 #标签]...]]...]
kg_sk = []
for e in sk["skewers"]:
    if not e.get("ingredients") or not e.get("cooked_result"): continue
    sel = [[x if x.startswith("#") else (our(x) or "?") for x in slot] for slot in e["ingredients"]]
    kg_sk.append([our(e["id"]), our(e["cooked_result"]), sel])
json.dump(kg_sk, open(ENG + "/sim/data/kg_skewers.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
print("烤串配方", len(kg_sk), [x for x in kg_sk if any("?" in s for s in x[2])])
print("烤串效果", {k: foods[k][6] for k in foods if k.startswith("grilled_")})
print("茶", {k: foods[k][6] for k in foods if foods[k][4] == "empty_cup"})
# 森罗酒馆：酒（DrinkBlockItem，喝完剩空酒瓶）、鸡尾酒（CocktailBlockItem，剩空杯）、果汁桶（JuiceBucketItem，剩桶）都是喝 32 刻，
# 不给饱食；效果在 datamap/drink_effect/<名字>.json，按酿造等级（1..6）各一组 → sim/data/kt_drinks.json
KT_SRC = f"{LIB}/kaleidoscope_tavern/反编译源码"
kt_drinks = {}
for f in sorted(glob.glob(f"{KT_SRC}/data/kaleidoscope_tavern/datamap/drink_effect/*.json")):
    j = json.load(open(f, encoding="utf8"))
    kt_drinks[our(j["item"])] = [[[e["effect"].split(":")[1], e["duration"], e.get("amplifier", 0), e.get("probability", 1.0)] for e in lvl] for lvl in j["effects"]]
json.dump(kt_drinks, open(ENG + "/sim/data/kt_drinks.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
for i in facts["items"]:
    if not i["id"].startswith("kaleidoscope_tavern:"): continue
    cls = [c.split(".")[-1] for c in i["classes"]]
    left = "empty_bottle" if "DrinkBlockItem" in cls else "empty_glassware" if "CocktailBlockItem" in cls else "bucket" if "JuiceBucketItem" in cls else None
    if left: foods[NAME[i["id"]]] = [0, 0.0, True, 32, left, True, []]
print("酒馆的酒", len(kt_drinks), sorted(n for n in foods if foods[n][4] in ("empty_bottle", "empty_glassware")))
json.dump(foods, open(ENG + "/sim/data/food_items.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
print("能吃的", len(foods))

# ---------------- 摆在桌上一口口吃的菜（森罗 FoodBiteRegistry：方块的营养和手里吃的不一样） ----------------
MOJ = {"MOVEMENT_SPEED": "speed", "MOVEMENT_SLOWDOWN": "slowness", "JUMP": "jump_boost", "DIG_SPEED": "haste", "DIG_SLOWDOWN": "mining_fatigue",
       "CONFUSION": "nausea", "DAMAGE_BOOST": "strength", "DAMAGE_RESISTANCE": "resistance", "HEAL": "instant_health", "HARM": "instant_damage"}
KCSRC = f"{LIB}/kaleidoscope_cookery/反编译源码/com/github/ysbbbbbb/kaleidoscopecookery"
mf = open(f"{KCSRC}/init/ModFoods.java", encoding="utf8").read()
reg_src = open(f"{KCSRC}/init/registry/FoodBiteRegistry.java", encoding="utf8").read()
bites = {}
for name, const in re.findall(r'registerFoodData\(\s*"(\w+)",\s*FoodBiteRegistry\.FoodData\.create\w*\(\d+, ModFoods\.(\w+)_BLOCK', reg_src):
    m = re.search(rf"FoodProperties {const}_BLOCK = new Builder\(\)(.*?)\.build\(\);", mf, re.S)
    if not m: continue
    b = m[1]
    n = int(re.search(r"\.nutrition\((\d+)\)", b)[1])
    k = float(re.search(r"\.saturationModifier\(([\d.]+)F?\)", b)[1])
    eff = []
    for e, args, prob in re.findall(r"MobEffectInstance\((?:MobEffects|ModEffects)\.(\w+), ([\d, ]+)\), ([\d.]+)F", b):
        a = [int(x) for x in args.split(",")]
        eff.append([MOJ.get(e, e.lower()), a[0], a[1] if len(a) > 1 else 0, float(prob)])
    key = f"kaleidoscope_cookery:{name}"
    bites[NAME.get(key, name)] = [n, round(n * k * 2, 4), ".alwaysEdible()" in b, eff]
json.dump(bites, open(ENG + "/sim/data/food_bites.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
print("桌上吃的菜", len(bites))

# ---------------- Java 写的盒子模型（ModelPart：石磨、冷切火腿、茶壶、酒桶、动物头……） ----------------
# 照着 createBodyLayer 抄成 JSON：{类名: {"tex": [宽, 高], "parts": [[名字, 父, 轴心xyz, 旋转xyz, [[u, v, x, y, z, w, h, d, 膨胀, 镜像]...]]]}}
def java_boxes(src):
    out = {}
    for path in glob.glob(src + "/**/*.java", recursive=True):
        t = open(path, encoding="utf8").read()
        m = re.search(r"LayerDefinition createBodyLayer\(\)\s*\{(.*?)return LayerDefinition\.create\(\w+,\s*(\d+),\s*(\d+)\)", t, re.S)
        if not m: continue
        body = m[1]
        root = re.search(r"PartDefinition (\w+) = \w+\.getRoot\(\);", body)
        names = {root[1]: ""} if root else {}
        parts = []
        f = r"(-?[\d.]+)F?"
        for s in re.finditer(r"(?:PartDefinition (\w+) = )?(\w+)\.addOrReplaceChild\(\s*\"(\w+)\",\s*(CubeListBuilder\.create\(\).*?),\s*(PartPose\.\w+(?:\([^)]*\))?)\s*\);", body, re.S):
            var, parent, name, cubes, pose = s.groups()
            boxes = []
            u = v = 0; mirror = False
            for c in re.finditer(r"\.texOffs\((-?\d+),\s*(-?\d+)\)|\.mirror\((\w*)\)|\.addBox\(([^;]*?)\)(?=\s*(?:\.|,\s*PartPose|$))", cubes, re.S):
                if c[1] is not None: u, v = int(c[1]), int(c[2])
                elif c[3] is not None: mirror = c[3] != "false"
                else:
                    a = c[4]
                    a = re.sub(r"^\s*\"\w+\",\s*", "", a)
                    g = re.search(r"new CubeDeformation\((-?[\d.]+)F?(?:,\s*(-?[\d.]+)F?,\s*(-?[\d.]+)F?)?\)", a)
                    infl = [float(g[1])] * 3 if g and not g[2] else ([float(g[1]), float(g[2]), float(g[3])] if g else [0.0] * 3)
                    nums = [float(x) for x in re.findall(r"-?\d+(?:\.\d+)?", re.sub(r"new CubeDeformation\([^)]*\)|CubeDeformation\.NONE", "", a))]
                    if len(nums) < 6: continue
                    boxes.append([u, v] + nums[:6] + [infl, mirror])
            pv = [float(x) for x in re.findall(r"-?\d+(?:\.\d+)?", pose)] if "(" in pose else []
            piv = pv[:3] if pose.startswith("PartPose.offset") else [0, 0, 0]
            rot = pv[3:6] if "offsetAndRotation" in pose else (pv[:3] if pose.startswith("PartPose.rotation") else [0, 0, 0])
            parts.append([name, names.get(parent, parent), piv + [0] * (3 - len(piv)), rot + [0] * (3 - len(rot)), boxes])
            if var: names[var] = name
        out[os.path.basename(path)[:-5]] = {"tex": [int(m[2]), int(m[3])], "parts": parts}
    return out
BOXES = {}
for d in ["kaleidoscope_cookery", "kaleidoscope_tavern", "butchercraft"]:
    BOXES.update(java_boxes(f"{LIB}/{d}/反编译源码"))
# 屠宰工艺的穿戴（HumanoidModel 子类 createLayer(deformation)）：先是 HumanoidModel.createMesh 的六块（膨胀 = 注册时给的 INNER 0.5 / OUTER 1.0），
# 再按 addOrReplaceChild 换掉同名的（换掉的连孩子一起没了）。贴图大小也看注册（ButchercraftModClientEvents.registerLayerDefinitions）。
BCSRC = f"{LIB}/butchercraft/反编译源码/com/lance5057/butchercraft"
_reg = open(BCSRC + "/ButchercraftModClientEvents.java", encoding="utf8").read()
for cls, deform, w, h in re.findall(r"LayerDefinition\.create\((\w+)\.createLayer\(LayerDefinitions\.(INNER|OUTER)_ARMOR_DEFORMATION\),\s*(\d+),\s*(\d+)\)", _reg):
    t = open(f"{BCSRC}/armor/models/{cls}.java", encoding="utf8").read()
    g = 0.5 if deform == "INNER" else 1.0
    y = float(re.search(r"HumanoidModel\.createMesh\(\w+,\s*(-?[\d.]+)F?\)", t)[1])
    body = re.search(r"createLayer\(CubeDeformation \w+\)\s*\{(.*?)return meshdefinition;", t, re.S)[1]
    fake = f"LayerDefinition createBodyLayer() {{{body}return LayerDefinition.create(meshdefinition, {w}, {h})"
    import tempfile, shutil
    tdir = tempfile.mkdtemp()
    open(f"{tdir}/bc_armor_{cls}.java", "w", encoding="utf8").write(fake)
    parts = java_boxes(tdir).get(f"bc_armor_{cls}", {"parts": []})["parts"]
    shutil.rmtree(tdir)
    G = [g] * 3
    base = [["head", "", [0, y, 0], [0, 0, 0], [[0, 0, -4, -8, -4, 8, 8, 8, G, False]]],
            ["hat", "", [0, y, 0], [0, 0, 0], [[32, 0, -4, -8, -4, 8, 8, 8, [g + 0.5] * 3, False]]],
            ["body", "", [0, y, 0], [0, 0, 0], [[16, 16, -4, 0, -2, 8, 12, 4, G, False]]],
            ["right_arm", "", [-5, 2 + y, 0], [0, 0, 0], [[40, 16, -3, -2, -2, 4, 12, 4, G, False]]],
            ["left_arm", "", [5, 2 + y, 0], [0, 0, 0], [[40, 16, -1, -2, -2, 4, 12, 4, G, True]]],
            ["right_leg", "", [-1.9, 12 + y, 0], [0, 0, 0], [[0, 16, -2, 0, -2, 4, 12, 4, G, False]]],
            ["left_leg", "", [1.9, 12 + y, 0], [0, 0, 0], [[0, 16, -2, 0, -2, 4, 12, 4, G, True]]]]
    out = list(base)
    for p in parts:
        k = next((i for i, q in enumerate(out) if q[0] == p[0] and q[1] == p[1]), None)
        if k is None: out.append(p); continue
        out = [q for q in out if q[1] != p[0]]  # 换掉的部件的孩子
        k = next(i for i, q in enumerate(out) if q[0] == p[0] and q[1] == p[1])
        out[k] = p
    # 孩子要排在父亲后面（BoxModel 按名字找已经出现过的父亲）
    order = []
    def put(name):
        for q in out:
            if q[1] == name and q not in order: order.append(q); put(q[0])
    put("")
    BOXES["BcArmor." + cls] = {"tex": [int(w), int(h)], "parts": order}
json.dump(BOXES, open(ENG + "/client/data/food_boxes.json", "w", encoding="utf8"), separators=(",", ":"))
print("盒子模型", {k: sum(len(p[4]) for p in v["parts"]) for k, v in BOXES.items()})

# ---------------- Java 写的关键帧动画（AnimationDefinition：垃圾桶、茶壶、摇酒壶……） ----------------
# {类名.字段名: {"len": 秒, "loop": 是否循环, "ch": [[部件, "rotation"|"position"|"scale", [[时刻, [x, y, z], 0=线性 1=CATMULLROM]...]]]}}
# 数值照 KeyframeAnimations：degreeVec 换弧度，posVec 的 y 取反，scaleVec 减 1。
def java_anims(src):
    out = {}
    num = r"(-?[\d.]+)F?"
    for path in glob.glob(src + "/**/*.java", recursive=True):
        t = open(path, encoding="utf8").read()
        if "AnimationDefinition" not in t: continue
        cls = os.path.basename(path)[:-5]
        for d in re.finditer(r"AnimationDefinition (\w+) = Builder\.withLength\(" + num + r"\)(.*?)\.build\(\);", t, re.S):
            chans = []
            for c in re.finditer(r"\.addAnimation\(\s*\"(\w+)\",\s*new AnimationChannel\(\s*Targets\.(\w+),\s*new Keyframe\[\]\s*\{(.*?)\}\s*\)\s*\)", d[3], re.S):
                keys = []
                for k in re.finditer(r"new Keyframe\(\s*" + num + r",\s*KeyframeAnimations\.(\w+)\(\s*" + num + r",\s*" + num + r",\s*" + num + r"\),\s*Interpolations\.(\w+)\)", c[3]):
                    x, y, z = float(k[3]), float(k[4]), float(k[5])
                    if k[2] == "degreeVec": v = [math.radians(x), math.radians(y), math.radians(z)]
                    elif k[2] == "posVec": v = [x, -y, z]
                    else: v = [x - 1, y - 1, z - 1]
                    keys.append([float(k[1]), [round(a, 6) for a in v], 1 if k[6] == "CATMULLROM" else 0])
                chans.append([c[1], c[2].lower(), keys])
            out[f"{cls}.{d[1]}"] = {"len": float(d[2]), "loop": ".looping()" in d[3], "ch": chans}
    return out
ANIMS = {}
for d in ["kaleidoscope_cookery", "kaleidoscope_tavern", "kaleidoscope_grilling", "butchercraft"]:
    ANIMS.update(java_anims(f"{LIB}/{d}/反编译源码"))
json.dump(ANIMS, open(ENG + "/client/data/food_anims.json", "w", encoding="utf8"), separators=(",", ":"))
print("关键帧动画", {k: len(v["ch"]) for k, v in ANIMS.items()})
