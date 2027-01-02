# 屠宰工艺（Butchercraft）的素材 → mods/butchercraft。用法：python -I 导出.py <资源库\butchercraft>（里面有 原始文件/*.jar、反编译源码/）
# - assets/、data/：方块状态、模型、贴图、文字、掉落、合成、标签，命名空间照原模组
# - tables/blocks.json：方块表（类、属性、每个状态的外形和光照）和物品表；tables/recipes.json：肉钩、屠宰台、绞肉机的配方
# - tables/boxes.json：动物头和衣服的盒子模型；src/resources.in：上面这些文件的清单
#
# 模型里用到的原版动物贴图不写进来，运行时从 26.3 的 jar 读。猪羊鸡山羊的和 1.21.1 一样，只是图变高了；兔子换了模型，
# 按盒子一块对一块换过去（RABBIT）。
import collections, glob, gzip, json, math, os, re, shutil, sys, zipfile
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.realpath(__file__)))
# 下文会清空旧资源，拒绝在脱离所属模组的副本里运行。
if os.path.basename(os.path.dirname(os.getcwd())) != "butchercraft" or not os.path.isfile("../Cargo.toml"):
    sys.exit("导出脚本不在 butchercraft 模组目录下")
ENG = "../../../crates"
MOD = ".."
ID = "butchercraft"
NS = ID + ":"
VJAR = zipfile.ZipFile(os.path.expandvars(r"%USERPROFILE%/horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"))
JAR = zipfile.ZipFile(glob.glob(SRC + "/原始文件/*.jar")[0])
VN, JN = set(VJAR.namelist()), JAR.namelist()
def mini(v): return json.dumps(v, ensure_ascii=False, separators=(",", ":")).encode()
def js(p): return json.loads(JAR.read(p).decode("utf-8-sig"))
def short(s): return s.replace(NS, "").replace("minecraft:", "")
facts = json.load(gzip.open("../../../tools/食物导出/food_facts.json.gz", "rt", encoding="utf8"))
# 血的流体方块不要（还没有模组流体），桶留着
blocks = [b for b in facts["blocks"] if b["id"].startswith(NS) and b["id"] != NS + "blood_fluid_block"]
items = [i for i in facts["items"] if i["id"].startswith(NS)]
base = json.load(open(ENG + "/sim/data/rules.json", encoding="utf8"))
have, vtags = set(base["items"]), set(base["tags"])
names = {short(b["id"]) for b in blocks} | {short(i["id"]) for i in items}
out, missing = {}, collections.Counter()

# ---- 文字 ----
zh, en = js(f"assets/{ID}/lang/zh_cn.json"), js(f"assets/{ID}/lang/en_us.json")
out[f"assets/{ID}/lang/en_us.json"] = mini(en)
out[f"assets/{ID}/lang/zh_cn.json"] = mini(zh)
print("没译的", [k for k in en if k not in zh])

# ---- 原版动物贴图 ----
MOVED = {"chicken": "chicken/chicken_temperate", "cow/cow": "cow/cow_temperate", "pig/pig": "pig/pig_temperate"}
MOVED |= {f"rabbit/{c}": f"rabbit/rabbit_{c}" for c in ("black", "brown", "gold", "salt", "toast", "white", "white_splotched")}
TALLER = {"cow/cow", "pig/pig"}  # 64×32 → 64×64，内容还在上半边
# (旧的 u、v、宽、高、深) → (新的)。1.21.1 RabbitModel → 26.3 AdultRabbitModel；大腿、鼻子在新模型里没有单独的盒子，取身子侧面、头正中一格
RABBIT = [((0, 0, 6, 5, 10), (0, 0, 8, 6, 10)), ((32, 0, 5, 4, 5), (0, 16, 5, 5, 5)), ((58, 0, 2, 5, 1), (26, 0, 2, 5, 1)), ((52, 0, 2, 5, 1), (32, 0, 2, 5, 1)),
          ((52, 6, 3, 3, 2), (20, 16, 4, 4, 4)), ((8, 15, 2, 7, 2), (44, 18, 2, 4, 2)), ((0, 15, 2, 7, 2), (36, 18, 2, 4, 2)),
          ((30, 15, 2, 4, 5), None), ((16, 15, 2, 4, 5), None), ((26, 24, 2, 1, 7), (36, 24, 2, 1, 6)), ((8, 24, 2, 1, 7), (20, 24, 2, 1, 6)), ((32, 9, 1, 1, 1), "nose")]
def net(b):
    """盒子展开的六块：上、下、西、北、东、南。"""
    u, v, w, h, d = b
    return [(u + d, v, w, d), (u + d + w, v, w, d), (u, v + d, d, h), (u + d, v + d, w, h), (u + d + w, v + d, d, h), (u + 2 * d + w, v + d, w, h)]
def rabbit(r):
    """旧图上的一块（像素，x0 y0 x1 y1）→ 新图上的。"""
    x, y, w, h = min(r[0], r[2]), min(r[1], r[3]), abs(r[2] - r[0]), abs(r[3] - r[1])
    for a, b in RABBIT:
        for k, (u, v, fw, fh) in enumerate(net(a)):
            if u - 0.01 <= x and v - 0.01 <= y and x + w <= u + fw + 0.01 and y + h <= v + fh + 0.01:
                to = (7, 23, 1, 1) if b == "nose" else (2, 11, 7, 4) if b is None else net(b)[k]
                f = lambda p, o, n, s, t: s + (p - o) / n * t
                return [f(r[0], u, fw, to[0], to[2]), f(r[1], v, fh, to[1], to[3]), f(r[2], u, fw, to[0], to[2]), f(r[3], v, fh, to[1], to[3])]
    raise AssertionError(("兔子图上没有这一块", r))

# ---- 外观 ----
done = set()
def split(ref): return ref.split(":", 1) if ":" in ref else ("minecraft", ref)
def texture(ref):
    """返回写进模型的名字；是原版动物贴图的另外返回旧名字。"""
    ns, t = split(ref)
    if ns == "minecraft" and t.startswith("entity/"):
        k = t[7:]; to = "entity/" + MOVED.get(k, k)
        assert f"assets/minecraft/textures/{to}.png" in VN, ref
        return "minecraft:" + to, k
    if ns == "minecraft" and f"assets/minecraft/textures/{t}.png" in VN: return ref, None
    # 模组把自己的护甲图放在 minecraft 名下
    src = next((p for p in (f"assets/{ID}/textures/{t}.png", f"assets/minecraft/textures/{t}.png") if p in JN), None)
    if src is None: missing["贴图 " + ref] += 1; return ref, None
    out[f"assets/{ID}/textures/{t}.png"] = JAR.read(src)
    if src + ".mcmeta" in JN: out[f"assets/{ID}/textures/{t}.png.mcmeta"] = JAR.read(src + ".mcmeta")
    return NS + t, None
def moved(j, olds):
    """面上的 uv 跟着图的新样子改。olds = 贴图变量 → 旧名字。"""
    for e in j.get("elements", []):
        for f in e["faces"].values():
            k = olds.get(f["texture"].lstrip("#"))
            if k is None: continue
            u = f["uv"]
            if k in TALLER: f["uv"] = [u[0], u[1] / 2, u[2], u[3] / 2]
            elif k.startswith("rabbit/"): f["uv"] = [round(v / 4, 4) for v in rabbit([u[0] * 4, u[1] * 2, u[2] * 4, u[3] * 2])]
def model(ref):
    ns, p = split(ref)
    if ns != ID or p in done: return
    done.add(p); j = js(f"assets/{ID}/models/{p}.json")
    for k in ("credit", "groups", "texture_size", "render_type", "format_version", "overrides"): j.pop(k, None)
    assert "loader" not in j, p
    for e in j.get("elements", []):
        for k in ("name", "color", "uuid", "box_uv"): e.pop(k, None)
    olds = {}
    for k, v in j.get("textures", {}).items():
        if v[0] == "#": continue
        j["textures"][k], o = texture(v)
        if o: olds[k] = o
    moved(j, olds)
    if "parent" in j: model(j["parent"])
    out[f"assets/{ID}/models/{p}.json"] = mini(j)
def refs(v):
    if isinstance(v, dict):
        if isinstance(v.get("model"), str): yield v["model"]
        for x in v.values(): yield from refs(x)
    elif isinstance(v, list):
        for x in v: yield from refs(x)
for b in blocks:
    p = f"assets/{ID}/blockstates/{short(b['id'])}.json"
    if p not in JN: missing["方块状态 " + b["id"]] += 1; continue
    s = js(p); out[p] = mini(s)
    for m in refs(s): model(m)
for i in items:
    n = short(i["id"])
    if f"assets/{ID}/models/item/{n}.json" not in JN: missing["物品模型 " + n] += 1; continue
    model(NS + "item/" + n)
    out[f"assets/{ID}/items/{n}.json"] = mini({"model": {"type": "minecraft:model", "model": NS + "item/" + n}})
# 肉钩、屠宰台上各阶段的整只模型（RegisterExtraModels），绞肉机的摇把。rabbit_head 的贴图写错了，配方也不用它
alone = sorted(m[1] for n in JN if (m := re.match(rf"assets/{ID}/models/(meathook/.+)\.json$", n)) and m[1] != "meathook/rabbit_head")
for m in alone: model(NS + m)
for n in JN:
    if re.match(rf"assets/{ID}/textures/(mob_effect|entity|models/armor)/\w+\.png$", n): out[n] = JAR.read(n)

# ---- 盒子模型 ----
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
BOXES = {k: v for k, v in java_boxes(SRC + "/反编译源码").items() if k.endswith("HeadModel")}
BCSRC = SRC + "/反编译源码/com/lance5057/butchercraft"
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
    six = [["head", "", [0, y, 0], [0, 0, 0], [[0, 0, -4, -8, -4, 8, 8, 8, G, False]]],
            ["hat", "", [0, y, 0], [0, 0, 0], [[32, 0, -4, -8, -4, 8, 8, 8, [g + 0.5] * 3, False]]],
            ["body", "", [0, y, 0], [0, 0, 0], [[16, 16, -4, 0, -2, 8, 12, 4, G, False]]],
            ["right_arm", "", [-5, 2 + y, 0], [0, 0, 0], [[40, 16, -3, -2, -2, 4, 12, 4, G, False]]],
            ["left_arm", "", [5, 2 + y, 0], [0, 0, 0], [[40, 16, -1, -2, -2, 4, 12, 4, G, True]]],
            ["right_leg", "", [-1.9, 12 + y, 0], [0, 0, 0], [[0, 16, -2, 0, -2, 4, 12, 4, G, False]]],
            ["left_leg", "", [1.9, 12 + y, 0], [0, 0, 0], [[0, 16, -2, 0, -2, 4, 12, 4, G, True]]]]
    pile = list(six)
    for p in parts:
        k = next((i for i, q in enumerate(pile) if q[0] == p[0] and q[1] == p[1]), None)
        if k is None: pile.append(p); continue
        pile = [q for q in pile if q[1] != p[0]]  # 换掉的部件的孩子
        k = next(i for i, q in enumerate(pile) if q[0] == p[0] and q[1] == p[1])
        pile[k] = p
    # 孩子要排在父亲后面（BoxModel 按名字找已经出现过的父亲）
    line = []
    def put(name):
        for q in pile:
            if q[1] == name and q not in line: line.append(q); put(q[0])
    put("")
    BOXES["BcArmor." + cls] = {"tex": [int(w), int(h)], "parts": line}
# 兔子头的图换成 26.3 的
b = BOXES["RabbitHeadModel"]
for p in b["parts"]:
    for x in p[4]:
        to = next(b2 for a, b2 in RABBIT if a[:2] == (x[0], x[1]))
        # 盒子和展开图不一样大（头高 4 和 5）：第 11 项写展开图按多大算；鼻子只取一格
        x += [[7, 23, 0, 0, 0]] if to == "nose" else [list(to)]
b["tex"] = [64, 64]
for k in ("CowHeadModel", "PigHeadModel"): BOXES[k]["tex"] = [64, 64]
out["tables/boxes.json"] = mini({"boxes": BOXES, "alone": alone})

# ---- 方块 ----
shapes = []
def shape(bs):
    bs = [[round(v, 5) for v in b] for b in bs]
    if bs not in shapes: shapes.append(bs)
    return shapes.index(bs)
def clss(l):
    """类的短名；没有名字的内部类（`…$1`）不要。"""
    return [n for n in (c.split(".")[-1].split("$")[-1] for c in l) if not n.isdigit()]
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
        states.append([shape(x["collision"]), shape(x["outline"]), x["light"], int(x["occludes"])])
    total += len(states)
    if len({tuple(s) for s in states}) == 1: states = states[:1]
    k = next(i for i, c in enumerate(b["classes"]) if c.startswith("net.minecraft.world."))
    rows.append(dict(name=n, classes=clss(b["classes"][:k]), vanilla=clss(b["classes"][k:]), props=props, states=states, hardness=b["destroy_time"],
        resistance=b["explosion_resistance"], sound=short(b["sound"]), color=b["map_color"], tool=b["requires_tool"], entity=b["block_entity"] != "", lava=b["ignited_by_lava"],
        instrument=b["instrument"], fire="barn_wood" in n))
print("类", collections.Counter((r["classes"][0] if r["classes"] else "", r["vanilla"][0]) for r in rows))
print("声音", collections.Counter(r["sound"] for r in rows))

# ---- 物品，按创造栏的次序 ----
tab = next(t for t in facts["tabs"] if t["id"].startswith(NS))
byid = {i["id"]: i for i in items}
order = [i["id"] for i in tab["items"] if i["id"] in byid]; order += [i for i in byid if i not in order]
block_ids = {b["id"] for b in blocks}
def item(rid):
    i = byid[rid]; c = i["components"] if isinstance(i["components"], dict) else {}; r = {"name": short(rid)}
    if i.get("block") in block_ids: r["block"] = short(i["block"])
    if (m := c.get("minecraft:max_stack_size", 64)) != 64: r["stack"] = m
    if m := c.get("minecraft:max_damage"): r["wear"] = m
    if i.get("remainder"): r["left"] = i["remainder"]
    f = c.get("minecraft:food")
    # 几率写成了 100（FoodsGeneric.COOKED_BLOOD_SAUSAGE），组件导不出来
    if r["name"] == "cooked_blood_sausage": f = {"nutrition": 7, "saturation": 5.6, "effects": [{"effect": {"id": "minecraft:health_boost", "duration": 3600}}]}
    if f:
        assert not f.get("using_converts_to"), rid
        # (效果, 刻, 等级, 概率)
        if f.get("effects"): r["effects"] = [[short(e["effect"]["id"]), e["effect"].get("duration", 0), e["effect"].get("amplifier", 0), e.get("probability", 1.0)] for e in f["effects"]]
        r["food"] = [f["nutrition"], f["saturation"], bool(f.get("can_always_eat")), f.get("eat_seconds", 1.6)]
    return r
out["tables/blocks.json"] = mini(dict(shapes=shapes, blocks=rows, items=[item(i) for i in order], icon=short(tab["icon"])))

# ---- 标签 ----
def real(v):
    v = v if isinstance(v, str) else v["id"]
    return v[0] == "#" or (short(v) in names if v.startswith(NS) else v.startswith("minecraft:") and v[10:] in have)
tags = {}
for p in JN:
    m = re.match(r"data/(butchercraft|c|minecraft)/tags/(item|block)/(.+)\.json$", p)
    if not m: continue
    j = js(p); j["values"] = [v for v in j["values"] if real(v)]
    if j["values"]: tags[p] = j; 
itags = {f"{m[1]}:{m[2]}" for p in tags if (m := re.match(r"data/(\w+)/tags/item/(.+)\.json$", p))}
def known(v):
    v = v if isinstance(v, str) else v["id"]
    return v[0] != "#" or v[1:] in itags or short(v[1:]) in vtags
for p, j in tags.items():
    j["values"] = [v for v in j["values"] if known(v)]
    if j["values"]: out[p] = mini(j)

# ---- 配方 ----
SWAP = {"chain": "iron_chain", "quartz": "amethyst_shard", "glowstone_dust": "torch", "blaze_powder": "torch"}  # 引擎还没有的原料换成有的
def members(t):
    l = []
    for (k, j) in tags.items():
        if not re.fullmatch(rf"data/{t.split(':')[0]}/tags/item/{t.split(':')[1]}\.json", k): continue
        for v in j["values"]:
            v = v if isinstance(v, str) else v["id"]
            l += members(v[1:]) if v[0] == "#" else [v]
    return list(dict.fromkeys(l + ["minecraft:" + n for n in base["tags"].get(short(t), [])]))
def vanilla(t):
    p = f"data/minecraft/tags/item/{t}.json"
    if p not in VN: return []
    l = []
    for v in json.loads(VJAR.read(p))["values"]:
        v = v if isinstance(v, str) else v["id"]
        l += vanilla(short(v[1:])) if v[0] == "#" else [v]
    return l
def ing(v):
    if isinstance(v, list):
        l = [x for x in map(ing, v) if x]; return l or None
    if "tag" in v:
        if v["tag"] == "c:tools/shear": return "minecraft:shears"  # NeoForge 自带的标签
        if v["tag"] in itags or short(v["tag"]) in vtags: return "#" + v["tag"]
        # 规则表里没有的原版标签：照 26.3 的 jar 拆成物品
        if l := [x for x in vanilla(short(v["tag"])) if short(x) in have]: return l
        missing["标签 " + v["tag"]] += 1; return None
    if v.get("type") == "neoforge:difference":  # 数据包没有这种写法：标签拆开，去掉那几样
        return [x for x in members(v["base"]["tag"]) if x != v["subtracted"]["item"]] or None
    n = v["item"]
    if n.startswith(NS): return n if short(n) in names else None
    k = short(n); k = k if k in have else SWAP.get(k, k)
    if k in have: return "minecraft:" + k
    missing["原料 " + n] += 1; return None
def made(r): return short(r["id"]) in names or short(r["id"]) in have
AXIS = lambda v: [v.get("min", 0.0), v.get("max", 0.0), v.get("offset", 0.0), v.get("speed", 0.0), v.get("loop", False), v.get("pingpong", False)]
def step(t):
    ms = []
    for m in t.get("models", []):
        a = m.get("animation", {})
        anim = [[AXIS(a.get(k, {}).get(x, {})) for x in "xyz"] for k in ("location", "rotation", "scale")]
        loc = m["location"]
        if m.get("IsBlock"):
            if short(loc) in alone: ms.append([True, short(loc), anim])
            else: missing["独立模型 " + loc] += 1
        elif short(loc) in (names if loc.startswith(NS) else have): ms.append([False, loc, anim])
        else: missing["画的物品 " + loc] += 1
    fx = [[short(e["location"]), e.get("duration", 100), e.get("amplification", 1), e.get("chance", 0.1)] for e in t.get("effects", [])]
    tool = ing(t["tool"])
    return tool and {"tool": tool, "count": t["count"], "uses": t["uses"], "loot": t["loot_table"], "effects": fx, "models": ms}
rules, count = {"meat_hook": [], "butcher_block": [], "grinder": []}, collections.Counter()
for p in sorted(JN):
    if not re.match(rf"data/{ID}/recipe/.*\.json$", p): continue
    j = js(p); t = j["type"]
    if any("mod_loaded" in str(c) for c in j.get("neoforge:conditions", [])): continue
    if t.startswith(NS):
        k = short(t)
        if k == "grinder":
            a, b = ing(j["ingredient"]), ing(j["attachment"])
            if a and b and made(j["result"]): rules[k].append([a, b, j["ingredientCount"], j["grinds"], j["result"]["id"], j["result"].get("count", 1)])
        else:
            c, s = ing(j["carcass"]), [step(x) for x in j["tools"]]
            if c and None not in s: rules[k].append({"carcass": c, "steps": s})
            else: missing["配方 " + p] += 1
        continue
    if not made(j["result"]): continue
    if "key" in j: j["key"] = {a: ing(b) for a, b in j["key"].items()}; ok = None not in j["key"].values()
    elif "ingredients" in j: j["ingredients"] = [ing(x) for x in j["ingredients"]]; ok = None not in j["ingredients"]
    else: j["ingredient"] = ing(j["ingredient"]); ok = j["ingredient"] is not None
    if ok: out[p] = mini(j); count[t] += 1
out["tables/recipes.json"] = mini(rules)

# ---- 掉落、堆肥 ----
def cond(c):
    """旧写法的条件 → 26.3 的。"""
    t = c["condition"]
    if t == "minecraft:block_state_property": return {"type": "minecraft:match_block", "blocks": c["block"], "state": c["properties"]}
    assert t == "minecraft:survives_explosion", t
    return {"type": t}
def loot(v):
    """战利品表换成 26.3 的写法：conditions → condition，functions → modifier（旧的键 26.3 不认）。"""
    if isinstance(v, list): return [loot(x) for x in v]
    if not isinstance(v, dict): return v
    v = {k: loot(x) if k not in ("conditions", "functions") else x for k, x in v.items()}
    if l := v.pop("conditions", None): v["condition"] = cond(l[0]) if len(l) == 1 else {"type": "minecraft:all_of", "terms": [cond(c) for c in l]}
    if l := v.pop("functions", None): v["modifier"] = [{"type": f["function"]} | loot({k: x for k, x in f.items() if k != "function"}) for f in l]
    return v
MAIN = {"meat_hook": "0", "butcher_block": "false"}  # 占位的那几格什么都不掉（原模组掉一个，能无限复制）
for p in JN:
    m = re.match(rf"data/{ID}/loot_table/(blocks|meat_hook|butcherblock|butcher_knife)/(\w+)\.json$", p)
    if m and (m[1] != "blocks" or m[2] in names): 
        j = loot(js(p))
        # 引擎还没有的原版物品（兔子皮、兔子脚、生兔肉）只去掉那一条，不然整张表都不认
        for q in j.get("pools", []): q["entries"] = [e for e in q["entries"] if "name" not in e or real(e["name"]) or missing.update(["掉落 " + e["name"]])]
        if "pools" in j: j["pools"] = [q for q in j["pools"] if q["entries"]]
        if m[1] == "blocks" and m[2] in MAIN: j["pools"][0]["condition"] = {"type": "minecraft:all_of", "terms": [j["pools"][0]["condition"], {"type": "minecraft:match_block", "blocks": NS + m[2], "state": {"dummy": MAIN[m[2]]}}]}
        out[p] = mini(j)
p = "data/neoforge/data_maps/item/compostables.json"
j = js(p); j["values"] = {k: v for k, v in j["values"].items() if real(k)}; j.pop("remove", None)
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
