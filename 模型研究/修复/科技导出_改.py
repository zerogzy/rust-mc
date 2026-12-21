# 科技模组 → 引擎用的文件。用法：python -I 导出.py
# 模组：沉浸工程、沉浸原油、通用机械、通用机械发电机、ComputerCraft（沉浸长杆不要；CC 电缆不要；装备武器不要）。
# 方块形状、硬度、物品组件、创造栏来自 tech_facts.json.gz（工具\食物导出\Dump 在 1.21.1 服务端跑出来的）。
# 写出：
# - world/data/tech.bin：页签、方块、状态、外形、物品、名字（格式见 world/src/pack.rs）
# - assets/data/tech.bin：方块状态、模型（OBJ 烘成 quads）、贴图、声音、文字（叠在 jar 上）
# - sim/data/tech_rules.json：工作台 / 熔炉配方、掉落、标签、燃料
# - sim/data/tech_recipes.json：各模组自己的配方（物品名已换成咱们的），做到哪台机器再用
# - world/data/tech_split.txt：多方块机器的零件表（方块名 → 各零件相对主方块的格子，模型坐标；镜像模型的叫 方块名@m），sim 成形时用
# - sim/data/tech_multiblocks.json：工程师锤成形用的结构模板（每格该放什么方块）、主方块/触发方块位置、能不能镜像
# 多方块（immersiveengineering:basic_split）：原版靠方块实体在运行时取模型的一块；这里预先切好，方块多一个 part 属性（零件序号），走静态网格。
# 授权：沉浸工程/原油 代码+美术 见各自 LICENSE；通用机械 MIT；CC 代码 MPL、美术见 LICENSE。只自己用。
import glob, gzip, io, json, math, os, re, struct, sys, zipfile
os.chdir(os.path.dirname(os.path.abspath(__file__)))
ENG = "../../engine/crates"
MODDIR = "C:/Users/12953/Desktop/MC-1.21.1-底层改写/mods"
VJAR = zipfile.ZipFile(os.path.expandvars(r"%USERPROFILE%/horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"))
VNAMES = set(VJAR.namelist())
OLD = zipfile.ZipFile("C:/Users/12953/Desktop/MC-1.21.1-底层改写/纯净版/1.21.1-client.jar")
NEO = zipfile.ZipFile("C:/Users/12953/Desktop/MC-1.21.1-底层改写/测试服/libraries/net/neoforged/neoforge/21.1.266-rewrite/neoforge-21.1.266-rewrite-universal.jar")
# (命名空间, 资源前缀, 类名前缀, jar)
MODS = [("immersiveengineering", "ie", "Ie", "ImmersiveEngineering-1.21.1-*.jar"), ("immersivepetroleum", "ip", "Ip", "*ImmersivePetroleum-1.21.1-*.jar"),
        ("mekanism", "mek", "Mk", "*Mekanism-1.21.1-*.jar"), ("mekanismgenerators", "mekgen", "Mg", "*MekanismGenerators-1.21.1-*.jar"),
        ("computercraft", "cc", "Cc", "cc-tweaked-1.21.1-*.jar")]
SHORT = {ns: s for ns, s, _, _ in MODS}
CLS = {ns: c for ns, _, c, _ in MODS}
JARS = {ns: zipfile.ZipFile(sorted(glob.glob(f"{MODDIR}/{pat}"), key=len)[0]) for ns, _, _, pat in MODS}
NAMESETS = {ns: set(z.namelist()) for ns, z in JARS.items()}
facts = json.load(gzip.open("tech_facts.json.gz", "rt", encoding="utf-8"))
have_lines = [l.split() for l in open("现有名字.txt", encoding="utf-8")]
have_blocks = {n for k, n in have_lines if k == "b"}
have_items = {n for k, n in have_lines if k == "i"}
have = have_blocks | have_items
# 原版的名字（咱们没做的也算，比如高炉）：模组同名的一律加前缀，免得被当成原版那个
VANILLA = {re.match(r"assets/minecraft/(?:items|blockstates)/(\w+)\.json$", n)[1] for n in VNAMES if re.match(r"assets/minecraft/(?:items|blockstates)/\w+\.json$", n)}

# ---------------- 不要的 ----------------
# 用户 2026-12-20：装备、武器都不要（沉浸原油的地震勘测仪要用霰弹：霰弹、空弹壳、弹壳模具留着当材料，没有左轮；沉浸原油：燃烧瓶算武器、快艇和它的升级=船、调试棒，都不要）（2026-12-21 再定：喷气背包、跑鞋、潜水、HDPE 鞘翅、耳罩、动力背包、滑索钩也不要；防化服留着）；沉浸长杆整个不要；CC 电缆不要；模组流体方块不要（咱们没有模组流体）
NO_ITEM = re.compile(r"^immersiveengineering:(gunpart_\w+|sword_steel|armor_(steel|faraday)_\w+|revolver|speedloader|chemthrower|railgun|bullet_(?!buckshot)\w+|empty_casing|shield|"
                     r"toolupgrade_(revolver|railgun|chemthrower|shield|powerpack|skyhook)_\w+|earmuffs|powerpack|skyhook|turret_(gun|chem)|shader\w*|shader_bag\w*|banner_pattern_\w+)$"
                     r"|^mekanism:(mekasuit_\w+|meka_tool|atomic_disassembler|flamethrower|electric_bow|module_\w+|modification_station|jetpack\w*|free_runners\w*|scuba_\w+|hdpe_elytra)$"
                     r"|^mekanismgenerators:module_\w+$|^immersivepetroleum:(debug|speedboat|molotov|molotov_lit|upgrade_\w+)$|^computercraft:cable$|^immersiveengineering:(fusilier|commando|bulwark)_spawn_egg$")
# 只不要物品、方块留着：通用机械的占位方块（大机器占的其余格子）
ITEM_ONLY_NO = {"mekanism:bounding_block"}
# 用户 2026-12-21：通用机械只留太阳能发电机、液体储罐、物流管道、机械管道、通用线缆、终极能量立方、防辐射服（都只要终极一级），
# 外加做它们要用的材料（锇矿/锇锭、三种合金、能量板、钢机壳、太阳能板）。钢、铅用沉浸工程的（标签一样）。其余全删。
MEK_KEEP = {f"mekanism:{n}" for n in ("ultimate_universal_cable", "ultimate_mechanical_pipe", "ultimate_logistical_transporter", "ultimate_fluid_tank", "ultimate_energy_cube",
            "hazmat_mask", "hazmat_gown", "hazmat_pants", "hazmat_boots", "osmium_ore", "deepslate_osmium_ore", "raw_osmium", "ingot_osmium",
            "alloy_infused", "alloy_reinforced", "alloy_atomic", "energy_tablet", "steel_casing")} | {"mekanismgenerators:solar_generator", "mekanismgenerators:solar_panel"}
def mek_dropped(rid): return rid.split(":")[0] in ("mekanism", "mekanismgenerators") and rid not in MEK_KEEP
def unwanted_block(b):
    ns = b["id"].split(":")[0]
    if ns == "immersiveposts" or ns not in SHORT: return True
    if NO_ITEM.match(b["id"]) or mek_dropped(b["id"]): return True
    return any(c.endswith(".LiquidBlock") for c in b["classes"])
blocks = [b for b in facts["blocks"] if not unwanted_block(b)]
block_ids = {b["id"] for b in blocks}
items = [i for i in facts["items"] if i["id"].split(":")[0] in SHORT and not NO_ITEM.match(i["id"]) and not mek_dropped(i["id"]) and i["id"] not in ITEM_ONLY_NO and not (i.get("block") and i["block"].split(":")[0] in SHORT and i["block"] not in block_ids)]

def js(b): return json.loads(b.decode("utf-8-sig") if isinstance(b, bytes) else b)
def jread(ns, path):
    for z in [JARS[ns]] + [j for n, j in JARS.items() if n != ns]:
        try: return z.read(path)
        except KeyError: pass
    return None

# ---------------- 改名 ----------------
# 和原版同一样东西：合并成原版的（26.3 有铜粒了）
MERGE = {"immersiveengineering:nugget_copper": "copper_nugget"}
items = [i for i in items if i["id"] not in MERGE]
ids = [b["id"] for b in blocks] + [i["id"] for i in items]
paths = {}
for i in ids:
    ns, p = i.split(":"); paths.setdefault(p, set()).add(ns)
NAME = dict(MERGE)
for i in dict.fromkeys(ids):
    ns, p = i.split(":")
    clash = p in have or p in VANILLA or len(paths[p]) > 1
    NAME[i] = f"{SHORT[ns]}_{p}" if clash else p
def our(rid):
    if ":" not in rid: rid = "minecraft:" + rid
    if rid.startswith("minecraft:"): return rid[10:]
    return NAME.get(rid)
dups = {}
for k, v in NAME.items(): dups.setdefault(v, set()).add(k)
bad = {v: ks for v, ks in dups.items() if len(ks) > 1 and v not in MERGE.values()}
assert not bad, bad
print("改名：", len([k for k, v in NAME.items() if v != k.split(":")[1]]), "个")

# ---------------- 名字 ----------------
lang = {}
for ns, z in JARS.items():
    en = js(z.read(f"assets/{ns}/lang/en_us.json")) if f"assets/{ns}/lang/en_us.json" in NAMESETS[ns] else {}
    zh = js(z.read(f"assets/{ns}/lang/zh_cn.json")) if f"assets/{ns}/lang/zh_cn.json" in NAMESETS[ns] else {}
    for k, v in en.items(): lang.setdefault(k, [zh.get(k, ""), v])
    for k, v in zh.items(): lang.setdefault(k, [v, en.get(k, v)])
# 原油的中文文件里这一条是乱码（GBK 当成别的编码存了），换回原意
if "desc.immersivepetroleum.info.projector.mode_1" in lang: lang["desc.immersivepetroleum.info.projector.mode_1"][0] = "投影模式"
def name_of(rid):
    ns, p = rid.split(":")
    for k in (f"block.{ns}.{p}", f"item.{ns}.{p}"):
        if k in lang: return lang[k][0] or lang[k][1], lang[k][1]
    return "", p.replace("_", " ").title()

# ---------------- 外观 ----------------
files = {}
missing, unsupported = set(), {}
def res(ref):
    ns, p = (ref.split(":", 1) if ":" in ref else ("minecraft", ref))
    if ns == "minecraft": return p
    return f"{SHORT[ns]}/{p}" if ns in SHORT else None
def texture(ref):
    if ref.startswith("#"): return ref
    t = res(ref)
    ns = ref.split(":", 1)[0] if ":" in ref else "minecraft"
    if t is None: missing.add(ref); return ref
    if ns == "minecraft":
        if f"assets/minecraft/textures/{t}.png" in VNAMES: return t
        # 26.3 里没有：模组自己带的原版路径贴图，或 1.21.1 原版的旧贴图，放到 tech_mc/ 下
        b = next((z.read(f"assets/minecraft/textures/{t}.png") for z in JARS.values() if f"assets/minecraft/textures/{t}.png" in z.namelist()), None)
        if b is None and f"assets/minecraft/textures/{t}.png" in OLD.namelist(): b = OLD.read(f"assets/minecraft/textures/{t}.png")
        if b is None: missing.add(ref); return t
        files[f"textures/tech_mc/{t}.png"] = b
        return f"tech_mc/{t}"
    key = f"textures/{t}.png"
    if key not in files:
        p = ref.split(":", 1)[1]
        b = jread(ns, f"assets/{ns}/textures/{p}.png")
        if b is None: missing.add(ref)
        else:
            files[key] = b
            m = jread(ns, f"assets/{ns}/textures/{p}.png.mcmeta")
            if m: files[key + ".mcmeta"] = m
    return t
def mod_json(ref):
    ns, p = ref.split(":", 1) if ":" in ref else ("minecraft", ref)
    if ns == "minecraft":
        p = p[6:] if p.startswith("block/") and False else p
        return js(VJAR.read(f"assets/minecraft/models/{p}.json")) if f"assets/minecraft/models/{p}.json" in VNAMES else None
    b = jread(ns, f"assets/{ns}/models/{p}.json")
    return js(b) if b else None

# ModelConveyor.TRANSFORMATION_MAP（Matrix4 连乘）写成原版 display（平移 → rotationXYZ → 缩放；缩放都是等比，跟转动能交换）
def _rot(axis, deg):
    c, s_ = math.cos(math.radians(deg)), math.sin(math.radians(deg))
    if axis == "x": return [[1, 0, 0], [0, c, -s_], [0, s_, c]]
    if axis == "y": return [[c, 0, s_], [0, 1, 0], [-s_, 0, c]]
    return [[c, -s_, 0], [s_, c, 0], [0, 0, 1]]
def _mul(a, b): return [[sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
def _xyz(m):
    """R = Rx(a)·Ry(b)·Rz(c) → (a, b, c) 度"""
    b = math.asin(max(-1, min(1, m[0][2])))
    a = math.atan2(-m[1][2], m[2][2]); c = math.atan2(-m[0][1], m[0][0])
    return [round(math.degrees(v), 4) for v in (a, b, c)]
def _disp(t, rots, sc):
    r = [[1, 0, 0], [0, 1, 0], [0, 0, 1]]
    for ax, d in rots: r = _mul(r, _rot(ax, d))
    return {"rotation": _xyz(r), "translation": [round(v * 16, 4) for v in t], "scale": [sc] * 3}
_fp = _disp([0, 0.125, 0], [("y", -45)], 0.5)
_tp = _disp([0, 0.0625, -0.125], [("x", 30), ("y", 130)], 0.3125)
CONVEYOR_DISPLAY = {"firstperson_lefthand": _fp, "firstperson_righthand": _fp, "thirdperson_lefthand": _tp, "thirdperson_righthand": _tp,
                    "gui": _disp([0, 0, 0], [("y", -45), ("z", -20), ("x", 20)], 0.625),
                    # scale·rotY(π)·translate(0,0,0.3125)：平移折到最前面 = 0.625 × (0,0,-0.3125)
                    "fixed": _disp([0, 0, -0.625 * 0.3125], [("y", 180)], 0.625),
                    "ground": _disp([0, 0, 0], [], 0.25)}

# --- OBJ ---
def read_obj(ref, textures, flip_v, keep=None):
    """neoforge:obj / ie_obj → [(4 个点 ×16, 4 个 uv ×16, 贴图引用)]；面多于 4 个点的扇形拆开，三角形最后一点重复"""
    ns, p = ref.split(":", 1)
    raw = jread(ns, f"assets/{ns}/{p}")
    if raw is None: missing.add(ref); return []
    base = p.rsplit("/", 1)[0]
    mats = {}
    v, vt, out, cur, group = [], [], [], None, ""
    lines = [l.split() for l in raw.decode("utf-8", "replace").splitlines()]
    # 先读完所有顶点（有的文件面写在贴图坐标前面）
    for t in lines:
        if t and t[0] == "v": v.append([float(x) for x in t[1:4]])
        elif t and t[0] == "vt": vt.append([float(x) for x in t[1:3]])
    for t in lines:
        if not t: continue
        if t[0] == "mtllib":
            m = jread(ns, f"assets/{ns}/{base}/{t[1]}")
            if m is None: missing.add(f"{ns}:{base}/{t[1]}"); continue
            name = None
            for ml in m.decode("utf-8", "replace").splitlines():
                mt = ml.split()
                if not mt: continue
                if mt[0] == "newmtl": name = mt[1]; mats[name] = None
                elif mt[0] == "map_Kd" and name: mats[name] = mt[1]
        elif t[0] == "usemtl": cur = t[1]
        elif t[0] in ("o", "g"): group = t[1] if len(t) > 1 else ""
        elif t[0] == "f" and keep is not None and not keep(group): continue
        elif t[0] == "f":
            vs = []
            for c in t[1:]:
                a = c.split("/")
                vi = int(a[0]); ti = int(a[1]) if len(a) > 1 and a[1] else 0
                pos = v[vi - 1 if vi > 0 else vi]
                uv = vt[ti - 1 if ti > 0 else ti] if ti else [0, 0]
                vs.append(([x * 16 for x in pos], [uv[0] * 16, ((1 - uv[1]) if flip_v else uv[1]) * 16]))
            tex = mats.get(cur) or "#" + (cur or "missing")
            if not tex.startswith("#"):
                # 直接写的贴图也放进贴图表（引擎按贴图表收集贴图）
                textures.setdefault("mtl_" + cur, texture(tex))
                tex = "#mtl_" + cur
            polys = [vs] if len(vs) <= 4 else [[vs[0], vs[i], vs[i + 1]] for i in range(1, len(vs) - 1)]
            for q in polys:
                if len(q) == 3: q = q + [q[2]]
                out.append(([x[0] for x in q], [x[1] for x in q], tex))
    return out

def quads_json(qs):
    return [{"v": [[round(c, 5) for c in p] for p in q[0]], "uv": [[round(c, 5) for c in u] for u in q[1]], "t": q[2]} for q in qs]

def obj_model(j, keep=None):
    """OBJ 模型的 JSON → (quads, 贴图表)"""
    tex = {k: texture(v) if isinstance(v, str) else v for k, v in j.get("textures", {}).items()}
    # IEOBJ 烘焙时一律 sprite.getV(1 - v)（PolygonUtils.toBakedQuad）；neoforge:obj 看 flip_v
    qs = read_obj(j["model"], tex, j.get("flip_v", j.get("loader") == "immersiveengineering:ie_obj"), keep)
    return qs, tex

def mirror(qs):
    """MirroredModelState：绕方块中心 x 取反，面的顶点顺序倒过来"""
    return [([[16 - p[0], p[1], p[2]] for p in reversed(q[0])], list(reversed(q[1])), q[2]) for q in qs]

def inner_quads(j, keep=None):
    """basic_split / mirror 里面的模型 → (quads, 贴图表)；keep = 只要哪些 OBJ 组"""
    l = j.get("loader", "")
    if l == "immersiveengineering:mirror":
        qs, tex = inner_quads(j["inner_model"], keep)
        return mirror(qs), tex
    if l in ("neoforge:obj", "immersiveengineering:ie_obj"):
        return obj_model(j, keep)
    if "parent" in j and not l:
        pj = mod_json(j["parent"])
        if pj is not None:
            qs, tex = inner_quads(pj, keep)
            return qs, tex | {k: texture(v) for k, v in j.get("textures", {}).items() if isinstance(v, str)}
    unsupported.setdefault(l or "?", j.get("model", ""))
    return [], {}

done_models = set()
def elements_of(j):
    while j is not None:
        if "elements" in j: return j["elements"]
        j = mod_json(j["parent"]) if "parent" in j else None
    return None
def textures_of(j):
    out = {}
    chain = []
    while j is not None:
        chain.append(j)
        j = mod_json(j["parent"]) if "parent" in j else None
    for c in reversed(chain): out.update(c.get("textures", {}))
    return out

def write_model(m, j):
    files[f"models/{m}.json"] = json.dumps(j, separators=(",", ":")).encode()

def convert(j, name_hint):
    """模型 JSON（可能带 loader）→ 咱们认的 JSON"""
    j = dict(j)
    for k in ("credit", "groups", "texture_size", "render_type", "format_version", "automatic_culling", "dynamic"): j.pop(k, None)
    l = j.pop("loader", None)
    if l == "neoforge:separate_transforms":
        b = dict(j.pop("base")); j.pop("perspectives", None)
        return convert(b | {k: v for k, v in j.items() if k not in b}, name_hint)
    if l in ("neoforge:obj", "immersiveengineering:ie_obj"):
        qs, tex = obj_model(dict(j, loader=l))
        o = {k: v for k, v in j.items() if k in ("parent", "display", "gui_light", "ambientocclusion")}
        o["textures"] = tex
        o["quads"] = quads_json(qs)
        if "parent" in o: o["parent"] = model(o["parent"])
        return o
    if l == "immersiveengineering:mirror":
        qs, tex = inner_quads(dict(j, loader=l))
        return {"parent": "block/block", "textures": tex, "quads": quads_json(qs)}
    if l == "neoforge:composite":
        # 子模型的元素合到一起，贴图键加前缀
        els, tex = [], {}
        for ci, (cn, c) in enumerate(j.get("children", {}).items()):
            if isinstance(c, str): c = {"parent": c}
            ce = elements_of(c) or []
            ct = textures_of(c)
            if c.get("loader") or (c.get("parent") and (mod_json(c["parent"]) or {}).get("loader")):
                cc = convert(c if c.get("loader") else mod_json(c["parent"]) | {k: v for k, v in c.items() if k != "parent"}, name_hint)
                for q in cc.get("quads", []):
                    tex_ = q["t"]
                    if tex_.startswith("#"): q = dict(q, t=f"#c{ci}_{tex_[1:]}")
                    els.append(("q", q))
                for k, v in cc.get("textures", {}).items(): tex[f"c{ci}_{k}"] = v
                continue
            for k, v in ct.items():
                tex[f"c{ci}_{k}"] = (f"#c{ci}_{v[1:]}" if v.startswith("#") else texture(v)) if isinstance(v, str) else v
            for e in ce:
                e = json.loads(json.dumps(e))
                for f in e.get("faces", {}).values():
                    if f.get("texture", "").startswith("#"): f["texture"] = f"#c{ci}_{f['texture'][1:]}"
                for k in ("name", "color", "uuid", "box_uv"): e.pop(k, None)
                els.append(("e", e))
        o = {k: v for k, v in j.items() if k in ("display", "gui_light", "ambientocclusion")}
        o["parent"] = model(j["parent"]) if "parent" in j else "block/block"
        o["textures"] = tex | {k: texture(v) for k, v in j.get("textures", {}).items() if isinstance(v, str)}
        if any(k == "e" for k, _ in els): o["elements"] = [e for k, e in els if k == "e"]
        if any(k == "q" for k, _ in els): o["quads"] = [e for k, e in els if k == "q"]
        return o
    if l == "immersiveengineering:basic_split":
        # 物品画整个模型（BakedBasicSplitModel 没有偏移时用 base）；杆子按 PostCallbacks.getDefaultKey 只有 base
        qs, tex = inner_quads(j["inner_model"], (lambda g: g == "base") if j["inner_model"].get("callbacks") == "immersiveengineering:post" else None)
        o = {k: v for k, v in j.items() if k in ("display", "gui_light")}
        return o | {"parent": model(j["parent"]) if "parent" in j else "block/block", "textures": tex, "quads": quads_json(qs)}
    if l == "mekanism:transmitter":
        # TransmitterBakedModel：没连东西时每个方向画 <方向>NONE 那组（中心块）；连接按方块实体算，做管道时再加
        qs, tex = obj_model(j, lambda g: g.endswith("NONE"))
        o = {k: v for k, v in j.items() if k in ("display", "gui_light")}
        return o | {"parent": "block/block", "textures": tex, "quads": quads_json(qs)}
    if l == "mekanism:energy_cube":
        # EnergyCubeModel：框架 + 各面指示灯；各面接口按方块实体的面配置画，做机器时再加
        els = [e for k, v in j.items() if k == "frame" or k.endswith("LEDs") for e in (v if isinstance(v, list) else [])]
        return {"parent": model(j["parent"]) if "parent" in j else "block/block", "textures": {k: texture(v) for k, v in j.get("textures", {}).items()}, "elements": els}
    if l == "mekanism:data_based":
        return {"parent": model(j["no_data"])}
    if l == "neoforge:item_layers":
        return {"parent": "item/generated", "textures": {k: texture(v) for k, v in j.get("textures", {}).items()}}
    if l == "computercraft:turtle":
        return {"parent": model(j["model"])}
    if l == "immersiveengineering:conf_sides":
        # ModelConfigurableSides：整格，各面贴图 = base_name_<面名>_<配置>；先按没配置（none）画，18 张都放进贴图表
        side = {"side_top_bottom": lambda d: d if d in ("up", "down") else "side", "side_vertical": lambda d: "up" if d in ("up", "down") else "side",
                "vertical": lambda d: "up" if d in ("up", "down") else "side", "all_same_texture": lambda d: "side"}[j["type"]]
        name = j["base_name"]
        tex = {}
        for d in ("down", "up", "north", "south", "west", "east"):
            for c in ("none", "in", "out"):
                nm = side(d) if j["type"] == "vertical" and d not in ("up", "down") else f"{side(d)}_{c}"
                tex[f"{d}_{c}"] = texture(f"{name}_{nm}")
        tex["particle"] = tex["down_none"]
        return {"parent": "block/block", "textures": tex, "elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "faces": {d: {"texture": f"#{d}_none", "cullface": d} for d in ("down", "up", "north", "south", "west", "east")}}]}
    if l == "immersiveengineering:models/conveyor":
        # ModelConveyor 是代码拼的几何体：客户端 conveyor.rs 照源码现拼（方块按方块实体、物品按盖板），这里只留空模型和 TRANSFORMATION_MAP
        return {"parent": "block/block", "textures": {"particle": texture("immersiveengineering:block/conveyor/off")}, "elements": [], "display": CONVEYOR_DISPLAY}
    if l == "immersiveengineering:feedthrough":
        # FeedthroughModel：两头是接线器、中间是被穿过的方块（方块实体决定）；先画两头
        return {"parent": model("immersiveengineering:block/connector/connector_lv")}
    if l == "immersiveengineering:potion_bucket":
        return {"parent": "item/generated", "textures": {"layer0": "item/bucket"}}
    if l == "immersiveengineering:models/coresample":
        # ModelCoresample 按样本里的矿物拼一根柱子（客户端 coresample.rs 现拼）；这里是没样本时的石头柱。
        # 原版 getTransforms = NO_TRANSFORMS：各处都不摆；usesBlockLight = false：界面里平光
        ident = {"rotation": [0, 0, 0], "translation": [0, 0, 0], "scale": [1, 1, 1]}
        return {"parent": "block/block", "textures": {"s": "block/stone", "particle": "block/stone"}, "gui_light": "front",
                "display": {k: ident for k in ("gui", "ground", "fixed", "head", "thirdperson_righthand", "thirdperson_lefthand", "firstperson_righthand", "firstperson_lefthand")},
                "elements": [{"from": [6, 0, 6], "to": [10, 16, 10], "faces": {d: {"texture": "#s"} for d in ("down", "up", "north", "south", "west", "east")}}]}
    if l == "mekanism:robit":
        # RobitBakedModel：皮肤贴图由物品决定，默认皮肤
        o = {k: v for k, v in j.items() if k in ("elements", "display", "parent", "gui_light")}
        for e in o.get("elements", []):
            for k in ("name", "neoforge_data"): e.pop(k, None)
        return o | {"textures": {"robit": texture("mekanism:entity/robit/robit"), "particle": texture("mekanism:entity/robit/robit")}}
    if l == "neoforge:fluid_container":
        # 桶：照 NeoForge DynamicFluidContainerModel。底 = 空桶，第二层 = 流体静止贴图（第一帧）按 mask/bucket_fluid 的形状抠出来、
        # 按流体染色（物品定义的 tints[1]，在写物品定义后补上）
        return fluid_bucket_model(j, name_hint)
    if l:
        unsupported.setdefault(l, name_hint)
        return {"parent": "block/block", "textures": {"particle": "block/iron_block"}, "elements": []}
    if "parent" in j and not j["parent"].split(":")[-1].startswith("builtin/"): j["parent"] = model(j["parent"])
    if "textures" in j: j["textures"] = {k: texture(v) if isinstance(v, str) else v for k, v in j["textures"].items()}
    for e in j.get("elements", []):
        for k in ("name", "color", "uuid", "box_uv"): e.pop(k, None)
    j.pop("overrides", None)
    return j

def model(ref):
    m = res(ref)
    if m is None: missing.add(ref); return ref
    ns = ref.split(":", 1)[0] if ":" in ref else "minecraft"
    if ns == "minecraft" or m in done_models: return m
    done_models.add(m)
    j = mod_json(ref)
    if j is None: missing.add(ref); return m
    write_model(m, convert(j, ref))
    return m

# --- 流体桶（neoforge:fluid_container）---
# 流体的静止贴图和染色：IClientFluidTypeExtensions.getStillTexture / getTintColor，和 client/src/home/ie.rs fluid_tex() 是同一张表
MEK_FLUID_TINT = {"oxygen": 0xFF6CE2FF, "chlorine": 0xFFCFE800, "sulfur_dioxide": 0xFFA99D90, "sulfur_trioxide": 0xFFCE6C6C, "sulfuric_acid": 0xFF82802B,
                  "hydrogen_chloride": 0xFFA8F1E9, "ethene": 0xFFEACCF9, "sodium": 0xFFE9FEF4, "superheated_sodium": 0xFFD19469, "lithium": 0xFFEBA400,
                  "hydrofluoric_acid": 0xFFC6C7BD, "uranium_oxide": 0xFFE1F573, "uranium_hexafluoride": 0xFF809960, "brine": 0xFFFEEF9C,
                  "nutritional_paste": 0xFFEB6CA3, "bioethanol": 0xFFCEEB3D, "deuterium": 0xFFFF3232, "fusion_fuel": 0xFF7E007D, "tritium": 0xFF64FF70}
# IEFluids：两种流体的贴图和名字不一样
IE_STILL = {"high_power_biodiesel": "biodiesel", "phenolic_resin": "resin"}
def fluid_still(fid):
    ns, p = fid.split(":")
    if ns in ("immersiveengineering", "immersivepetroleum"): return f"{ns}:block/fluid/{IE_STILL.get(p, p) if ns == 'immersiveengineering' else p}_still", -1
    if p == "steam": return "mekanism:liquid/steam", -1
    if p == "heavy_water": return "minecraft:block/water_still", 0xFF0D1455
    return "mekanism:liquid/liquid", MEK_FLUID_TINT.get(p, -1)
BUCKET_TINT = {}  # 咱们的模型名 → 流体那层的颜色（ARGB，有符号 int）
def fluid_bucket_model(j, ref):
    from PIL import Image
    assert j.get("parent") == "neoforge:item/bucket" and not j.get("cover_is_mask") and not j.get("flip_gas"), (ref, j)
    still, tint = fluid_still(j["fluid"])
    sns, sp = still.split(":")
    raw = VJAR.read(f"assets/minecraft/textures/{sp}.png") if sns == "minecraft" else jread(sns, f"assets/{sns}/textures/{sp}.png")
    fl = Image.open(io.BytesIO(raw)).convert("RGBA")
    fl = fl.crop((0, 0, fl.width, fl.width))  # 动画贴图取第一帧
    mask = Image.open(io.BytesIO(NEO.read("assets/neoforge/textures/item/mask/bucket_fluid.png"))).convert("RGBA").resize(fl.size, Image.NEAREST)
    out = Image.new("RGBA", fl.size, (0, 0, 0, 0))
    out.paste(fl, (0, 0), mask.getchannel("A").point(lambda a: 255 if a else 0))
    tex = f"{res(ref)}__fluid"
    b = io.BytesIO(); out.save(b, "PNG"); files[f"textures/{tex}.png"] = b.getvalue()
    BUCKET_TINT[res(ref)] = tint - (1 << 32) if tint >= 1 << 31 else tint
    return {"parent": "item/generated", "textures": {"layer0": "item/bucket", "layer1": tex}}

# --- 沉浸工程告示牌 ---
# 原模组靠方块实体画 1.21.1 的告示牌（entity/signs/<材料>.png，64×32），方块模型里只有粒子。26.3 的告示牌是方块模型
# （template_*sign* + 32×32 贴图）：照 工具\食物导出 的帆布告示牌，把贴图搬成 26.3 的排法，方块状态、模型照抄橡木的。
SIGN_MAP = [((0, 2, 24, 12), (2, 2), ""), ((0, 16, 24, 12), (28, 2), ""), ((0, 0, 24, 2), (2, 0), ""), ((0, 28, 24, 2), (26, 0), "v"), ((24, 2, 2, 12), (26, 2), ""), ((24, 16, 2, 12), (0, 2), ""),
            ((28, 0, 2, 14), (2, 16), ""), ((28, 16, 2, 14), (6, 16), ""), ((30, 0, 2, 14), (4, 16), ""), ((30, 16, 2, 14), (0, 16), ""), ((28, 30, 2, 2), (4, 14), "v")]
HANG_MAP = [((2, 16, 14, 10), (2, 14), ""), ((18, 16, 14, 10), (18, 14), ""), ((16, 16, 2, 10), (16, 14), ""), ((0, 16, 2, 10), (0, 14), ""), ((2, 14, 14, 2), (2, 12), ""), ((2, 26, 14, 2), (16, 12), "v"),
            ((0, 0, 16, 4), (4, 0), ""), ((0, 4, 16, 2), (4, 4), ""), ((0, 7, 16, 2), (24, 4), ""), ((16, 4, 4, 2), (20, 4), ""), ((16, 7, 4, 2), (0, 4), ""), ((0, 9, 16, 4), (20, 0), "hv"),
            ((22, 7, 3, 6), (0, 6), ""), ((28, 8, 3, 4), (6, 7), ""), ((20, 0, 12, 6), (14, 6), "")]
def sign_tex(src, table):
    from PIL import Image
    im = Image.open(io.BytesIO(src)).convert("RGBA")
    k = im.width // 64
    out = Image.new("RGBA", (32 * k, 32 * k), (0, 0, 0, 0))
    for (x, y, w, h), (sx, sy), f in table:
        r = im.crop((sx * k, sy * k, (sx + w) * k, (sy + h) * k))
        if "h" in f: r = r.transpose(Image.FLIP_LEFT_RIGHT)
        if "v" in f: r = r.transpose(Image.FLIP_TOP_BOTTOM)
        out.paste(r, (x * k, y * k))
    b = io.BytesIO(); out.save(b, "PNG"); return b.getvalue()
IE_SIGN_RE = re.compile(r"^immersiveengineering:(treated_wood|steel|aluminum)_(wall_hanging_sign|hanging_sign|wall_sign|sign)$")
IE_SIGN_LIKE = {"sign": "oak_sign", "wall_sign": "oak_wall_sign", "hanging_sign": "oak_hanging_sign", "wall_hanging_sign": "oak_wall_hanging_sign"}
def ie_sign_state(bid):
    from PIL import Image
    m = IE_SIGN_RE.match(bid)
    if not m: return None
    mat, kind = m.groups()
    hanging = "hanging" in kind
    src = jread("immersiveengineering", f"assets/immersiveengineering/textures/entity/signs/{'hanging/' if hanging else ''}{mat}.png")
    tex = f"ie/block/{'hanging_' if hanging else ''}sign_{mat}"
    files[f"textures/{tex}.png"] = sign_tex(src, HANG_MAP if hanging else SIGN_MAP)
    # 编辑界面背景（gui/sign.rs 按 gui/signs/<材料> 找）：立牌照 26.3 的 gui/signs（24×26：牌面 + 杆子正面）。
    # 吊牌原模组没带 gui/hanging_signs/<材料>（1.21.1 里也是缺图），不补
    if not hanging:
        im = Image.open(io.BytesIO(src)).convert("RGBA"); k = im.width // 64
        g = Image.new("RGBA", (24 * k, 26 * k), (0, 0, 0, 0))
        g.paste(im.crop((2 * k, 2 * k, 26 * k, 14 * k)), (0, 0)); g.paste(im.crop((2 * k, 16 * k, 4 * k, 30 * k)), (11 * k, 12 * k))
        bb = io.BytesIO(); g.save(bb, "PNG"); files[f"textures/gui/signs/{mat}.png"] = bb.getvalue()
    particle = texture(js(jread("immersiveengineering", f"assets/immersiveengineering/models/block/{mat}_{'hanging_sign' if hanging else 'sign'}.json"))["textures"]["particle"])
    def walk(v):
        if isinstance(v, dict):
            out = {}
            for k2, x in v.items():
                if k2 == "model" and isinstance(x, str):
                    vm = js(VJAR.read(f"assets/minecraft/models/{x.split(':', 1)[1]}.json"))
                    mine = f"ie/block/{mat}_{kind}__{x.rsplit('/', 1)[1].replace('oak_', '')}"
                    files[f"models/{mine}.json"] = json.dumps({"parent": vm["parent"].split(":", 1)[1], "textures": {"all": tex, "particle": particle}}, separators=(",", ":")).encode()
                    out[k2] = mine
                else:
                    out[k2] = walk(x)
            return out
        if isinstance(v, list): return [walk(x) for x in v]
        return v
    return walk(js(VJAR.read(f"assets/minecraft/blockstates/{IE_SIGN_LIKE[kind]}.json")))

# --- 多方块拆分 ---
SPLIT = {}  # 方块名 → 零件格子列表（不镜像的那份；镜像的那份叫 方块名@m）
def split_parts(j):
    return [tuple(p) for p in j["split_parts"]]
def clip(poly, axis, k, keep_below):
    """Sutherland–Hodgman：留 axis 坐标 <= k（keep_below）或 >= k 的那边；poly = [(点, uv)]"""
    inside = (lambda p: p[0][axis] <= k + 1e-6) if keep_below else (lambda p: p[0][axis] >= k - 1e-6)
    out = []
    for i in range(len(poly)):
        a, b = poly[i], poly[(i + 1) % len(poly)]
        ia, ib = inside(a), inside(b)
        if ia: out.append(a)
        if ia != ib:
            t = (k - a[0][axis]) / (b[0][axis] - a[0][axis])
            out.append(([a[0][j] + (b[0][j] - a[0][j]) * t for j in range(3)], [a[1][j] + (b[1][j] - a[1][j]) * t for j in range(2)]))
    return out
def split_poly(q):
    """一个面 → [(格子, 面)]；面切成多边形后按扇形拆成四边形（三角形的最后一点重复）"""
    pts, uvs, t = q
    lo = [math.floor(min(p[a] for p in pts) / 16 + 1e-6) for a in range(3)]
    hi = [math.floor(max(p[a] for p in pts) / 16 - 1e-6) for a in range(3)]
    # 贴在格子边界上的平面：归边界那一格（和原来按中心点分一样）
    lo = [math.floor(sum(p[a] for p in pts) / len(pts) / 16) if hi[a] < lo[a] else lo[a] for a in range(3)]
    hi = [max(hi[a], lo[a]) for a in range(3)]
    if lo == hi:
        return [(tuple(lo), q)]
    out = []
    base = list(zip(pts, uvs))
    for cx in range(lo[0], hi[0] + 1):
        px = clip(clip(base, 0, cx * 16, False), 0, cx * 16 + 16, True)
        if len(px) < 3: continue
        for cy in range(lo[1], hi[1] + 1):
            py = clip(clip(px, 1, cy * 16, False), 1, cy * 16 + 16, True)
            if len(py) < 3: continue
            for cz in range(lo[2], hi[2] + 1):
                pz = clip(clip(py, 2, cz * 16, False), 2, cz * 16 + 16, True)
                if len(pz) < 3: continue
                i = 1
                while i < len(pz) - 1:
                    quad = [pz[0], pz[i], pz[i + 1], pz[i + 2] if i + 2 < len(pz) else pz[i + 1]]
                    out.append(((cx, cy, cz), ([v[0] for v in quad], [v[1] for v in quad], t)))
                    i += 2
    return out
def bake_split(ref, keep=None, tag=""):
    """basic_split 模型 → 每个零件一个模型（坐标挪回自己那格），返回 [模型名]"""
    m = res(ref) + tag
    j = mod_json(ref)
    parts = split_parts(j)
    qs, tex = inner_quads(j["inner_model"], keep)
    qs = [q for q in qs if q[2] not in SPLIT_DROP_TEX.get(ref, ())]
    by = {p: [] for p in parts}
    for q in qs:
        # ModelSplitter.SplitModel：沿方块边界把面切开，各块归自己那格；ClumpedModel：不在零件表里的格子并到最近的零件
        for cell, piece in split_poly(q):
            if cell not in by:
                c = [sum(p[a] for p in piece[0]) / len(piece[0]) / 16 for a in range(3)]
                cell = min(parts, key=lambda p: sum((p[a] + 0.5 - c[a]) ** 2 for a in range(3)))
            by[cell].append(piece)
    if os.environ.get("DUMP_SPLIT") and os.environ["DUMP_SPLIT"] in ref and not tag:
        with open(os.environ["DUMP_OUT"], "w") as f:
            for p in parts:
                for q in by[p]:
                    f.write(" ".join(f"{c:.4f}" for pt in q[0] for c in pt) + " | " + " ".join(f"{c:.3f}" for u in q[1] for c in u) + " " + q[2] + "\n")
    names = []
    for i, p in enumerate(parts):
        moved = [([[pt[a] - p[a] * 16 for a in range(3)] for pt in q[0]], q[1], q[2]) for q in by[p]]
        mn = f"{m}__p{i}"
        o = {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(moved)}
        if not moved: o = {"parent": "block/block", "textures": {"particle": o["textures"]["particle"]}, "elements": []}
        write_model(mn, o)
        names.append(mn)
    return parts, names

# 拆分模型里不烘进方块、由引擎按方块实体单独画的组（ShelfCallbacks：箱子按放的是什么换贴图）
SPLIT_KEEP = {"immersiveengineering:block/metal_multiblock/shelf_split": lambda g: not g.startswith("crate_")}
# 拆分模型里按材质拿掉、由引擎单独画的面（ClocheCallbacks：farmland 材质换成土的贴图）
SPLIT_DROP_TEX = {"immersiveengineering:block/metal_device/cloche_split": {"#mtl_farmland"}}
# 单独画的模型（world/data/tech_models.txt，引擎放进 visuals().alts）
DYN_MODELS = []
# ShelfLogic.CRATE_VARIANTS 的贴图，顺序同 sim/src/tech/crates.rs VARIANT_NAMES
SHELF_CRATES = [("shelf_crate", "immersiveengineering:block/multiblocks/shelf_crate"), ("shelf_crate_reinforced", "immersiveengineering:block/multiblocks/shelf_crate_reinforced"),
                ("shulker_box", "minecraft:block/shulker_box")] + [(f"{d}_shulker_box", f"minecraft:block/{d}_shulker_box") for d in
                ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]]
def dyn_model(ref, name, keep, tex_over=None):
    """拆分模型里的几个组，坐标不动（主方块那格为原点），写成单独的模型"""
    j = mod_json(ref)
    qs, tex = inner_quads(j["inner_model"], keep)
    if tex_over: tex = tex | {k: texture(v) for k, v in tex_over.items()}
    write_model(name, {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
    DYN_MODELS.append(name)

def remap_state(s, bname):
    """方块状态里的模型换成咱们的；拆分模型展开成 part=i"""
    parts_n = None
    def is_split(ref):
        j = mod_json(ref)
        return j is not None and j.get("loader") == "immersiveengineering:basic_split"
    if "variants" in s:
        out = {}
        for k, v in s["variants"].items():
            vs = v if isinstance(v, list) else [v]
            if vs and isinstance(vs[0].get("model"), str) and is_split(vs[0]["model"]):
                parts, names = bake_split(vs[0]["model"], SPLIT_KEEP.get(vs[0]["model"]))
                SPLIT.setdefault(bname + ("@m" if "mirrored=true" in k else ""), parts)
                parts_n = len(parts) if parts_n is None else parts_n
                assert parts_n == len(parts), bname
                for i, n in enumerate(names):
                    out[(k + "," if k else "") + f"part={i}"] = dict(vs[0], model=n)
                continue
            out[k] = [dict(x, model=model(x["model"])) for x in vs] if isinstance(v, list) else dict(v, model=model(v["model"]))
        return {"variants": out}, parts_n
    def walk(v):
        if isinstance(v, dict): return {k: (model(x) if k == "model" and isinstance(x, str) else walk(x)) for k, x in v.items()}
        if isinstance(v, list): return [walk(x) for x in v]
        return v
    return walk(s), None

# 原版存在方块实体里、模型按它画的东西，这里做成方块属性（渲染按状态走）：
# - 断路开关的转角（BreakerSwitchBlockEntity.rotation，BreakerSwitchCallbacks 绕模型 y 轴转 90°×rotation）
# - 可配置面（IConfigurableSides，ModelConfigurableSides 按每面 none/in/out 换贴图）
DIRS6 = ("down", "up", "north", "south", "west", "east")
EXTRA_PROPS = {}
for b in ("breaker_switch", "redstone_breaker"):
    EXTRA_PROPS["immersiveengineering:" + b] = [("rotation", ["0", "1", "2", "3"])]
# 结构接线器：锤子一下转 22.5°（ConnectorStructuralBlockEntity.rotation，StructuralConnectorCallbacks 绕模型 y 轴转）
EXTRA_PROPS["immersiveengineering:connector_structural"] = [("rotation", [str(i) for i in range(16)])]
# 第一个值 = 默认：电容顶面进、其余不通（CapacitorBlockEntity 构造）；创造电容六面都出；放液器顶面进、其余出
def sides_default(first): return lambda d: [first(d)] + [x for x in ("none", "in", "out") if x != first(d)]
for b, first in (("capacitor_lv", lambda d: "in" if d == "up" else "none"), ("capacitor_mv", lambda d: "in" if d == "up" else "none"),
                 ("capacitor_hv", lambda d: "in" if d == "up" else "none"), ("capacitor_creative", lambda d: "out"), ("fluid_placer", lambda d: "in" if d == "up" else "out"),
                 ("fluid_pump", lambda d: "in" if d == "down" else "none")):
    EXTRA_PROPS["immersiveengineering:" + b] = [(d, sides_default(first)(d)) for d in DIRS6]
# 木桶 / 金属桶（BarrelBlockEntity）：只有上下能改，默认顶进底出
for b in ("wooden_barrel", "metal_barrel"):
    EXTRA_PROPS["immersiveengineering:" + b] = [("down", ["out", "none", "in"]), ("up", ["in", "none", "out"])]
# OBJ 回调（IEOBJCallback.shouldRenderGroup / getRenderColor）：原版按方块实体的设置显示、染色某些组。
# 这里把设置做成方块属性，状态文件写成 multipart：其余组一块 + 每个特殊组按属性值一块（染色写进 quads 的 "c"）。
DYES = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]
# DyeColor.getTextureDiffuseColor
DYE_RGB = [0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97, 0x169C9C, 0x8932B8, 0x3C44AA, 0x835432, 0x5E7C16, 0xB02E26, 0x1D1D21]
def dye_rule(prop): return [({prop: d}, DYE_RGB[i]) for i, d in enumerate(DYES)]
GROUP_RULES = {
    # RSConnectorCallbacks：io_in / io_out 按输入输出显示，coloured 染频道色；ConnectorRedstoneBlockEntity 默认输入、白色
    "immersiveengineering:connector_redstone": ([("io", ["in", "out"]), ("channel", DYES)],
                                                [("io_in", [({"io": "in"}, None)]), ("io_out", [({"io": "out"}, None)]), ("coloured", dye_rule("channel"))]),
    # ProbeConnectorCallbacks：colour_in 染收的频道、colour_out 染发的频道
    "immersiveengineering:connector_probe": ([("rx", DYES), ("tx", DYES)], [("colour_in", dye_rule("rx")), ("colour_out", dye_rule("tx"))]),
    # 计时器也用 RSConnectorCallbacks：coloured 染输出频道
    "immersiveengineering:redstone_timer": ([("channel", DYES)], [("coloured", dye_rule("channel"))]),
}
for b, (props, _) in GROUP_RULES.items(): EXTRA_PROPS[b] = props
# 状态单元的输出频道（模型不变色，只做成属性）
EXTRA_PROPS["immersiveengineering:redstone_state_cell"] = [("channel", DYES)]
PLAIN_PROPS = {"immersiveengineering:redstone_state_cell"}
# WorkbenchCallbacks：桌上放着蓝图才显示 blueprint 组（原版看方块实体第 0 格）
# ChunkLoaderCallbacks：在工作（renderAsActive）才显示 paper 组
TOGGLE_GROUP = {"immersiveengineering:workbench": ("blueprint", "blueprint"), "immersiveengineering:chunk_loader": ("active", "paper")}
for b, (prop, _) in TOGGLE_GROUP.items(): EXTRA_PROPS[b] = [(prop, ["false", "true"])]
# ChuteCallbacks：斜着（diagonal 组按朝向反向转）或者直的（base + 四面墙，挨着往里送的传送带那面不画）；ChuteBlockEntity 的碰撞箱跟着变
CHUTES = [f"immersiveengineering:chute_{m}" for m in ("iron", "steel", "aluminum", "copper")] + [f"immersiveengineering:chute_colored_{d}" for d in
          ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]]
for b in CHUTES: EXTRA_PROPS[b] = [("diagonal", ["false", "true"])] + [(d, ["true", "false"]) for d in ("north", "south", "west", "east")]
# FluidPipeBlockEntity：六面的连接样子（没有 / 直通 / 法兰）+ 有没有脚手架盖着做成属性，碰撞箱照 getBoxes(showToolView=false)；
# 模型（PipeCallbacks）客户端按属性 + 方块实体（颜色、盖板）现拼，静态模型留空
PIPE = "immersiveengineering:fluid_pipe"
# 通用机械的传输管（模型 loader mekanism:transmitter，按连接拼）；物流管道做到物流那批再加
ENERGY_CUBES = {f"mekanism:{t}_energy_cube" for t in ("basic", "advanced", "elite", "ultimate", "creative")}
TRANSMITTERS = {f"mekanism:{t}_{k}" for t in ("basic", "advanced", "elite", "ultimate") for k in ("universal_cable", "mechanical_pipe", "pressurized_tube", "thermodynamic_conductor", "logistical_transporter")} | {"mekanism:restrictive_transporter", "mekanism:diversion_transporter"}
EXTRA_PROPS[PIPE] = [(d, ["none", "plain", "flange"]) for d in DIRS6] + [("cover", ["false", "true"])]
# 穿墙接线器（FeedthroughBlockEntity.offset / reference）：第几格、哪种线做成属性；被穿过的方块还在方块实体里
FEED = "immersiveengineering:feedthrough"
FEED_WIRES = {"copper": ("connector_lv", 0.5, [0, 4, 8, 12]), "electrum": ("connector_mv", 0.5625, [0, 4, 8, 12]),
              "steel": ("connector_hv", 0.75, [0, 4, 8, 12]), "redstone": ("connector_redstone", 0.5625, [3, 8, 11, 16])}
EXTRA_PROPS[FEED] = [("offset", ["0", "-1", "1"]), ("wire", list(FEED_WIRES))]
PIPE_GROUPS = ["center", "con_xMin", "curve", "tcurve", "con_yMin", "con_zMin", "pipe_y", "pipe_x", "con_yMax", "con_zMax", "con_xMax", "cross", "tcross", "pipe_z", "tcross3", "tcross2", "stopper"]
# RazorWireCallbacks：叠着 / 落地 / 左右墙原版现算，这里做成属性（引擎按邻居重算）；碰撞箱跟着（RazorWireBlockEntity.getShape）
RAZOR = "immersiveengineering:razor_wire"
EXTRA_PROPS[RAZOR] = [("stacked", ["false", "true"]), ("on_ground", ["true", "false"]), ("wall_l", ["true", "false"]), ("wall_r", ["true", "false"])]
def razor_boxes(st):
    f = st["facing"]; L = st["wall_l"] == "true"; R = st["wall_r"] == "true"
    if not ((st["on_ground"] == "true" or st["stacked"] == "true") and (L or R)): return []
    out = []
    if L: out.append([0.8125 if f == "south" else 0, 0, 0.8125 if f == "west" else 0, 0.1875 if f == "north" else 1, 1, 0.1875 if f == "east" else 1])
    if R: out.append([0.8125 if f == "north" else 0, 0, 0.8125 if f == "east" else 0, 0.1875 if f == "south" else 1, 1, 0.1875 if f == "west" else 1])
    return out
def razor_state():
    ref = "immersiveengineering:block/razor_wire"
    m = lambda name, gs: group_model(ref, f"ie/block/razor_wire__{name}", [(lambda g, gs=gs: g in gs, None)])
    free = {"stacked": "false", "on_ground": "false"}
    # shouldRenderGroup：既没叠着也没落地 = 除了木头全画；不然木头按叠没叠挑正 / 倒的、按有没有墙画，有墙那边不画铁丝
    rules = [("wide", ("wire_wide", "barbs_wide"), {}),
             ("left", ("wire_left", "barbs_left"), {"OR": [free, {"wall_l": "false"}]}),
             ("right", ("wire_right", "barbs_right"), {"OR": [free, {"wall_r": "false"}]}),
             ("wood_left", ("wood_left",), {"stacked": "false", "on_ground": "true", "wall_l": "true"}),
             ("wood_right", ("wood_right",), {"stacked": "false", "on_ground": "true", "wall_r": "true"}),
             ("wood_left_inverted", ("wood_left_inverted",), {"stacked": "true", "wall_l": "true"}),
             ("wood_right_inverted", ("wood_right_inverted",), {"stacked": "true", "wall_r": "true"})]
    parts = []
    for name, gs, when in rules:
        mn = m(name, gs)
        for f, y in (("south", 0), ("west", 90), ("north", 180), ("east", 270)):
            w = {"AND": [{"facing": f}, when]} if when else {"facing": f}
            parts.append({"when": w, "apply": {"model": mn, "y": y}})
    return {"multipart": parts}
# PostBlock：连接（hasConnection）原版现算，这里做成属性 north/south/west/east = none / up / down（引擎按邻居重算）
POSTS = [f"immersiveengineering:{m}_post" for m in ("treated", "steel", "alu")]
H4 = ("north", "south", "west", "east")
for b in POSTS: EXTRA_PROPS[b] = [(d, ["none", "up", "down"]) for d in H4]
def post_boxes(st):
    """PostBlock.getMainShape + getConnectionShapes（单位：格）"""
    h = int(st["post_slave"]); off = st["horizontal_offset"]
    out = []
    if h == 0: out.append([0.25, 0, 0.25, 0.75, 1, 0.75])
    elif h <= 2 or off == "none": out.append([0.3125, 0, 0.3125, 0.6875, 1, 0.6875])
    else:
        down = 0.0 if st[off] == "down" else 0.4375
        up = 0.5625 if down == 0 else 1.0
        out.append({"north": [0.3125, down, 0.3125, 0.6875, up, 1.0], "south": [0.3125, down, 0.0, 0.6875, up, 0.6875],
                    "east": [0.0, down, 0.3125, 0.6875, up, 0.6875], "west": [0.3125, down, 0.3125, 1.0, up, 0.6875]}[off])
    if off == "none" and h > 0:
        w = 0.375 if h == 3 else 0.25
        for d in ("south", "west", "north", "east"):  # BY_HORIZONTAL_INDEX
            if st[d] == "none": continue
            y0, y1 = (0.25, 0.8125) if h < 3 else ((0.0, 0.5625) if st[d] == "down" else (0.4375, 1.0))
            hb = [(1 - w) / 2, (1 + w) / 2, (1 - w) / 2, (1 + w) / 2]
            i = 0 if d in ("west", "east") else 2
            if d in ("east", "south"): hb[i], hb[i + 1] = hb[i + 1], 1.0
            else: hb[i + 1], hb[i] = hb[i], 0.0
            out.append([hb[0], y0, hb[2], hb[1], y1, hb[3]])
    return out
OPP = {"north": "south", "south": "north", "west": "east", "east": "west"}
# StructuralArmBlockEntity：一串同向的斜坡合成一条（totalLength / slopePosition / onCeiling），原版存在方块实体里、模型按它现算；
# 这里做成属性 ceiling + slope = "<总长>_<第几块>"（最长 SLOPE_MAX，再长就分成两条）
SLOPES = ["immersiveengineering:steel_slope", "immersiveengineering:alu_slope"]
SLOPE_MAX = 32
SLOPE_VALS = [f"{l}_{p}" for l in range(1, SLOPE_MAX + 1) for p in range(l)]
for b in SLOPES: EXTRA_PROPS[b] = [("ceiling", ["false", "true"]), ("slope", SLOPE_VALS)]
def slope_boxes(st):
    """StructuralArmBlockEntity.getBounds，按朝向转（朝北不转）"""
    l, p = map(int, st["slope"].split("_"))
    lo, hi = (p + 0.5) / l, (p + 1.0) / l
    bs = [[0, 0, 0, 1, lo, 1], [0, lo, 0, 1, hi, 0.5]] if st["ceiling"] == "false" else [[0, 1 - lo, 0, 1, 1, 1], [0, 1 - hi, 0, 1, 1 - lo, 0.5]]
    def rot(b):
        x0, y0, z0, x1, y1, z1 = b
        return {"north": b, "south": [1 - x1, y0, 1 - z1, 1 - x0, y1, 1 - z0], "east": [1 - z1, y0, x0, 1 - z0, y1, x1], "west": [z0, y0, 1 - x1, z1, y1, 1 - x0]}[st["facing"]]
    return [rot(b) for b in bs]
def slope_model(name, tex, l, p, ceiling):
    """StructuralArmCallbacks.modifyQuads（朝北；别的朝向靠状态文件的 y 转）"""
    lower, upper = p / l, (p + 1.0) / l
    lv, uv_ = 16 * lower, 16 * upper
    y03 = 1.0 if ceiling else upper; y12 = 1.0 if ceiling else lower
    y47 = 1.0 - upper if ceiling else 0.0; y56 = 1.0 - lower if ceiling else 0.0
    V = [[0, y03, 0], [0, y12, 1], [1, y12, 1], [1, y03, 0], [0, y47, 0], [0, y56, 1], [1, y56, 1], [1, y47, 0]]
    shrink = lambda v: [(c - 0.5) * 0.999 + 0.5 for c in v]
    quads = []
    def baked(vs, uvs, invert):
        # ModelUtils.createBakedQuad：第 k 个顶点用 vertices[invert ? 3-k : k]，u 看顶点号 > 1，v 按 k 交替 uvs[1] / uvs[3]
        order = [3, 2, 1, 0] if invert else [0, 1, 2, 3]
        vv = [uvs[1], uvs[3], uvs[3], uvs[1]]
        quads.append(([[c * 16 for c in vs[i]] for i in order], [[uvs[2] if i > 1 else uvs[0], vv[k]] for k, i in enumerate(order)], "#texture"))
    def culled(vs, uvs):
        vs = [list(v) for v in vs]
        baked(vs, uvs, False)
        baked([shrink(v) for v in vs], uvs, True)
    def side(vs, left, right, invert):
        if invert: left, right = right, left
        order = [3, 2, 1, 0] if invert else [0, 1, 2, 3]
        vv = [16 - left if ceiling else 0, 16 if ceiling else left, 16 if ceiling else right, 16 - right if ceiling else 0]
        quads.append(([[c * 16 for c in vs[i]] for i in order], [[16 if i > 1 else 0, vv[k]] for k, i in enumerate(order)], "#texture"))
    def sides(invert):
        nonlocal V
        if invert: V = [shrink(v) for v in V]
        side([V[i] for i in (5, 1, 0, 4)], lv, uv_, invert)
        side([V[i] for i in (7, 3, 2, 6)], uv_, lv, invert)
    full = [0, 0, 16, 16]
    culled(V[:4], full)
    culled([V[i] for i in (7, 6, 5, 4)], full)
    sides(False); sides(True)
    if p + 1 == l: culled([V[i] for i in (0, 3, 7, 4)], full)
    write_model(name, {"parent": "block/block", "textures": tex, "quads": quads_json(quads)})
    return name
def slope_state(bid):
    ns, p = bid.split(":")
    j = mod_json(js(jread(ns, f"assets/{ns}/blockstates/{p}.json"))["variants"][""]["model"])
    tex = {k: texture(v) for k, v in j["textures"].items()}
    out = {}
    for c in ("false", "true"):
        for v in SLOPE_VALS:
            l, q = map(int, v.split("_"))
            m = slope_model(f"{SHORT[ns]}/block/{p}__{'c' if c == 'true' else 'f'}{v}", tex, l, q, c == "true")
            for f, y in (("north", 0), ("east", 90), ("south", 180), ("west", 270)):
                out[f"ceiling={c},facing={f},slope={v}"] = {"model": m, "y": y} if y else {"model": m}
    return {"variants": out}
def post_state(bid):
    """basic_split + PostCallbacks：每格画 base 和按连接显示的组（con_<高-1>_<反向>、arm_<反向>_<up/down>）在这格里的那块"""
    ns, p = bid.split(":")
    ref = js(jread(ns, f"assets/{ns}/blockstates/{p}.json"))["variants"][""]["model"]
    j = mod_json(ref)
    cells = {(0, 0, 0): ("0", "none"), (0, 1, 0): ("1", "none"), (0, 2, 0): ("2", "none"), (0, 3, 0): ("3", "none"),
             (0, 3, 1): ("3", "south"), (-1, 3, 0): ("3", "west"), (0, 3, -1): ("3", "north"), (1, 3, 0): ("3", "east")}
    groups = ["base"] + [f"con_{k}_{d}" for k in (0, 1) for d in H4] + [f"arm_{d}_{v}" for d in H4 for v in ("up", "down")]
    sl = {}
    for g in groups:
        parts, names = bake_split(ref, lambda x, g=g: x == g, "_" + g)
        for c, n in zip(parts, names):
            if json.loads(files[f"models/{n}.json"]).get("quads"): sl[(c, g)] = n
    out = []
    for c, (h, off) in cells.items():
        at = {"post_slave": h, "horizontal_offset": off}
        if (c, "base") in sl: out.append({"when": dict(at), "apply": {"model": sl[(c, "base")]}})
        for d in H4:
            for v in ("up", "down"):
                g = f"con_{int(h) - 1}_{OPP[d]}" if h in ("1", "2") else f"arm_{OPP[d]}_{v}" if h == "3" else None
                if g and (c, g) in sl: out.append({"when": at | {d: v}, "apply": {"model": sl[(c, g)]}})
    return {"multipart": out}
# ---- 方块实体给的形状（IEBlockInterfaces.IBlockBounds：碰撞箱 = 选框 = getBlockBounds）----
# 原版没有方块实体时碰撞箱是空的、选框是整格（导出的事实里就是这样），这里照各个 getBlockBounds 按状态算
def nbox(b):
    return [min(b[0], b[3]), min(b[1], b[4]), min(b[2], b[5]), max(b[0], b[3]), max(b[1], b[4]), max(b[2], b[5])]
def tf(b, d):
    """ShapeUtils.transformAABB：绕方块中心转到朝向（水平）"""
    def r(x, z):
        x, z = x - 0.5, z - 0.5
        x, z = {"north": (x, z), "south": (-x, -z), "east": (-z, x), "west": (z, -x)}[d]
        return x + 0.5, z + 0.5
    x0, z0 = r(b[0], b[2]); x1, z1 = r(b[3], b[5])
    return nbox([x0, b[1], z0, x1, b[4], z1])
def m4_facing(d):
    """chickenbones Matrix4(facing) 的 3×4 矩阵（绕方块中心）"""
    import math as _m
    M = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0]]
    def mul(A, B):  # A·B，3×4 当 4×4（末行 0001）
        return [[sum(A[i][k] * (B[k][j] if k < 3 else (1 if j == 3 else 0)) for k in range(4)) for j in range(4)] for i in range(3)]
    def T(x, y, z): return [[1, 0, 0, x], [0, 1, 0, y], [0, 0, 1, z]]
    def R(a, x, y, z):
        c, s_, mc = _m.cos(a), _m.sin(a), 1 - _m.cos(a)
        return [[x * x * mc + c, x * y * mc - z * s_, x * z * mc + y * s_, 0], [x * y * mc + z * s_, y * y * mc + c, y * z * mc - x * s_, 0], [x * z * mc - y * s_, y * z * mc + x * s_, z * z * mc + c, 0]]
    M = mul(M, T(0.5, 0.5, 0.5))
    a = {"up": (_m.pi / 2, 1, 0, 0), "down": (-_m.pi / 2, 1, 0, 0), "south": (_m.pi, 0, 1, 0), "east": (-_m.pi / 2, 0, 1, 0), "west": (_m.pi / 2, 0, 1, 0)}.get(d)
    if a: M = mul(M, R(*a))
    M = mul(M, T(-0.5, -0.5, -0.5))
    return M, mul, T, R
def m4_apply(M, v): return [sum(M[i][k] * v[k] for k in range(3)) + M[i][3] for i in range(3)]
OPPD = {"up": "down", "down": "up", "north": "south", "south": "north", "west": "east", "east": "west"}
def conn_bounds(facing, length):
    """EnergyConnectorBlockEntity.getConnectorBounds"""
    return [{"up": [0.3125, 0, 0.3125, 0.6875, length, 0.6875], "down": [0.3125, 1 - length, 0.3125, 0.6875, 1, 0.6875],
             "south": [0.3125, 0.3125, 0, 0.6875, 0.6875, length], "north": [0.3125, 0.3125, 1 - length, 0.6875, 0.6875, 1],
             "east": [0, 0.3125, 0.3125, length, 0.6875, 0.6875], "west": [1 - length, 0.3125, 0.3125, 1, 0.6875, 0.6875]}[OPPD[facing]]]
def axis(d): return "x" if d in ("east", "west") else "y" if d in ("up", "down") else "z"
def breaker_bounds(st):
    M, mul, T, R = m4_facing(st["facing"])
    import math as _m
    M = mul(mul(mul(M, T(0.5, 0.5, 0)), R(_m.pi / 2 * int(st.get("rotation", "0")), 0, 0, 1)), T(-0.5, -0.5, 0))
    a, b = m4_apply(M, [0.25, 0.1875, 0]), m4_apply(M, [0.75, 0.8125, 0.5])
    return [nbox(a + b)]
def siren_bounds(d):
    base = [[0, 0.25, 0.25, 1, 0.75, 0.75], [0.25, 0.25, 0.25, 0.75, 0.75, 1], [0.3125, 0.75, 0.3125, 0.6875, 1, 0.6875]]
    if d in ("up", "down"): return base + [[0.3125, 0, 0.3125, 0.6875, 0.25, 0.6875], [0.25, 0.25, 0, 0.75, 0.75, 0.25]]
    return [tf(b, d) for b in base + [[0.3125, 0.1875, 0, 0.6875, 0.6875, 0.25]]]
STRIP = [[0, 0, 0, 1, 0.1875, 0.0625], [0, 0, 0.9375, 1, 0.1875, 1], [0, 0, 0, 0.0625, 0.1875, 1], [0.9375, 0, 0, 1, 0.1875, 1], [0, 0.8125, 0.46875, 1, 1, 0.53125], [0.46875, 0.8125, 0, 0.53125, 1, 1]]
CONN_LEN = {"connector_lv": 0.5, "connector_lv_relay": 0.5, "connector_mv": 0.5625, "connector_mv_relay": 0.5, "connector_hv": 0.75, "connector_hv_relay": 0.875,
            "connector_structural": 0.5, "connector_redstone": 0.625, "connector_bundled": 0.625}
# ---- 多方块各格的形状（IE common/blocks/multiblocks/shapes/*Shapes.java，按模板里的位置；朝北、不镜像）----
# MultiblockBEHelperCommon.getShape → MultiblockOrientation.transformRelativeShape：先镜像（x → 1-x）再 ShapeUtils.transformAABB(facing)
# 三种形状（碰撞/选框/支撑）只有电弧炉的选框和柴油机的支撑不同：电弧炉选框算出来跟碰撞一样；柴油机支撑在 be_bounds 外面单独加
FULLB = [[0, 0, 0, 1, 1, 1]]
def _fl(front, right, *bs):
    """Utils.flipBoxes"""
    out = []
    for b in bs:
        b = list(b)
        if right: b = [1 - b[3], b[1], b[2], 1 - b[0], b[4], b[5]]
        if front: b = [b[0], b[1], 1 - b[5], b[3], b[4], 1 - b[2]]
        out.append(b)
    return out
def _in(p, *ps): return tuple(p) in ps
def _bb(p, x0, y0, z0, x1, y1, z1): return x0 <= p[0] <= x1 and y0 <= p[1] <= y1 and z0 <= p[2] <= z1
def sh_metal_press(p): return [[0, 0, 0, 1, 0.125, 1]] if p[1] == 1 and p[0] % 2 == 0 else FULLB
CRUSHER_SLABS = ((3, 0, 2), (1, 0, 2), (0, 0, 2), (3, 0, 1), (1, 0, 1), (3, 0, 0), (2, 0, 0), (1, 0, 0), (0, 0, 0), (0, 1, 1))
def sh_crusher_basic(p):
    x, y, z = p
    if _in(p, *CRUSHER_SLABS): return [[0, 0, 0, 1, 0.5, 1]]
    if _in(p, (2, 1, 1)): return [[0, 0, 0, 1, 0.75, 1]]
    if _in(p, (2, 2, 1)): return []
    if y > 0 and 0 < x < 4:
        x0, x1, z1 = (0.1875 if x == 3 else 0), (0.8125 if x == 1 else 1), (0.8125 if z == 2 else 1)
        return [[x0, 0, 0, x1, 1, z1]]
    return [[0, 0, 0.5, 1, 1, 1]] if _in(p, (0, 1, 2)) else FULLB
def sh_crusher(p):
    x, y, z = p
    if z == 1 and x == 2: return sh_crusher_basic(p)
    if _in(p, (0, 0, 2)): return [[0.125, 0.5, 0.625, 0.25, 1, 0.875], [0, 0, 0, 1, 0.5, 1], [0.75, 0.5, 0.625, 0.875, 1, 0.875]]
    if _bb(p, 1, 1, 1, 3, 2, 1):
        r = []; minY = 0.5
        minX = 0.4375 if x == 1 else 0; maxX = 0.5625 if x == 3 else 1
        if y == 1: r.append([minX, 0.5, 0, maxX, 0.75, 1])
        else: minY = 0
        minX = 0.1875 if x == 1 else (0.5625 if x == 3 else 0)
        maxX = 0.8125 if x == 3 else (0.4375 if x == 1 else 1)
        return r + [[minX, minY, 0, maxX, 1, 1]]
    if z in (0, 2) and y > 0 and 0 < x < 4:
        front, right, left = z == 0, x == 1, x == 3
        r = []; minY = 0.5
        minX = 0.4375 if right else 0; maxX = 0.5625 if left else 1
        minZ = 0.4375 if front else 0; maxZ = 0.5625 if not front else 1
        if y == 1: r.append([minX, 0.5, minZ, maxX, 0.75, maxZ])
        else: minY = 0
        minX = 0.1875 if right else 0; maxX = 0.8125 if left else 1
        minZ = 0.1875 if front else 0.5625; maxZ = 0.8125 if not front else 0.4375
        r.append([minX, minY, minZ, maxX, 1, maxZ])
        if not _in(p, (2, 1, 2), (2, 2, 2), (2, 1, 0), (2, 2, 0)):
            minX = 0.1875 if right else 0.5625; maxX = 0.8125 if left else 0.4375
            minZ = 0.4375 if front else 0; maxZ = 0.5625 if not front else 1
            r.append([minX, minY, minZ, maxX, 1, maxZ])
            if _in(p, (3, 1, 2), (2, 1, 2), (1, 1, 2), (3, 1, 0), (2, 1, 0), (1, 1, 0)):
                minZ = 0.25 if front else 0.5; maxZ = 0.5 if front else 0.75
                r.append([0.25, 0, minZ, 0.75, 0.5, maxZ])
        return r
    if _in(p, (3, 0, 2), (1, 0, 2), (3, 0, 0), (1, 0, 0)):
        return _fl(z == 0, x == 3, [0.25, 0.5, 0.5, 0.5, 1, 0.75], [0, 0, 0, 1, 0.5, 1])
    return sh_crusher_basic(p)
def sh_adv_blast(p):
    x, y, z = p
    if (x == 1 and z == 1) or _in(p, (1, 0, 0), (1, 1, 0), (1, 3, 1)): return FULLB
    if _in(p, (1, 0, 2)): return [[0.1875, 0, 0, 0.8125, 0.8125, 1]]
    b = [0, 0, 0, 1, 1, 1]; ind = 1
    if y == 0: ind = 0.5 if z == 1 else 0.6875
    elif y == 1: ind = 0.5
    elif y == 2: ind = 0.625
    if x == 2: b[3] = 1 - ind
    if x == 0: b[0] = ind
    if z == 2: b[5] = 1 - ind
    if z == 0: b[2] = ind
    return [b]
def sh_arc(p):
    x, y, z = p
    if _in(p, (0, 0, 4)): return [[0, 0, 0, 1, 0.5, 1], [0.125, 0.5, 0.625, 0.25, 1, 0.875], [0.75, 0.5, 0.625, 0.875, 1, 0.875]]
    if z == 0 and y == 1 and 1 <= x <= 3: return [[0, 0, 0.25, 1, 1, 1], [0.25, 0.25, 0, 0.75, 0.75, 0.25]]
    if x % 4 == 0 and z <= 2:
        r = [[0, 0, 0, 1, 0.5, 1]] if y == 0 else []
        flip = x == 4
        minX = 0.5 if not flip else 0; maxX = 0.5 if flip else 1
        r.append([minX, 0.5 if y == 0 else 0, 0, maxX, 1, 1])
        mv = 4 - z - 2
        a0, a1 = (0.125, 0.375) if not flip else (0.625, 0.875)
        b0, b1 = (0.375, 0.5) if not flip else (0.5, 0.625)
        if y == 0:
            r += [[a0, 0.6875, -1.625 + mv, a1, 0.9375, 0.625 + mv], [b0, 0.6875, 0.375 + mv, b1, 0.9375, 0.625 + mv], [b0, 0.6875, -1.625 + mv, b1, 0.9375, -1.375 + mv]]
        elif y == 1:
            oy = 0.6875 if x == 0 else 0
            r += [[a0, 0.125, -1.625 + mv, a1, 0.375, 0.625 + mv], [b0, 0.125 + oy, 0.375 + mv, b1, 0.375 + oy, 0.625 + mv]]
            if x == 0: r.append([a0, 0.375, 0.375 + mv, a1, 1.0625, 0.625 + mv])
            r.append([b0, 0.125, -1.625 + mv, b1, 0.375, -1.375 + mv])
        elif _in(p, (4, 2, 2), (0, 2, 2)):
            r.append([b0, 0.25, 0.25, b1, 0.75, 0.75])
        return r
    if _in(p, (3, 0, 4), (1, 0, 4)): return [[0, 0, 0, 1, 0.5, 0.5625]]
    if y == 0 and z > 0 and not _in(p, (2, 0, 4)): return [[0, 0, 0, 1, 0.5, 1]]
    if _in(p, (0, 1, 4)): return [[0, 0, 0.5, 1, 1, 1]]
    if _bb(p, 1, 1, 1, 3, 1, 2):
        b = [0, 0.5, 0, 1, 1, 1] if x == 2 else _fl(False, x == 3, [0.125, 0.5, 0.125, 1, 1, 0.875])[0]
        if z == 2: b = [b[0], b[1], b[2] + 0.875, b[3], b[4], b[5] + 0.875]
        return [b]
    if _in(p, (4, 1, 1), (0, 1, 1)): return _fl(False, x == 4, [0.125, 0.125, 0, 0.375, 0.375, 1])
    if _in(p, (2, 3, 0)): return [[0, 0, 0.375, 1, 1, 0.625]]
    if _in(p, (2, 4, 0)): return [[0, 0, 0.3125, 1, 0.9375, 1]]
    if _in(p, (2, 4, 1)): return [[0, 0.625, 0, 1, 0.9375, 1]]
    if _in(p, (2, 4, 2)): return [[0, 0, 0, 1, 0.9375, 0.875]]
    if _in(p, (3, 2, 4), (1, 2, 4), (3, 3, 0), (1, 3, 0), (3, 4, 0), (1, 4, 0)): return _fl(False, x == 3, [0.5, 0, 0, 1, 1, 1])
    return FULLB
ASM_FULL = ((1, 1, 2), (1, 1, 1), (1, 1, 0), (1, 2, 1))
def sh_assembler(p):
    x, y, z = p
    if y == 0 or _in(p, *ASM_FULL): return FULLB
    b = [0, 0, 0, 1, 1, 1]
    if z == 0: b[2] = 0.25
    elif z == 2: b[5] = 0.75
    if x == 0: b[0] = 0.1875
    elif x == 2: b[3] = 0.8125
    return [b]
def sh_auto_workbench(p):
    x, y, z = p
    if y == 0 or _in(p, (0, 1, 2), (0, 1, 1)): return FULLB
    if _in(p, (1, 1, 1), (2, 1, 1), (0, 1, 0), (1, 1, 0)): return [[0, 0, 0, 1, 0.125, 1]]
    b = [0, 0, 0, 1, 1, 1]
    if _in(p, (1, 1, 2), (2, 1, 2)):
        b[4] = 0.8125; b[2] = 0.1875
        if _in(p, (2, 1, 2)): b[3] = 0.875
    if _in(p, (2, 1, 0)): b[4] = 0.3125; b[2] = 0.25; b[3] = 0.875
    return [b]
def sh_bottling(p):
    x, y, z = p
    if _in(p, (1, 0, 0)): return [[0, 0, 0, 1, 0.5, 1]]
    if y == 0 or _in(p, (2, 1, 0)): return FULLB
    if z == 1 and y == 1: return [[0, 0, 0, 1, 0.125, 1]]
    if _in(p, (1, 1, 0)): return [[0.0625, 0, 0.0625, 0.9375, 1, 0.9375]]
    if _in(p, (1, 2, 1)): return [[0.21875, -0.4375, 0, 0.78125, 0.5625, 0.78125]]
    return [[0.125, -1, 0.8125, 0.875, 0.25, 1]] if _in(p, (1, 2, 0)) else FULLB
def sh_silo_tank(h, legs):
    def f(p):
        x, y, z = p
        center = x == 1 and z == 1
        if not center and y == 0:
            if legs: return [[0.75 if x == 2 else 0, 0, 0.75 if z == 2 else 0, 0.25 if x == 0 else 1, 1, 0.25 if z == 0 else 1]]
            return [[0.375, 0, 0.375, 0.625, 1, 0.625]]
        if not center and y == h:
            return [[0, 0, 0, 1, 0.5, 1], [0.5 if x == 0 else 0, 0, 0.5 if z == 0 else 0, 0.5 if x == 2 else 1, 1, 0.5 if z == 2 else 1]]
        return FULLB
    return f
def sh_sawmill(p):
    x, y, z = p
    if _in(p, (0, 0, 0), (4, 0, 0), (4, 0, 2)): return [[0, 0, 0, 1, 0.5, 1]]
    if _in(p, (0, 0, 2)): return [[0, 0, 0, 1, 0.5, 1], [0.125, 0.5, 0.625, 0.25, 1, 0.875], [0.75, 0.5, 0.625, 0.875, 1, 0.875]]
    if _in(p, (0, 1, 2)): return [[0, 0, 0.5, 1, 1, 1]]
    if _in(p, (1, 1, 1)): return [[0.25, 0, 0, 0.875, 1, 1]]
    if _in(p, (1, 1, 2)): return [[0.25, 0, 0, 0.875, 1, 0.125], [0.25, 0, 0.125, 0.875, 0.875, 0.75], [0.1875, 0, 0, 0.9375, 0.125, 0.8125]]
    if _in(p, (1, 0, 2)): return [[0, 0, 0, 1, 0.5, 1], [0.1875, 0.5, 0, 0.9375, 1, 0.8125], [0.9375, 0.5, 0.25, 1, 0.875, 0.625]]
    if _in(p, (2, 0, 2)): return [[0, 0, 0, 1, 0.5, 1], [0, 0.5, 0.25, 1, 0.875, 0.625]]
    return [[0, 0, 0, 1, 0.125, 1]] if y == 1 and z == 1 else FULLB
def _diesel_bounds(p):
    x, y, z = p
    if _in(p, (1, 0, 4)): return [[0, 0.5, -0.625, 1, 1.5, 1]]
    if _in(p, (0, 0, 4), (2, 1, 0), (2, 2, 0)): return [[0, 0, 0, 0.5, 0.8125 if y == 2 else 1, 1.125 if z == 0 else 1]]
    if _in(p, (2, 0, 4), (0, 1, 0), (0, 2, 0)): return [[0.5, 0, 0, 1, 0.8125 if y == 2 else 1, 1.125 if z == 0 else 1]]
    if _in(p, (1, 2, 0)): return [[0, 0, 0, 1, 0.8125, 0.625]]
    if y == 1 and z == 4: return [[0, 0.5, 0, 1, 1, 1]]
    if x == 1 and y > 0 and z == 3: return [[0.0625, 0, 0, 0.9375, 0.3125 if y == 2 else 1, 0.625]]
    if _bb(p, 1, 2, 1, 1, 2, 2): return [[0.0625, 0, 0, 0.9375, 0.3125, 1]]
    if x % 2 == 0 and y == 0: return [[0, 0, 0, 1, 0.5, 1]]
    lt = y == 0 or (y == 1 and z > 2)
    if x == 0 and y < 2: return [[0.9375, -0.5, 0, 1, 0.625, 0.625 if lt else 1]]
    if x == 2 and y < 2: return [[0, -0.5, 0, 0.0625, 0.625, 0.625 if lt else 1]]
    if x % 2 == 0 and y == 2 and z == 2: return _fl(False, x == 2, [0.5625, 0, -0.0625, 1.0625, 1.125 if x == 2 else 0.75, 0.4375])
    return FULLB
def sh_diesel(p):
    x, y, z = p
    if _in(p, (1, 1, 4)): return [[0, 0.5, 0, 1, 1, 1], [0, -0.5, -0.625, 1, 0.5, 1]]
    if y == 1 and z == 4: return _fl(False, x == 2, [0, 0.5, 0, 1, 1, 1], [0.125, 0, 0.125, 0.375, 0.5, 0.375], [0.125, 0, 0.625, 0.375, 0.5, 0.875])
    if _in(p, (2, 1, 2)): return _diesel_bounds(p) + [[0.5, 0.25, 0.3125, 1, 0.75, 0.6875], [0.6875, -0.5, 0.4375, 0.8125, 0.25, 0.5625]]
    if x % 2 == 0 and y == 0 and z < 4:
        l = [_diesel_bounds(p)[0]]
        if z > 2: l += [[0.125, 0.5625, 0.25, 1, 0.8125, 0.5], [0.125, 0.5625, 0.5, 0.375, 0.8125, 1]]
        elif z > 0:
            o = 0 if z > 1 else 1
            l.append([0.4375, 0.5, -0.5625 + o, 1, 1, 0.75 + o])
        if z < 2:
            o = 0 if z == 1 else 1
            l += [[0.375, 0.5625, 0.5625 + o, 0.4375, 0.8125, 0.8125 + o], [0.375, 0.5625, -0.875 + o, 0.5, 0.8125, -0.625 + o], [0.125, 0.5625, -0.875 + o, 0.375, 0.8125, 0.8125 + o]]
        return _fl(False, x == 2, *l)
    return _diesel_bounds(p)
def sh_excavator(p):
    x, y, z = p
    if x == 2 and z == 4: return [[0, 0, 0, 0.5, 1, 1], [0.5, 0.25, 0.25, 1, 0.75, 0.75]]
    if z < 3 and y == 0 and x == 0:
        s = [0.5, 0, 0, 1, 1, 1]
        if z == 2: return [s, [0, 0.5, 0, 0.5, 1, 0.5]]
        return [s, [0, 0.5, 0, 0.5, 1, 1]] if z == 1 else [s, [0, 0.5, 0.5, 0.5, 1, 1]]
    if _in(p, (2, 2, 2)): return [[0, 0, 0.375, 1, 1, 0.5], [0.875, 0, 0, 1, 1, 0.375]]
    if _in(p, (2, 2, 0)): return [[0, 0, 0.5, 1, 1, 0.625], [0.875, 0, 0.625, 1, 1, 1]]
    if _in(p, (0, 2, 2)): return [[0, 0, 0, 1, 0.5, 0.5]]
    if _in(p, (0, 2, 1)): return [[0, 0, 0, 1, 0.5, 1]]
    if _in(p, (0, 2, 0)): return [[0, 0, 0.5, 1, 0.5, 1]]
    if _in(p, (2, 2, 1)): return [[0.875, 0, 0, 1, 1, 1]]
    if z < 3 and y == 0 and x == 2: return [[0, 0, 0, 0.5, 1, 1]]
    return FULLB
PIPE_ARM = [[0, 0.5, 0.375, 1.125, 0.75, 0.625], [0.875, 0.5, -0.125, 1.125, 0.75, 0.375], [0.875, 0.75, -0.125, 1.125, 1, 0.125]]
SLAB_LEGS = [[0, 0, 0, 1, 0.5, 1], [0.125, 0.5, 0.625, 0.25, 1, 0.875], [0.75, 0.5, 0.625, 0.875, 1, 0.875]]
def sh_fermenter(p):
    x, y, z = p
    if _in(p, (2, 0, 2)): return SLAB_LEGS
    if _bb(p, 0, 0, 0, 1, 0, 1):
        l = _fl(z == 0, x == 1, [0, 0, 0, 1, 0.5, 1], [0.0625, 0.5, 0.6875, 0.3125, 1.1875, 0.9375])
        return l + (PIPE_ARM if _in(p, (1, 0, 1)) else [])
    if _bb(p, 0, 1, 0, 1, 2, 1):
        y0, y1 = (0.1875, 2) if y < 2 else (-0.8125, 1)
        return _fl(z == 0, x == 1, [0.0625, y0, 0, 1, y1, 0.9375])
    if y == 0 and not _in(p, (2, 0, 1), (0, 0, 2)): return [[0, 0, 0, 1, 0.5, 1]]
    return [[0, 0, 0.5, 1, 1, 1]] if _in(p, (2, 1, 2)) else FULLB
def sh_mixer(p):
    x, y, z = p
    if _in(p, (2, 0, 2)): return SLAB_LEGS
    if x > 0 and y == 0 and z < 2:
        r = _fl(z == 0, x == 2, [0, 0, 0, 1, 0.5, 1], [0.0625, 0.5, 0.6875, 0.3125, 1, 0.9375])
        return r + (PIPE_ARM if _in(p, (1, 0, 1)) else [])
    if x > 0 and y == 1 and z < 2:
        return _fl(z == 0, x == 2, [0.1875, -0.25, 0, 1, 0, 0.8125], [0.0625, 0, 0, 0.1875, 1, 0.9375], [0.1875, 0, 0.8125, 1, 1, 0.9375])
    if _in(p, (0, 2, 1)): return [[0.1875, 0, 0.1875, 1, 0.625, 0.6875]]
    if _in(p, (1, 2, 1)): return [[0.5625, 0.1875, -0.4375, 1.4375, 1, 0.4375], [0, 0, 0, 0.5625, 0.875, 0.5]]
    if y == 0 and not _in(p, (0, 0, 2), (0, 0, 1), (1, 0, 2)): return [[0, 0, 0, 1, 0.5, 1]]
    return [[0, 0, 0.5, 1, 1, 1]] if _in(p, (2, 1, 2)) else FULLB
def sh_refinery(p):
    x, y, z = p
    if z % 2 == 0 and y == 0 and x % 4 == 0:
        l = _fl(z == 0, x == 0, [0, 0, 0, 1, 0.5, 1], [0.25, 0.5, 0, 0.5, 1.375, 0.25])
        if _in(p, (4, 0, 2)): l += [[0.125, 0.5, 0.625, 0.25, 1, 0.875], [0.75, 0.5, 0.625, 0.875, 1, 0.875]]
        return l
    if z % 2 == 0 and y == 0 and x % 2 == 1:
        return _fl(z == 0, x == 1, [0, 0, 0, 1, 0.5, 1], [0, 0.5, 0, 0.25, 1.375, 0.25])
    if z < 2 and y > 0 and x % 2 == 1 or z < 2 and y > 0 and x % 4 == 0:
        z0, z1 = (-0.25, 1.25) if z != 0 else (0.75, 2.25)
        y0, y1 = (0.5, 2) if y == 1 else (-0.5, 1)
        if x % 4 == 0: return _fl(False, x == 4, [0.5, y0, z0, 2, y1, z1])
        return _fl(False, x == 3, [-0.5, y0, z0, 1, y1, z1])
    if _in(p, (0, 0, 2), (1, 0, 2), (3, 0, 2)): return [[0, 0, 0, 1, 0.5, 1]]
    if _in(p, (4, 1, 2)): return [[0, 0, 0.5, 1, 1, 1]]
    return [[0.0625, 0, 0.0625, 0.9375, 1, 0.9375]] if _in(p, (2, 1, 2)) else FULLB
def sh_squeezer(p):
    x, y, z = p
    if _in(p, (2, 0, 2)): return SLAB_LEGS
    if _bb(p, 0, 0, 0, 1, 0, 1):
        l = [[0, 0, 0, 1, 0.5, 1], [0.0625, 0.5, 0.6875, 0.3125, 1, 0.9375]] + (PIPE_ARM if _in(p, (1, 0, 1)) else [])
        return _fl(z == 0, x == 1, *l)
    if _bb(p, 0, 1, 0, 1, 2, 1):
        l = [[0, 0, 0, 1, 0.125, 1]] if y == 1 else []
        y0, y1 = (0.125, 1.125) if y == 1 else (-0.875, 0.125)
        l += [[0, y0, 0.84375, 0.15625, y1, 1], [0.0625, y0, 0, 0.1875, y1, 0.84375], [0.15625, y0, 0.8125, 1, y1, 0.9375]]
        if y == 2: l.append([0.75, 0.375, -0.25, 1.25, 0.9375, 0.25])
        return _fl(z == 0, x == 1, *l)
    if y == 0 and not _in(p, (0, 0, 0), (2, 0, 1)): return [[0, 0, 0, 1, 0.5, 1]]
    return [[0, 0, 0.5, 1, 1, 1]] if _in(p, (2, 1, 2)) else FULLB
def sh_shelf(p):
    x, y, z = p
    r = []
    if y != 0: r.append([0.0625 if x == 0 else 0, -0.1875, 0.0625 if z == 0 else 0, 0.9375 if x == 3 else 1, -0.0625, 0.9375 if z == 1 else 1])
    ly = 0 if y == 0 else -0.0625
    if y != 3:
        if x == 0: r.append([0, ly, 0 if z == 0 else 0.75, 0.25, ly + 1, 0.25 if z == 0 else 1])
        elif x == 3: r.append([0.75, ly, 0 if z == 0 else 0.75, 1, ly + 1, 0.25 if z == 0 else 1])
    if y != 0:
        cx = [0.3125, 0.1875, 0.0625, -0.0625][x]
        r.append([cx, -0.0625, 0.25 if z == 0 else 0, cx + 0.75, 0.6875, 1 if z == 0 else 0.75])
    return r
def sh_chunk_loader(p):
    x, y, z = p
    if y == 0: return FULLB
    base = [0.5 if x == 0 else 0, 0, 0.5 if z == 0 else 0, 0.5 if x == 2 else 1, 0.5 if y == 4 else 1, 0.5 if z == 2 else 1]
    corner = x != 1 and z != 1
    if y == 1 and not corner:
        if x == 0 or z == 2: return FULLB
        if z == 0: return [base, [0, 0.6875, 0.25, 1, 1, 0.5]]
        return [base, [0.5, 0.25, 0.25, 1, 0.75, 0.75]] if x == 2 else [base]
    r = [base]; w_ = 0.25 if y == 1 else 0.375
    if corner: r.append([1 - w_ if x == 2 else 0, 0, 1 - w_ if z == 2 else 0, w_ if x == 0 else 1, 1, w_ if z == 0 else 1])
    if y in (2, 4) and x != 1: r.append([1 - w_ if x == 2 else 0, 1 - w_ if y == 4 else 0, 0, w_ if x == 0 else 1, w_ if y == 2 else 1, 1])
    if y in (2, 4) and z != 1: r.append([0, 1 - w_ if y == 4 else 0, 1 - w_ if z == 2 else 0, 1, w_ if y == 2 else 1, w_ if z == 0 else 1])
    return r
def sh_lightning_rod(p):
    x, y, z = p
    if _in(p, (1, 2, 1)): return [[-0.125, 0, -0.125, 1.125, 1, 1.125]]
    if (x == 1 and z == 1) or (y < 2 and (x + z) % 2 == 1): return FULLB
    if y == 0: return [[0, 0, 0, 1, 0.5, 1]]
    b = [0, 0, 0, 1, 1, 1]
    if x % 2 == 0 and z % 2 == 0:
        if y < 2: b = [0.1875 if x != 0 else 0.5625, -0.5, 0.1875 if z >= 2 else 0.5625, 0.8125 if x != 2 else 0.4375, 1.25, 0.8125 if z != 2 else 0.4375]
        else: b = [0 if x != 0 else 0.375, 0.25, 0 if z >= 2 else 0.375, 1 if x != 2 else 0.625, 0.75, 1 if z != 2 else 0.625]
    elif y >= 2:
        b = [0.375 if x == 0 else 0, 0.25, 0.375 if z == 0 else 0, 0.625 if x == 2 else 1, 0.75, 0.625 if z == 2 else 1]
    return [b]
def sh_radio_tower(p):
    x, y, z = p
    if y < 2:
        if z <= 3 or z == 5 or (z == 4 and y == 0): return FULLB
        if x == 2: return [[0, 0, 0, 1, 0.625, 1]]
        if x == 1: return [[0, 0, 0, 1, 0.5, 1], [0.375, 0.5, 0.3125, 1, 0.625, 1]]
        return [[0, 0, 0, 1, 0.5, 1], [0, 0.5, 0.3125, 0.625, 0.625, 1]] if x == 3 else []
    if y < 10:
        ind = (y - 2) * 0.05
        return [[ind if x == 1 else 0, 0, ind if z == 1 else 0, 1 - ind if x == 3 else 1, 1, 1 - ind if z == 3 else 1]]
    if y < 15:
        side = "north" if z == 0 else "south" if z == 4 else "west" if x == 0 else "east"
        if 1 <= x <= 3 and 1 <= z <= 3: return FULLB
        if y == 14: return [tf([0, 0, 0, 1, 0.3125, 0.5], side), tf([0, 0, 0.5, 1, 0.6875, 1], side)]
        if y == 10: return [tf([0, 0.6875, 0, 1, 1, 0.5], side), tf([0, 0.3125, 0.5, 1, 1, 1], side)]
        if x in (0, 4) and 1 <= z <= 3: return FULLB
        if x < 1 or x > 3 or (z != 0 and z != 4):
            return [[0, 0, 0.5, 1, 1, 1] if z == 0 else [0, 0, 0, 1, 1, 0.5], [0.5, 0, 0, 1, 1, 1] if x == 0 else [0, 0, 0, 0.5, 1, 1]]
        return FULLB
    if x == 2 and z == 2:
        ind = (y - 15) * 0.05
        return [[ind, 0, ind, 1 - ind, 1, 1 - ind]]
    return []
MB_SHAPES = {"crusher": sh_crusher, "sawmill": sh_sawmill, "arc_furnace": sh_arc, "assembler": sh_assembler, "auto_workbench": sh_auto_workbench,
             "advanced_blast_furnace": sh_adv_blast, "bottling_machine": sh_bottling, "diesel_generator": sh_diesel, "excavator": sh_excavator,
             "fermenter": sh_fermenter, "lightning_rod": sh_lightning_rod, "metal_press": sh_metal_press, "mixer": sh_mixer, "refinery": sh_refinery,
             "tank": sh_silo_tank(4, False), "silo": sh_silo_tank(6, True), "shelf": sh_shelf, "squeezer": sh_squeezer, "radio_tower": sh_radio_tower,
             "chunk_loader": sh_chunk_loader}
def mb_pos(bid, st):
    """零件序号 → 模板里的位置（同 sim multiblock.rs pos_in_mb）；返回 (位置, 镜像)"""
    m = next((x for x in MB if f"{x[0]}:{x[1]}" == bid), None)
    if m is None or "part" not in st: return None
    master, size = m[3], m[5]
    mir = st.get("mirrored") == "true" and (NAME[bid] + "@m") in SPLIT
    q = SPLIT[NAME[bid] + ("@m" if mir else "")][int(st["part"])]
    p = [q[i] + master[i] for i in range(3)]
    if mir: p[0] = size[0] - p[0] - 1
    return tuple(p), mir
def mb_bounds(bid, st, extra=()):
    n = bid.split(":")[1]
    if bid.split(":")[0] != "immersiveengineering" or n not in MB_SHAPES: return None
    pm = mb_pos(bid, st)
    if pm is None: return None
    p, mir = pm
    out = []
    for b in list(MB_SHAPES[n](p)) + list(extra):
        if min(b[3] - b[0], b[4] - b[1], b[5] - b[2]) < 1e-7: continue  # Shapes.box 太薄 = 空
        if mir: b = nbox([1 - b[0], b[1], b[2], 1 - b[3], b[4], b[5]])
        out.append(nbox(tf(b, st.get("facing", "north"))))
    return out
def be_bounds(bid, st):
    """None = 不是方块实体给形状的（用导出事实里的）"""
    if (mb := mb_bounds(bid, st)) is not None: return mb
    n = bid.split(":")[1]; f = st.get("facing", "north"); slave = st.get("multiblockslave") == "true"
    if n in CONN_LEN: return conn_bounds(f, CONN_LEN[n])
    if n == "connector_probe": return [{"x": [0, 0.28125, 0.28125, 1, 0.71875, 0.71875], "y": [0.28125, 0, 0.28125, 0.71875, 1, 0.71875], "z": [0.28125, 0.28125, 0, 0.71875, 0.71875, 1]}[axis(f)]]
    if n == "redstone_state_cell":
        return [{"north": [0.3125, 0.3125, 0, 0.6875, 0.6875, 0.875], "south": [0.3125, 0.3125, 0.125, 0.6875, 0.6875, 1], "west": [0, 0.3125, 0.3125, 0.875, 0.6875, 0.6875],
                 "east": [0.125, 0.3125, 0.3125, 1, 0.6875, 0.6875], "down": [0.3125, 0, 0.3125, 0.6875, 0.875, 0.6875], "up": [0.3125, 0.125, 0.3125, 0.6875, 1, 0.6875]}[f]]
    if n == "redstone_timer":
        return [{"north": [0.25, 0, 0, 0.75, 1, 0.5], "south": [0.25, 0, 0.5, 0.75, 1, 1], "west": [0, 0, 0.25, 0.5, 1, 0.75], "east": [0.5, 0, 0.25, 1, 1, 0.75],
                 "down": [0.25, 0, 0, 0.75, 0.5, 1], "up": [0.25, 0.5, 0, 0.75, 1, 1]}[f]]
    if n in ("breaker_switch", "redstone_breaker"): return breaker_bounds(st)
    if n == "charging_station": return [[0 if axis(f) == "x" else 0.125, 0, 0 if axis(f) == "z" else 0.125, 1 if axis(f) == "x" else 0.875, 1, 1 if axis(f) == "z" else 0.875]]
    if n == "coresample": return [[0.28125, 0, 0, 0.71875, 1, 1] if axis(f) == "z" else [0, 0, 0.28125, 1, 1, 0.71875]]
    if n == "electric_lantern": return [[0.1875, 0, 0.1875, 0.8125, 1, 0.8125]]
    if n == "balloon": return [[0.125, 0, 0.125, 0.875, 0.9375, 0.875]]
    if n == "current_transformer":
        bs = [[0.1875, -0.625, 0.1875, 0.8125, 0.8125, 0.8125], [0, -1, 0, 1, -0.625, 1]]
        return bs if slave else [[b[0], b[1] + 1, b[2], b[3], b[4] + 1, b[5]] for b in bs]
    if n == "floodlight":
        ax = axis(f)
        return [[0 if ax == "x" else 0.0625, 0 if ax == "y" else 0.0625, 0 if ax == "z" else 0.0625, 1 if ax == "x" else 0.9375, 1 if ax == "y" else 0.9375, 1 if ax == "z" else 0.9375]]
    if n == "fluid_pump": return [[0.1875, 0, 0.1875, 0.8125, 1, 0.8125]] if slave else [[0, 0, 0, 1, 1, 1]]
    if n == "pipe_valve":
        return {"x": [[0, 0.125, 0.125, 0.125, 0.875, 0.875], [0.125, 0.25, 0.25, 0.3125, 0.75, 0.75], [0.3125, 0.1875, 0.1875, 0.6875, 0.8125, 0.8125], [0.6875, 0.25, 0.25, 0.875, 0.75, 0.75], [0.875, 0.125, 0.125, 1, 0.875, 0.875]],
                "y": [[0.125, 0, 0.125, 0.875, 0.125, 0.875], [0.25, 0.125, 0.25, 0.75, 0.3125, 0.75], [0.1875, 0.3125, 0.1875, 0.8125, 0.6875, 0.8125], [0.25, 0.6875, 0.25, 0.75, 0.875, 0.75], [0.125, 0.875, 0.125, 0.875, 1, 0.875]],
                "z": [[0.125, 0.125, 0, 0.875, 0.875, 0.125], [0.25, 0.25, 0.125, 0.75, 0.75, 0.3125], [0.1875, 0.1875, 0.3125, 0.8125, 0.8125, 0.6875], [0.25, 0.25, 0.6875, 0.75, 0.75, 0.875], [0.125, 0.125, 0.875, 0.875, 0.875, 1]]}[axis(f)]
    if n == "post_transformer": return [tf([0.25, 0, -0.375, 0.75, 1, 0.3125], f)]
    # FeedthroughBlockEntity.getBlockBounds：中间整格，两头 = 接线器形状（朝中间）
    if n == "feedthrough":
        o = st.get("offset", "0")
        return [[0, 0, 0, 1, 1, 1]] if o == "0" else conn_bounds(f if o == "-1" else OPPD[f], FEED_WIRES[st.get("wire", "copper")][1])
    if n == "redstone_switchboard": return [tf(b, f) for b in ([0.125, 0, 0, 0.875, 0.75, 0.375], [0.1875, 0.75, 0.0625, 0.4375, 1, 0.3125], [0.5625, 0.75, 0.0625, 0.8125, 1, 0.3125])]
    if n == "siren": return siren_bounds(f)
    if n == "strip_curtain":
        i = (4 if axis(f) == "z" else 5) if st.get("ceiling_attached") == "true" else {"north": 0, "south": 1, "west": 2, "east": 3}[f]
        return [STRIP[i]]
    if n == "toolbox_block": return [[0.125, 0, 0.25, 0.875, 0.625, 0.75] if axis(f) == "z" else [0.25, 0, 0.125, 0.75, 0.625, 0.875]]
    if n in ("transformer", "transformer_hv"):
        if st.get("part") != "2": return [[0, 0, 0, 1, 1, 1]]
        lo, hi = (0.5, 0.5625) if n == "transformer" else (0.5625, 0.75)
        mir = st.get("mirrored") != "true"  # Pair.of(facing, !getIsMirrored())
        out = []
        for b in ([0, 0, 0.3125, 0.375, lo, 0.6875], [0.625, 0, 0.3125, 1, hi, 0.6875]):
            if mir: b = nbox([1 - b[0], b[1], b[2], 1 - b[3], b[4], b[5]])
            out.append(tf(b, f))
        return out
    if n == "windmill": return [[0.0625, 0.0625, 0, 0.9375, 0.9375, 1] if axis(f) == "z" else [0, 0.0625, 0.0625, 1, 0.9375, 0.9375]]
    # 传送带：没盖板时碰撞 = 选框 = 底下 1/8 那层（斜的选框原版高一格，咱们按状态拿不到斜不斜，先按平的）；竖的 = 背后一面墙
    if n.startswith("conveyor_"):
        return [tf([0, 0, 0, 1, 1, 0.125], f)] if n == "conveyor_vertical" else [[0, 0, 0, 1, 0.125, 1]]
    return None
def pipe_boxes(st):
    if st.get("cover") == "true":
        e = 0.03125
        return [[e, e, e, 1 - e, 1 - e, 1 - e]]
    out = []
    for i, d in enumerate(DIRS6):
        if st.get(d, "none") == "none": continue
        lo = lambda a, b, c: 0.0 if i == a else (b if i == a + 1 else c)
        hi = lambda a, b, c: b if i == a else (1.0 if i == a + 1 else c)
        out.append([lo(4, 0.75, 0.25), lo(0, 0.75, 0.25), lo(2, 0.75, 0.25), hi(4, 0.25, 0.75), hi(0, 0.25, 0.75), hi(2, 0.25, 0.75)])
        if st[d] == "flange":
            out.append([lo(4, 0.875, 0.125), lo(0, 0.875, 0.125), lo(2, 0.875, 0.125), hi(4, 0.125, 0.875), hi(0, 0.125, 0.875), hi(2, 0.125, 0.875)])
    out.append([0.25, 0.25, 0.25, 0.75, 0.75, 0.75])
    return out
def chute_boxes(st):
    """ChuteBlockEntity.BoundingBoxKey.getBoxes（单位：格）"""
    side = {"north": (0, 0, 0, 1, 1, 0.0625), "south": (0, 0, 0.9375, 1, 1, 1), "west": (0, 0, 0, 0.0625, 1, 1), "east": (0.9375, 0, 0, 1, 1, 1)}
    order = ("south", "west", "north", "east")  # BY_HORIZONTAL_INDEX
    cw = {"north": "east", "east": "south", "south": "west", "west": "north"}
    diag = st.get("diagonal") == "true"
    add = [d for d in order if (d != st.get("facing")) if diag] if diag else [d for d in order if st.get(d) == "true"]
    out = [side[d] for d in add]
    for a in order:
        b = cw[a]
        if a not in add and b not in add:
            x, y = side[a], side[b]
            out.append((max(x[0], y[0]), max(x[1], y[1]), max(x[2], y[2]), min(x[3], y[3]), min(x[4], y[4]), min(x[5], y[5])))
    if diag: out.append((0, 0, 0, 1, 0.125, 1))
    return [list(b) for b in out]
def group_model(ref, name, pieces):
    """pieces = [(组过滤, 颜色或 None)] → 一个模型"""
    j = mod_json(ref)
    quads, tex = [], {}
    for keep, color in pieces:
        qs, t = obj_model(j, keep)
        tex |= t
        for q in quads_json(qs):
            if color is not None: q["c"] = color
            quads.append(q)
    write_model(name, {"parent": "block/block", "textures": tex, "quads": quads})
    return name
def group_state(bid):
    ns, p = bid.split(":")
    orig = js(jread(ns, f"assets/{ns}/blockstates/{p}.json"))["variants"]
    rules = GROUP_RULES[bid][1]
    special = {g for g, _ in rules}
    ref = next(iter(orig.values()))["model"]
    base = group_model(ref, f"{SHORT[ns]}/block/{p}__base", [(lambda g: g not in special, None)])
    sub = {(g, k): group_model(ref, f"{SHORT[ns]}/block/{p}__{g}_{k}", [(lambda x, g=g: x == g, color)]) for g, opts in rules for k, (_, color) in enumerate(opts)}
    parts = []
    for key, v in orig.items():
        when = dict(kv.split("=") for kv in key.split(",") if kv)
        rot = {k: v[k] for k in ("x", "y", "uvlock") if k in v}
        parts.append({"when": dict(when), "apply": {"model": base, **rot}})
        for g, opts in rules:
            for k, (cond, _) in enumerate(opts):
                parts.append({"when": when | cond, "apply": {"model": sub[(g, k)], **rot}})
    return {"multipart": parts}
def group_item(bid):
    """物品：getDefaultKey 的样子（各属性取默认值）"""
    ns, p = bid.split(":")
    orig = js(jread(ns, f"assets/{ns}/blockstates/{p}.json"))["variants"]
    props, rules = GROUP_RULES[bid]
    dflt = {k: v[0] for k, v in props}
    special = {g for g, _ in rules}
    pieces = [(lambda g: g not in special, None)]
    for g, opts in rules:
        for cond, color in opts:
            if all(dflt.get(k) == v for k, v in cond.items()): pieces.append((lambda x, g=g: x == g, color))
    return group_model(next(iter(orig.values()))["model"], f"{SHORT[ns]}/item/{p}__default", pieces)

def rotated_model(m, r, n):
    """模型绕方块中心的 y 轴转 360°/n×r（Quaternionf.rotateXYZ(0, θ, 0)）"""
    if r == 0: return m
    j = json.loads(files[f"models/{m}.json"])
    a = math.radians(360 / n * r)
    c, sn = round(math.cos(a), 12), round(math.sin(a), 12)
    def rot(p): x, y, z = p[0] - 8, p[1], p[2] - 8; return [round(x * c + z * sn + 8, 5), y, round(-x * sn + z * c + 8, 5)]
    j["quads"] = [dict(q, v=[rot(p) for p in q["v"]]) for q in j.get("quads", [])]
    write_model(f"{m}__r{r}", j)
    return f"{m}__r{r}"
def extra_state(bid, st):
    if bid in GROUP_RULES: return group_state(bid)
    # 只记设置、不改样子的属性：原来的 variants 原样改写成 multipart（不看新属性）
    if bid in PLAIN_PROPS:
        return {"multipart": [{"when": dict(kv.split("=") for kv in k.split(",") if kv), "apply": v} for k, v in st["variants"].items()]}
    if bid in POSTS: return post_state(bid)
    if bid == RAZOR: return razor_state()
    if bid in SLOPES: return slope_state(bid)
    if bid in CHUTES:
        ns, p = bid.split(":")
        ref = next(iter(js(jread(ns, f"assets/{ns}/blockstates/{p}.json"))["variants"].values()))["model"]
        m = lambda g: group_model(ref, f"{SHORT[ns]}/block/{p}__{g}", [(lambda x, g=g: x == g, None)])
        parts = [{"when": {"diagonal": "false"}, "apply": {"model": m("base")}}]
        parts += [{"when": {"diagonal": "false", d: "true"}, "apply": {"model": m(d)}} for d in ("north", "south", "west", "east")]
        # Matrix4(facing.getOpposite())：朝北 = 转 180，朝东 = 西 = 转 270
        parts += [{"when": {"diagonal": "true", "facing": f}, "apply": {"model": m("diagonal"), "y": y}} for f, y in (("north", 180), ("south", 0), ("east", 270), ("west", 90))]
        return {"multipart": parts}
    if bid == PIPE:
        return {"multipart": [{"apply": {"model": "ie/block/fluid_pipe_empty"}}]}
    if bid in TOGGLE_GROUP:
        prop, grp = TOGGLE_GROUP[bid]
        ns, p = bid.split(":")
        orig = js(jread(ns, f"assets/{ns}/blockstates/{p}.json"))["variants"]
        out = {}
        for on in ("false", "true"):
            for k, v in orig.items():
                _, names = bake_split(v["model"], None if on == "true" else (lambda g, grp=grp: g != grp), "" if on == "true" else "_plain")
                for i, n in enumerate(names): out[f"{k},part={i},{prop}={on}"] = dict(v, model=n)
        return {"variants": out}
    if EXTRA_PROPS[bid][0][0] == "rotation":
        n = len(EXTRA_PROPS[bid][0][1])
        return {"variants": {f"{k},rotation={r}": dict(v, model=rotated_model(v["model"], r, n)) for k, v in st["variants"].items() for r in range(n)}}
    # ModelConfigurableSides：每面一块，贴图 = base_name_<面名>_<配置>
    ns, p = bid.split(":")
    orig = js(jread(ns, f"assets/{ns}/blockstates/{p}.json"))["variants"]
    # 泵：下面那格是可配置面，上面那格（multiblockslave=true）是 OBJ
    top = orig.pop("multiblockslave=true", None)
    mj = mod_json(next(iter(orig.values()))["model"])
    side = {"side_top_bottom": lambda d: d if d in ("up", "down") else "side", "side_vertical": lambda d: "up" if d in ("up", "down") else "side",
            "vertical": lambda d: "up" if d in ("up", "down") else "side", "all_same_texture": lambda d: "side"}[mj["type"]]
    props = {k for k, _ in EXTRA_PROPS[bid]}
    parts = []
    for d in DIRS6:
        # VERTICAL：侧面不分配置（贴图 base_side），也不是属性 → 一块不带条件
        for cfg in (("none", "in", "out") if d in props else ("none",)):
            m = f"{SHORT[ns]}/block/{p}__{d}_{cfg}"
            t = texture(f"{mj['base_name']}_{side(d)}" if mj["type"] == "vertical" and d not in ("up", "down") else f"{mj['base_name']}_{side(d)}_{cfg}")
            write_model(m, {"parent": "block/block", "textures": {"t": t, "particle": t}, "elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "faces": {d: {"texture": "#t", "cullface": d}}}]})
            parts.append({"when": {d: cfg}, "apply": {"model": m}} if d in props else {"apply": {"model": m}})
    if top is not None:
        for x in parts: x.setdefault("when", {})["multiblockslave"] = "false"
        parts.append({"when": {"multiblockslave": "true"}, "apply": {"model": model(top["model"])}})
    return {"multipart": parts}

# 代码里直接用、模型里没引用的贴图（ConnectionRenderer 的电线）
for t in ("immersiveengineering:block/wire",): texture(t)
# 展示框里的蓝图（ClientEventHandler.onRenderItemFrame）画的底图
print("蓝图框贴图：", texture("immersiveengineering:models/blueprint_frame"))

PARTS_OF = {}
for b in blocks:
    ns, p = b["id"].split(":")
    s = jread(ns, f"assets/{ns}/blockstates/{p}.json")
    if s is None: print("没有方块状态：", b["id"]); continue
    st, n = remap_state(js(s), NAME[b["id"]])
    if b["id"] in POSTS: n = 0  # 杆子按 post_slave / horizontal_offset 选格，不要 part
    if n: PARTS_OF[b["id"]] = n
    if b["id"] in EXTRA_PROPS and b["id"] != FEED: st = extra_state(b["id"], st)
    # LanternCallbacks：base + 贴着的那一面的挂件（朝下 = 顶上挂，朝上 = 底下立）
    if b["id"] == "immersiveengineering:lantern":
        ref = "immersiveengineering:block/lantern"
        base = group_model(ref, "ie/block/lantern__base", [(lambda g: g == "base", None)])
        att = {"down": "t", "up": "b", "north": "n", "south": "s", "west": "w", "east": "e"}
        st = {"multipart": [{"apply": {"model": base}}] + [{"when": {"facing": f}, "apply": {"model": group_model(ref, f"ie/block/lantern__{f}", [(lambda g, a=a: g == f"attach_{a}", None)])}} for f, a in att.items()]}
    # SirenCallbacks：朝上下 = main + base + extra_horn，朝四周 = main + wallmount（旋转照原状态文件）
    if b["id"] == "immersiveengineering:siren":
        ref = "immersiveengineering:block/connector/siren"
        vis = {True: ("main", "base", "extra_horn"), False: ("main", "wallmount")}
        mods = {k: group_model(ref, f"ie/block/siren__{'v' if k else 'h'}", [(lambda g, s=s: g in s, None)]) for k, s in vis.items()}
        st = {"variants": {k: dict(v, model=mods[dict(kv.split("=") for kv in k.split(",") if kv).get("facing") in ("up", "down")]) for k, v in st["variants"].items()}}
    # 气球：静态只留 base，四块彩色的跟方块实体走（BalloonCallbacks 按 style 和两种颜色上色）
    if b["id"] == "immersiveengineering:balloon":
        st = {"variants": {"": {"model": group_model("immersiveengineering:block/balloon", "ie/block/balloon__base", [(lambda g: g == "base", None)])}}}
    # 条帘：静态只留横杆（不带 tintindex 的面），帘子跟方块实体的颜色走（getRenderColour）
    if b["id"] == "immersiveengineering:strip_curtain":
        rail = {}
        for k, v in st["variants"].items():
            src = v["model"]
            if src not in rail:
                short = src.split("/")[-1]
                j = convert(mod_json(f"immersiveengineering:block/{short}"), src)
                write_model(f"ie/block/{short}__rail", dict(j, elements=[e for e in j["elements"] if all("tintindex" not in f for f in e["faces"].values())]))
                write_model(f"ie/dyn/{short}_strips", dict(j, elements=[dict(e, faces={d: {x: y for x, y in f.items() if x != "tintindex"} for d, f in e["faces"].items()}) for e in j["elements"] if any("tintindex" in f for f in e["faces"].values())]))
                DYN_MODELS.append(f"ie/dyn/{short}_strips")
                rail[src] = f"ie/block/{short}__rail"
        st = {"variants": {k: dict(v, model=rail[v["model"]]) for k, v in st["variants"].items()}}
    # LogicUnitCallbacks.getIEOBJState：静态只画 base + tubes，board_i 跟方块实体第 i 格有没有电路板走（ie/dyn/logic_unit_board_i）
    if b["id"] == "immersiveengineering:logic_unit":
        ref = "immersiveengineering:block/wooden_device/logic_unit"
        base = group_model(ref, "ie/block/logic_unit__base", [(lambda g: g in ("base", "tubes"), None)])
        st = {"variants": {k: dict(v, model=base) for k, v in st["variants"].items()}}
        for i in range(10):
            group_model(ref, f"ie/dyn/logic_unit_board_{i}", [(lambda g, i=i: g == f"board_{i}", None)])
            DYN_MODELS.append(f"ie/dyn/logic_unit_board_{i}")
    # 探照灯：静态模型留空（FloodlightCallbacks 不管方块状态的旋转，整个跟方块实体走）
    if b["id"] == "immersiveengineering:floodlight":
        st = {"variants": {"": {"model": "ie/block/floodlight_empty"}}}
    # 能量立方：方块只画框架，各面指示灯、接口按方块实体的面配置画（EnergyCubeBakedModel）；物品还是框架 + 不亮的灯
    if b["id"] in ENERGY_CUBES:
        _t = b["id"].split(":")[1].split("_")[0]
        _bj = mod_json("mekanism:block/energy_cube/base")
        _tj = mod_json(f"mekanism:block/energy_cube/{_t}")
        _tx = {k: texture(v) for k, v in (_bj.get("textures", {}) | _tj.get("textures", {})).items()}
        write_model(f"mek/block/energy_cube/{_t}_frame", {"parent": "block/block", "textures": _tx, "elements": _bj["frame"]})
        st = {"variants": {k: dict(v, model=f"mek/block/energy_cube/{_t}_frame") for k, v in st["variants"].items()}}
    # 通用机械传输管：静态模型留空，按方块实体存的各面连接拼（TransmitterBakedModel）
    if b["id"] in TRANSMITTERS:
        st = {"variants": {"": {"model": "mek/block/transmitter_empty"}}}
    # 沉浸工程告示牌：换成 26.3 的方块模型（见 ie_sign_state）
    if (_ss := ie_sign_state(b["id"])) is not None:
        st = _ss
    files[f"blockstates/{NAME[b['id']]}.json"] = json.dumps(st, separators=(",", ":")).encode()
print("多方块（切好的零件数）：", {NAME[k]: v for k, v in PARTS_OF.items()})
# 穿墙接线器（FeedthroughModel）：两头 = 那种接线器朝中间的模型（默认状态）+ 贴着中间那面的一小片接线器贴图（cullface 朝中间）；
# 中间那格不出模型，引擎网格化时换成被穿过的方块（world::mesh::set_skin）
def _pick(st, props):
    def ok(when):
        if "OR" in when: return any(ok(w) for w in when["OR"])
        if "AND" in when: return all(ok(w) for w in when["AND"])
        return all(props.get(k) in str(v).split("|") for k, v in when.items())
    if "variants" in st:
        for k, v in st["variants"].items():
            kv = dict(x.split("=") for x in k.split(",") if x)
            if all(props.get(a) == b for a, b in kv.items()): return [v[0] if isinstance(v, list) else v]
        return []
    return [p["apply"][0] if isinstance(p["apply"], list) else p["apply"] for p in st["multipart"] if "when" not in p or ok(p["when"])]
_fparts = []
for _w, (_cn, _, _uv) in FEED_WIRES.items():
    _cst = json.loads(files[f"blockstates/{NAME['immersiveengineering:' + _cn]}.json"])
    _rot = js(jread("immersiveengineering", f"assets/immersiveengineering/blockstates/{_cn}.json"))["variants"]
    _t = texture(f"immersiveengineering:block/connector/{_cn}")
    _face = f"ie/block/feedthrough_face_{_w}"
    write_model(_face, {"parent": "block/block", "textures": {"t": _t, "particle": _t},
                        "elements": [{"from": [4, 0.016, 4], "to": [12, 0.016, 12], "faces": {"up": {"texture": "#t", "uv": _uv, "cullface": "down"}}}]})
    for _f in DIRS6:
        for _o in ("-1", "1"):
            _cf = _f if _o == "-1" else OPPD[_f]
            _props = {"facing": _cf, "io": "in", "channel": "white", "waterlogged": "false"}
            _r = {k: v for k, v in _rot[f"facing={_cf}"].items() if k in ("x", "y")}
            for _a in _pick(_cst, _props) + [dict(_r, model=_face)]:
                _fparts.append({"when": {"facing": _f, "offset": _o, "wire": _w}, "apply": _a})
print("穿墙接线器模型块：", {w: sum(1 for x in _fparts if x["when"]["wire"] == w) for w in FEED_WIRES})
files[f"blockstates/{NAME[FEED]}.json"] = json.dumps({"multipart": _fparts}, separators=(",", ":")).encode()
# 货架上的箱子：24 个位置 × 19 种贴图
for k in range(24):
    for vn, tx in SHELF_CRATES:
        dyn_model("immersiveengineering:block/metal_multiblock/shelf_split", f"ie/dyn/shelf_crate{k}_{vn}", lambda g, k=k: g == f"crate_{k}", {"mtl_crate": tx})
# 斗轮（BucketWheelRenderer + BucketWheelCallbacks）：轮子一个，8 个斗里的东西各一个（贴图运行时换成那个方块的粒子贴图）
BW = mod_json("immersiveengineering:dynamic/bucket_wheel")
for name, keep in [("ie/dyn/bucket_wheel", lambda g: g == "bucketWheel")] + [(f"ie/dyn/bucket_wheel_dig{i}", lambda g, i=i: g == f"dig{i}") for i in range(8)]:
    qs, tex = obj_model(BW, keep)
    write_model(name, {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
    DYN_MODELS.append(name)
# 钟罩的土（ClocheCallbacks.getTextureReplacement：farmland 材质；没放土就是原贴图）
_cj = mod_json("immersiveengineering:block/metal_device/cloche_split")
_cq, _ct = inner_quads(_cj["inner_model"])
write_model("ie/dyn/cloche_soil", {"parent": "block/block", "textures": _ct | {"particle": _ct.get("mtl_farmland", "block/iron_block")}, "quads": quads_json([q for q in _cq if q[2] == "#mtl_farmland"])})
DYN_MODELS.append("ie/dyn/cloche_soil")
# 气球的四块（BalloonCallbacks.getRenderColor：style 0 按 balloon0_ / balloon1_，style 1 按 _0 / _1）
for g in ("balloon0_0", "balloon0_1", "balloon1_0", "balloon1_1"):
    qs, tex = obj_model(mod_json("immersiveengineering:block/balloon"), lambda x, g=g: x == g)
    write_model(f"ie/dyn/{g}", {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
    DYN_MODELS.append(f"ie/dyn/{g}")
# 岩芯钻的钻头（SampleDrillRenderer：DynamicModel sample_drill）
qs, tex = obj_model(mod_json("immersiveengineering:dynamic/sample_drill"))
write_model("ie/dyn/sample_drill", {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
DYN_MODELS.append("ie/dyn/sample_drill")
# 风车（WindmillRenderer：base + sail_1..sails 组）、水车（WatermillRenderer：整个）
WM = mod_json("immersiveengineering:dynamic/windmill")
for name, keep in [("ie/dyn/windmill", lambda g: g == "base")] + [(f"ie/dyn/windmill_sail{i}", lambda g, i=i: g == f"sail_{i}") for i in range(1, 9)]:
    qs, tex = obj_model(WM, keep)
    write_model(name, {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
    DYN_MODELS.append(name)
qs, tex = obj_model(mod_json("immersiveengineering:dynamic/watermill"))
write_model("ie/dyn/watermill", {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
DYN_MODELS.append("ie/dyn/watermill")
# 机器的动的部分（各 *Renderer 的 DynamicModel）：整个一块的，和按组显示的（IEProperties.VisibilityList）
for dn in ["crusher_barrel_left", "crusher_barrel_right", "sawmill_blade", "diesel_gen_fan", "metal_press_piston", "mixer_agitator", "squeezer_piston", "blastfurnace_preheater_fan"]:
    qs, tex = obj_model(mod_json(f"immersiveengineering:dynamic/{dn}"))
    write_model(f"ie/dyn/{dn}", {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
    DYN_MODELS.append(f"ie/dyn/{dn}")
for dn, groups in [("arc_furnace_electrodes", ["electrode1", "electrode2", "electrode3", "active"]), ("auto_workbench_animated", ["blueprint", "lift", "drill", "press", "pressLift"]),
                   ("bottling_machine_dynamic", ["lift"])]:
    for g in groups:
        qs, tex = obj_model(mod_json(f"immersiveengineering:dynamic/{dn}"), lambda x, g=g: x == g)
        write_model(f"ie/dyn/{dn}_{g}", {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
        DYN_MODELS.append(f"ie/dyn/{dn}_{g}")
# 沉浸原油：钻井架的钻头和管子（MultiblockDerrickRenderer）、勘测器的炮管（BlockSeismicSurveyBarrelRenderer）
for ref, name in [("immersivepetroleum:multiblock/dyn/derrick_drill", "ip/dyn/derrick_drill"), ("immersivepetroleum:multiblock/dyn/derrick_pipe_segment", "ip/dyn/derrick_pipe_segment"),
                  ("immersivepetroleum:multiblock/dyn/derrick_pipe_top", "ip/dyn/derrick_pipe_top"), ("immersivepetroleum:block/dyn/seismic_survey_tool_barrel", "ip/dyn/seismic_barrel")]:
    qs, tex = obj_model(mod_json(ref))
    write_model(name, {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
    DYN_MODELS.append(name)
# 传送带（ModelConveyor + *ConveyorRender）用到的贴图：一张一个面，顺序同 client/src/conveyor.rs TEX
CONVEYOR_TEX = ["conveyor/conveyor", "conveyor/off", "conveyor/dropper", "conveyor/dropper_off", "conveyor/split", "conveyor/split_off", "conveyor/vertical", "conveyor/vertical_off",
                "conveyor/casing_top", "conveyor/casing_side", "conveyor/casing_walls", "conveyor/casing_full", "conveyor/colour", "conveyor/split_wall",
                "metal/storage_steel", "wooden_device/turntable_bottom", "stripcurtain", "multiblocks/assembler"]
write_model("ie/dyn/conveyor_tex", {"parent": "block/block", "textures": {f"t{i}": texture(f"immersiveengineering:block/{n}") for i, n in enumerate(CONVEYOR_TEX)} | {"particle": texture("immersiveengineering:block/conveyor/off")},
                                    "elements": [{"from": [0, 0, 0], "to": [16, 16, 0], "faces": {"north": {"texture": f"#t{i}"}}} for i in range(len(CONVEYOR_TEX))]})
DYN_MODELS.append("ie/dyn/conveyor_tex")
# 液体管道：每个 OBJ 组一个模型（客户端 PipeCallbacks 照连接挑组、转）
write_model("ie/block/fluid_pipe_empty", {"parent": "block/block", "textures": {"particle": texture("immersiveengineering:block/metal_device/fluid_pipe")}, "elements": []})
for g in PIPE_GROUPS:
    j = mod_json("immersiveengineering:block/metal_device/fluid_pipe")
    qs, tex = obj_model(j, lambda x, g=g: x == g)
    write_model(f"ie/dyn/pipe_{g}", {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
    DYN_MODELS.append(f"ie/dyn/pipe_{g}")
# 探照灯（FloodlightCallbacks）：灯头按方块实体的 rotX / rotY 转，客户端现拼；每个组按亮 / 灭两张贴图各一个模型
write_model("ie/block/floodlight_empty", {"parent": "block/block", "textures": {"particle": texture("immersiveengineering:block/metal_device/floodlight")}, "elements": []})
for on in ("off", "on"):
    for g in ("base", "axis", "light", "off", "glass"):
        j = mod_json(f"immersiveengineering:block/metal_device/floodlight_{on}")
        qs, tex = obj_model(j, lambda x, g=g: x == g)
        write_model(f"ie/dyn/floodlight_{g}_{on}", {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
        DYN_MODELS.append(f"ie/dyn/floodlight_{g}_{on}")
# 通用机械传输管（TransmitterBakedModel）：每个方块按 OBJ 组各一个模型（<面><连接方式>）；
# 没连的那面（<面>NONE）另有换成侧面贴图的两份（TransmitterModelConfiguration.IconStatus：NO_ROTATION = _s，ROTATE_270 = _r，绕 -法线转 270°）
write_model("mek/block/transmitter_empty", {"parent": "block/block", "textures": {"particle": texture("mekanism:block/models/multipart/basic_universal_cable")}, "elements": []})
_TX_NORMAL = {"down": (0, -1, 0), "up": (0, 1, 0), "north": (0, 0, -1), "south": (0, 0, 1), "west": (-1, 0, 0), "east": (1, 0, 0)}
def _rot_about(qs, axis, deg):
    c, s_ = math.cos(math.radians(deg)), math.sin(math.radians(deg))
    kx, ky, kz = axis
    def r(p):
        x, y, z = p[0] - 8, p[1] - 8, p[2] - 8
        d = kx * x + ky * y + kz * z
        cx, cy, cz = ky * z - kz * y, kz * x - kx * z, kx * y - ky * x
        return [round(v, 5) for v in (x * c + cx * s_ + kx * d * (1 - c) + 8, y * c + cy * s_ + ky * d * (1 - c) + 8, z * c + cz * s_ + kz * d * (1 - c) + 8)]
    return [([r(p) for p in q[0]], q[1], q[2]) for q in qs]
for _tid in sorted(TRANSMITTERS & set(NAME)):
    _ns, _p = _tid.split(":")
    _leaf_ref = next(iter(js(jread(_ns, f"assets/{_ns}/blockstates/{_p}.json"))["variants"].values()))["model"]
    _leaf = mod_json(_leaf_ref)
    _parent = mod_json(_leaf["parent"])
    _raw = dict(_parent.get("textures", {})) | dict(_leaf.get("textures", {}))
    def _res(v, seen=()):
        return _res(_raw[v[1:]], seen + (v,)) if isinstance(v, str) and v.startswith("#") and v[1:] in _raw and v not in seen else v
    _tex = {k: texture(_res(v)) for k, v in _raw.items() if not _res(v).startswith("#")}
    _j = dict(_parent, textures={})
    for _side in _TX_NORMAL:
        for _conn in ("NORMAL", "PUSH", "PULL", "NONE"):
            _g = _side + _conn
            _qs, _ = obj_model(_j, lambda x, g=_g: x == g)
            _variants = [("", _qs)]
            if _conn == "NONE":
                _sq = [(q[0], q[1], "#side") for q in _qs]
                _variants += [("_s", _sq), ("_r", _rot_about(_sq, tuple(-v for v in _TX_NORMAL[_side]), 270))]
            # 物流管道染色后多一层玻璃（transmitter_glass_large.mtl：#side → #side_glass，#center_x → #center_glass_x，按颜色染）
            if "side_glass" in _tex:
                _variants += [(_suf + "_glass", [(q[0], q[1], "#side_glass" if q[2] == "#side" else q[2].replace("#center_", "#center_glass_")) for q in _q]) for _suf, _q in list(_variants)]
            for _suf, _q in _variants:
                _name = f"mek/dyn/{NAME[_tid]}_{_g}{_suf}"
                write_model(_name, {"parent": "block/block", "textures": _tex | {"particle": _tex.get("center_down", "block/iron_block")}, "quads": quads_json(_q)})
                DYN_MODELS.append(_name)
# 能量立方各面（EnergyCubeBakedModel）：灯（亮的 = uv 往左移 1/8 张、全亮）、接口（亮的时候 ports_led 那几面全亮，filtered_fullbright）
_bj = mod_json("mekanism:block/energy_cube/base")
_btex = {k: texture(v) for k, v in _bj.get("textures", {}).items()}
for _rel in ("front", "left", "right", "back", "top", "bottom"):
    _leds = _bj[f"{_rel}LEDs"]
    _lit = json.loads(json.dumps(_leds))
    for _e in _lit:
        for _fc in _e["faces"].values():
            _u = _fc["uv"]; _fc["uv"] = [_u[0] - 2, _u[1], _u[2] - 2, _u[3]]
    _port = json.loads(json.dumps(_bj[f"{_rel}Port"]))
    _port_led = json.loads(json.dumps(_port))
    for _e in _port: _e["faces"] = {k: v for k, v in _e["faces"].items() if v.get("texture") != "#3"}
    for _e in _port_led: _e["faces"] = {k: v for k, v in _e["faces"].items() if v.get("texture") == "#3"}
    for _suf, _els in (("LEDs", _leds), ("LEDs_lit", _lit), ("Port", [e for e in _port if e["faces"]]), ("PortLED", [e for e in _port_led if e["faces"]])):
        write_model(f"mek/dyn/cube_{_rel}{_suf}", {"parent": "block/block", "textures": _btex, "elements": _els})
        DYN_MODELS.append(f"mek/dyn/cube_{_rel}{_suf}")
# 能量立方的核心（ModelEnergyCore：16³ 的方块，贴图 32×32 四格一样，每面一格）
files["textures/mek/render/energy_core.png"] = jread("mekanism", "assets/mekanism/render/energy_core.png")
write_model("mek/dyn/energy_core", {"parent": "block/block", "textures": {"core": "mek/render/energy_core", "particle": "mek/render/energy_core"},
                                     "elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "shade": False, "faces": {d: {"uv": [0, 0, 8, 8], "texture": "#core"} for d in ("north", "south", "east", "west", "up", "down")}}]})
DYN_MODELS.append("mek/dyn/energy_core")
# 已编码的配方（ItemCraftingFormula 的 encoded 覆盖模型；invalid 咱们不会出现）
# （配方式装配机删了，已编码配方的覆盖模型不要了）
# 红石传送带的面板（RedstoneConveyorRender：dynamic/conveyor_redstone_panel 的 panel、lamp 组，按朝向 +180 转）
for name, keep in [("ie/dyn/conveyor_panel", lambda g: g == "panel"), ("ie/dyn/conveyor_lamp", lambda g: g == "lamp")]:
    j = mod_json("immersiveengineering:dynamic/conveyor_redstone_panel")
    qs, tex = obj_model(j, keep)
    write_model(name, {"parent": "block/block", "textures": tex | {"particle": tex.get("particle", "block/iron_block")}, "quads": quads_json(qs)})
    DYN_MODELS.append(name)
no_item_model = []
for i in items:
    ns, p = i["id"].split(":")
    raw = jread(ns, f"assets/{ns}/models/item/{p}.json")
    if raw is None:
        # 1.21.4 以后的写法（items/<名字>.json）或者没有：试方块模型
        if i.get("block") and jread(ns, f"assets/{ns}/models/block/{p}.json"):
            files[f"items/{NAME[i['id']]}.json"] = json.dumps({"model": {"type": "model", "model": model(f"{ns}:block/{p}")}}).encode(); continue
        no_item_model.append(i["id"]); continue
    j = js(raw)
    ref = f"{ns}:item/{p}"
    if j.get("parent", "").endswith("builtin/entity"):
        # 物品渲染器画的：先用方块默认状态的模型（显示角度照物品的）
        bst = jread(ns, f"assets/{ns}/blockstates/{p}.json") if i.get("block") else None
        if bst is None: no_item_model.append(i["id"]); continue
        st = js(bst); v = st.get("variants") or {}
        first = next(iter(v.values()), None) if v else (st.get("multipart") or [{}])[0].get("apply")
        if isinstance(first, list): first = first[0]
        if not first: no_item_model.append(i["id"]); continue
        mn = f"{SHORT[ns]}/item/{p}__block"
        write_model(mn, {"parent": model(first["model"]), "display": j.get("display", {})})
        if i["id"] == "mekanismgenerators:wind_generator":
            # ModelWindGenerator 是 Java 写的盒子模型，做发电机时照抄；先画一根杆子
            write_model(mn, {"parent": "block/block", "display": j.get("display", {}), "textures": {"t": "block/iron_block", "particle": "block/iron_block"},
                             "elements": [{"from": [6, 0, 6], "to": [10, 16, 10], "faces": {d: {"texture": "#t"} for d in ("down", "up", "north", "south", "west", "east")}}]})
        files[f"items/{NAME[i['id']]}.json"] = json.dumps({"model": {"type": "model", "model": mn}}).encode()
        continue
    if not any(k in j for k in ("parent", "elements", "textures", "loader")) and j.get("overrides"):
        ok = [o for o in j["overrides"] if all(v <= 0 for v in o["predicate"].values())]
        ref = (ok or j["overrides"])[-1 if ok else 0]["model"]
    files[f"items/{NAME[i['id']]}.json"] = json.dumps({"model": {"type": "model", "model": model(ref)}}).encode()
for bid in GROUP_RULES:
    files[f"items/{NAME[bid]}.json"] = json.dumps({"model": {"type": "model", "model": group_item(bid)}}).encode()
for bid in CHUTES:
    # ChuteCallbacks.getDefaultKey：只有 base
    ns, p = bid.split(":")
    ref = next(iter(js(jread(ns, f"assets/{ns}/blockstates/{p}.json"))["variants"].values()))["model"]
    mn = group_model(ref, f"{SHORT[ns]}/item/{p}__default", [(lambda g: g == "base", None)])
    files[f"models/{mn}.json"] = json.dumps(json.loads(files[f"models/{mn}.json"]) | {"display": js(jread(ns, f"assets/{ns}/models/item/{p}.json")).get("display", {})}).encode()
    files[f"items/{NAME[bid]}.json"] = json.dumps({"model": {"type": "model", "model": mn}}).encode()
# 条帘物品：tintindex 1 = 颜色（IEItemColorHandler → COLOR），烘成记号色，画的时候换
_sc = json.loads(files["items/strip_curtain.json"])
_sc["model"]["tints"] = [{"type": "constant", "value": -1}, {"type": "constant", "value": 0x01FE01}]
files["items/strip_curtain.json"] = json.dumps(_sc).encode()
# 流体桶：tints[1] = 流体颜色（DynamicFluidContainerModel 的流体层按 getTintColor 染）
for _k in [k for k in files if k.startswith("items/")]:
    _d = json.loads(files[_k])
    if _d["model"].get("type") == "model" and _d["model"].get("model") in BUCKET_TINT:
        _d["model"]["tints"] = [{"type": "constant", "value": -1}, {"type": "constant", "value": BUCKET_TINT[_d["model"]["model"]]}]
        files[_k] = json.dumps(_d).encode()
print("没有物品模型：", no_item_model)
# 界面、粒子、实体、盔甲、说明书贴图（做机器、界面时用）
for ns, z in JARS.items():
    for n in z.namelist():
        m = re.match(rf"assets/{ns}/textures/((gui|particle|entity|models|mob_effect|item|misc|sprites|block/fluid|liquid|icon|infuse_type|pigment|slurry|multiblock/overlay)/.*\.png(\.mcmeta)?)$", n)
        if m: files.setdefault(f"textures/{SHORT[ns]}/{m[1]}", z.read(n))
        # 通用机械的界面、渲染贴图不在 textures/ 下（MekanismUtils.ResourceType.GUI / RENDER）
        m = re.match(rf"assets/{ns}/((gui|render)/.*\.png(\.mcmeta)?)$", n)
        if m and ns.startswith("mekanism"): files.setdefault(f"textures/{SHORT[ns]}/{m[1]}", z.read(n))
# 声音
snd = {}
for ns, z in JARS.items():
    p = f"assets/{ns}/sounds.json"
    if p not in NAMESETS[ns]: continue
    for k, v in js(z.read(p)).items():
        out = []
        for x in v["sounds"]:
            name = x if isinstance(x, str) else x["name"]
            sns, sp = name.split(":", 1) if ":" in name else ("minecraft", name)
            if sns == "minecraft": out.append(sp); continue
            if sns not in SHORT: continue
            o = f"{SHORT[sns]}/{sp}"
            b = jread(sns, f"assets/{sns}/sounds/{sp}.ogg")
            if b is None: missing.add("sound " + name); continue
            files[f"sounds/{o}.ogg"] = b
            out.append(o if isinstance(x, str) else dict(x, name=o))
        snd[f"{SHORT[ns]}.{k}"] = {"sounds": out}
files["tech_sounds.json"] = json.dumps(snd).encode()
files["tech_lang.json"] = json.dumps({k: v for k, v in lang.items() if not k.startswith("item.")}, ensure_ascii=False, separators=(",", ":")).encode()
print("找不到的资源：", sorted(missing)[:30], len(missing))
print("还没支持的模型加载器：", unsupported)
o = bytearray(struct.pack("<H", len(files)))
for k, v in files.items(): o += struct.pack("<H", len(k.encode())) + k.encode() + struct.pack("<I", len(v)) + v
open(ENG + "/assets/data/tech.bin", "wb").write(o)
print("外观文件", len(files), "字节", len(o))
open(ENG + "/world/data/tech_models.txt", "w", encoding="utf8").write("".join(m + "\n" for m in DYN_MODELS))
open(ENG + "/world/data/tech_split.txt", "w", encoding="utf8").write("".join(f"{n} " + " ".join(f"{a},{b},{c}" for a, b, c in ps) + "\n" for n, ps in SPLIT.items()))

# ---------------- 标签 ----------------
def tag_sources(kind):
    raw = {}
    def add(z):
        for n in z.namelist():
            m = re.match(rf"data/([a-z0-9_]+)/tags/{kind}/(.+)\.json$", n)
            if not m: continue
            t = m[2] if m[1] == "minecraft" else f"{m[1]}:{m[2]}"
            j = js(z.read(n))
            vals = [x if isinstance(x, str) else x["id"] for x in j["values"]]
            if j.get("replace"): raw[t] = vals
            else: raw.setdefault(t, []).extend(vals)
    add(VJAR); add(NEO)
    for z in JARS.values(): add(z)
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
new_items = {NAME[i["id"]] for i in items}
all_items = have_items | new_items
itags = resolve(tag_sources("item"), all_items)
btags_all = resolve(tag_sources("block"), have_blocks | {NAME[b["id"]] for b in blocks})

# ---------------- 多方块（工程师锤成形） ----------------
# 结构模板 = 原版结构 NBT（data/<ns>/structure/multiblocks/*.nbt）；参数照各 *Multiblock.java 的构造（主方块、触发方块、大小），
# 顺序照 IEMultiblocks.init / IPContent 的注册顺序（锤子按这个顺序试）。石头类（StoneMultiblock）不能镜像。
def nbt_read(b):
    f = io.BytesIO(gzip.decompress(b))
    def rd(fmt): return struct.unpack(">" + fmt, f.read(struct.calcsize(">" + fmt)))[0]
    def rs(): n = rd("H"); return f.read(n).decode("utf8")
    def pl(tag):
        if tag == 1: return rd("b")
        if tag == 2: return rd("h")
        if tag == 3: return rd("i")
        if tag == 4: return rd("q")
        if tag == 5: return rd("f")
        if tag == 6: return rd("d")
        if tag == 7: n = rd("i"); return f.read(n)
        if tag == 8: return rs()
        if tag == 9: t2 = rd("b"); n = rd("i"); return [pl(t2) for _ in range(n)]
        if tag == 10:
            o = {}
            while True:
                t2 = rd("b")
                if t2 == 0: return o
                k = rs(); o[k] = pl(t2)
        if tag == 11: n = rd("i"); return [rd("i") for _ in range(n)]
        if tag == 12: n = rd("i"); return [rd("q") for _ in range(n)]
        raise ValueError(tag)
    t0 = rd("b"); rs(); return pl(t0)
MB = [  # (命名空间, 方块, 模板, 主方块, 触发, 大小, 能镜像, 铁板可换别的板)
    ("immersiveengineering", "crusher", "crusher", (2, 1, 1), (2, 1, 2), (5, 3, 3), True, False),
    ("immersiveengineering", "sawmill", "sawmill", (2, 1, 1), (2, 0, 2), (5, 3, 3), True, False),
    ("immersiveengineering", "alloy_smelter", "alloy_smelter", (0, 0, 1), (1, 1, 1), (2, 2, 2), False, False),
    ("immersiveengineering", "arc_furnace", "arcfurnace", (2, 1, 2), (2, 0, 4), (5, 5, 5), True, False),
    ("immersiveengineering", "assembler", "assembler", (1, 1, 1), (1, 1, 2), (3, 3, 3), True, False),
    ("immersiveengineering", "auto_workbench", "auto_workbench", (1, 1, 1), (1, 1, 2), (3, 2, 3), True, False),
    ("immersiveengineering", "blast_furnace", "blast_furnace", (1, 1, 1), (1, 1, 2), (3, 3, 3), False, False),
    ("immersiveengineering", "advanced_blast_furnace", "improved_blast_furnace", (1, 1, 1), (1, 1, 2), (3, 4, 3), False, False),
    ("immersiveengineering", "bottling_machine", "bottling_machine", (1, 1, 0), (1, 1, 1), (3, 3, 2), True, False),
    ("immersiveengineering", "bucket_wheel", "bucket_wheel", (3, 3, 0), (3, 3, 0), (7, 7, 1), True, False),
    ("immersiveengineering", "coke_oven", "coke_oven", (1, 1, 1), (1, 1, 2), (3, 3, 3), False, False),
    ("immersiveengineering", "diesel_generator", "diesel_generator", (1, 1, 2), (1, 1, 4), (3, 3, 5), True, False),
    ("immersiveengineering", "excavator", "excavator", (1, 1, 5), (1, 1, 5), (3, 3, 6), True, False),
    ("immersiveengineering", "fermenter", "fermenter", (1, 1, 1), (1, 1, 1), (3, 3, 3), True, False),
    ("immersiveengineering", "lightning_rod", "lightning_rod", (1, 1, 1), (1, 1, 2), (3, 3, 3), True, False),
    ("immersiveengineering", "metal_press", "metal_press", (1, 1, 0), (1, 1, 0), (3, 3, 1), True, False),
    ("immersiveengineering", "mixer", "mixer", (1, 1, 1), (1, 1, 1), (3, 3, 3), True, False),
    ("immersiveengineering", "refinery", "refinery", (2, 1, 2), (2, 1, 2), (5, 3, 3), True, False),
    ("immersiveengineering", "tank", "sheetmetal_tank", (1, 0, 1), (1, 1, 2), (3, 5, 3), True, True),
    ("immersiveengineering", "silo", "silo", (1, 0, 1), (1, 1, 2), (3, 7, 3), True, True),
    ("immersiveengineering", "shelf", "shelf", (0, 0, 0), (1, 1, 1), (4, 4, 2), True, False),
    ("immersiveengineering", "squeezer", "squeezer", (1, 1, 1), (1, 1, 1), (3, 3, 3), True, False),
    ("immersiveengineering", "radio_tower", "radio_tower", (2, 8, 2), (2, 1, 5), (5, 19, 6), True, False),
    ("immersiveengineering", "chunk_loader", "chunk_loader", (1, 2, 1), (1, 1, 2), (3, 5, 3), True, False),
    ("immersivepetroleum", "distillation_tower", "distillationtower", (2, 0, 2), (0, 1, 3), (4, 16, 4), True, False),
    ("immersivepetroleum", "pumpjack", "pumpjack", (1, 0, 0), (1, 1, 4), (3, 4, 6), True, False),
    ("immersivepetroleum", "coker_unit", "cokerunit", (4, 0, 2), (4, 1, 4), (9, 23, 5), True, False),
    ("immersivepetroleum", "hydrotreater", "hydrotreater", (1, 0, 2), (1, 1, 3), (3, 3, 4), True, False),
    ("immersivepetroleum", "derrick", "derrick", (2, 0, 2), (2, 0, 4), (5, 8, 5), True, False),
    ("immersivepetroleum", "oiltank", "oiltank", (2, 0, 3), (2, 1, 5), (5, 4, 6), True, False),
]
METALS = ["copper", "aluminum", "lead", "silver", "nickel", "uranium", "constantan", "electrum", "steel", "iron", "gold"]
GENERIC = [f"c:storage_blocks/{m}" for m in METALS] + [f"c:sheetmetals/{m}" for m in METALS] + [
    "immersiveengineering:scaffoldings/aluminum", "immersiveengineering:scaffoldings/steel", "immersiveengineering:treated_wood_slab",
    "immersiveengineering:treated_wood", "c:fences/steel", "c:fences/aluminum"]
mb_out = {"generic": [btags_all.get(g, []) for g in GENERIC], "sheetmetals": btags_all.get("c:sheetmetals", []),
          "iron_sheetmetal": btags_all.get("c:sheetmetals/iron", []), "list": []}
assert all(mb_out["generic"]) and mb_out["sheetmetals"], [g for g, v in zip(GENERIC, mb_out["generic"]) if not v]
for ns, bn, tmpl, master, trig, size, mirror_ok, sheet in MB:
    nb = nbt_read(JARS[ns].read(f"data/{ns}/structure/multiblocks/{tmpl}.nbt"))
    assert tuple(nb["size"]) == size, (tmpl, nb["size"])
    pal = nb.get("palette") or nb["palettes"][0]
    states = []
    for e in pal:
        n = our(e["Name"])
        assert n, e
        pr = e.get("Properties", {})
        states.append(n + ("[" + ",".join(f"{k}={v}" for k, v in sorted(pr.items())) + "]" if pr else ""))
    bl = [[*b["pos"], states[b["state"]]] for b in nb["blocks"] if states[b["state"]] != "air"]
    assert any(tuple(b[:3]) == trig for b in bl), tmpl
    block = NAME[f"{ns}:{bn}"]
    mb_out["list"].append({"block": block, "size": size, "master": master, "trigger": trig, "mirror": mirror_ok, "sheet": sheet, "blocks": bl})
json.dump(mb_out, open(ENG + "/sim/data/tech_multiblocks.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
print("多方块：", len(mb_out["list"]), "个，用到的方块：", sorted({b[3].split("[")[0] for m in mb_out["list"] for b in m["blocks"]}))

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
        if re.search(r"\$\d+$", short): continue
        short = short.split("$")[-1]
        if c.startswith("net.minecraft."): short = {"BushBlock": "VegetationBlock", "FarmBlock": "FarmlandBlock"}.get(short, short)
        own = next((CLS[n] for n, pre in (("immersiveengineering", "blusunrize."), ("immersivepetroleum", "flaxbeard."), ("mekanismgenerators", "mekanism.generators."), ("mekanism", "mekanism."), ("computercraft", "dan200.")) if c.startswith(pre)), CLS.get(ns, "Md"))
        out.append(short if c.startswith("net.minecraft.") else own + short)
    return ">".join(out)
out = bytearray()
def w(f, *a): out.extend(struct.pack("<" + f, *a))
def s(t): t = t.encode(); w("H", len(t)); out.extend(t)
tabs = [t for t in facts["tabs"] if t["id"].split(":")[0] in SHORT]
tabs.sort(key=lambda t: list(SHORT).index(t["id"].split(":")[0]))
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
SOUND_FIX = {"air": "stone", "?": "iron_block", "lodestone": "stone", "chain": "iron_bars", "netherite_block": "iron_block", "nether_bricks": "bricks", "powered_rail": "rail", "metal": "iron_block"}
total = 0
w("H", len(blocks))
for b in blocks:
    ns = b["id"].split(":")[0]; n = NAME[b["id"]]
    s(n); z, e = name_of(b["id"]); s(z or e); s(e)
    s(cls_chain(b["classes"], ns))
    like = b["sound"].replace("minecraft:", ""); like = SOUND_FIX.get(like, like)
    if like not in have_blocks: print("声音没有对应方块：", b["id"], like); like = "iron_block"
    s(like)
    vals = []
    props = list(b["properties"])
    np_ = PARTS_OF.get(b["id"])
    extra = EXTRA_PROPS.get(b["id"], [])
    w("B", len(props) + (1 if np_ else 0) + len(extra))
    for p in props:
        d = b["default"][p["name"]]; v = [d] + [x for x in p["values"] if x != d]
        vals.append((p["name"], v)); s(p["name"]); w("B", len(v))
        for x in v: s(x)
    for name, v in extra:
        vals.append((name, v)); s(name)
        if len(v) < 256: w("B", len(v))
        else: w("BH", 0, len(v))
        for x in v: s(x)
    if np_:
        v = [str(i) for i in range(np_)]
        vals.append(("part", v)); s("part")
        if len(v) < 256: w("B", len(v))
        else: w("BH", 0, len(v))
        for x in v: s(x)
    w("fB3f", b["destroy_time"], b["requires_tool"], b["friction"], b["speed_factor"], b["jump_factor"])
    own = sorted(t for t, l in btags_all.items() if n in l)
    w("H", len(own)); [s(t) for t in own]
    ent = b["block_entity"] != ""
    w("B", 3 if ent and b["push_reaction"] == "NORMAL" else PUSH[b["push_reaction"]]); s(b["instrument"]); w("f", b["explosion_resistance"])
    # 着火（getFireSpreadSpeed / getFlammability 覆写的）：锯末 60/60、火药桶 0/100
    w("BBB", 1 if b["offset"] else 0, *{"immersiveengineering:sawdust": (60, 60), "immersiveengineering:gunpowder_barrel": (0, 100)}.get(b["id"], (0, 0)))
    byprops = {tuple(sorted(x["props"].items())): x for x in b["states"]}
    def each(i, cur):
        if i == len(vals): yield dict(cur); return
        for v in vals[i][1]: yield from each(i + 1, cur + [(vals[i][0], v)])
    for st in each(0, []):
        full_st = dict(st)
        st.pop("part", None)
        for name, _ in extra: st.pop(name, None)
        x = byprops[tuple(sorted(st.items()))]; total += 1
        col, outl = clip(x["collision"]), x["outline"]
        if b["id"] in CHUTES: col = chute_boxes(full_st)
        if b["id"] == PIPE: col = outl = pipe_boxes(full_st)
        if b["id"] in POSTS: col = outl = post_boxes(full_st)
        if b["id"] == RAZOR: col, outl = razor_boxes(full_st), [[0, 0, 0, 1, 1, 1]]
        if b["id"] in SLOPES: col = outl = slope_boxes(full_st)
        if (bb := be_bounds(b["id"], full_st)) is not None: col = outl = bb
        sup = col
        # DieselGeneratorShapes.redstoneSupported：红石口那格（2,1,2）支撑形状多一片侧板
        if b["id"] == "immersiveengineering:diesel_generator" and (mp := mb_pos(b["id"], full_st)) and mp[0] == (2, 1, 2):
            sup = mb_bounds(b["id"], full_st, extra=[[0.9375, 0, 0, 1, 1, 1]])
        full = len(outl) == 1 and all(all(map(all, g)) for _, _, g in faces(outl))
        wet = st.get("waterlogged") == "true"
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
        if ent: fl |= F["ANALOG"]
        occ = [1 if x["occludes"] and all(map(all, g)) else 0 for _, _, g in faces(clip(outl))] if not solid else [1] * 6
        w("HHBBIB6BI", shape(col), shape(outl), x["light"], 15 if solid else 1 if wet or full else 0, fl, 1 if wet else 0, *occ, sturdy(sup))
w("H", len(shapes))
for sh in shapes:
    w("B", len(sh))
    for b6 in sh: w("6f", *b6)

# ---------------- 物品（按页签顺序）----------------
tab_of, order = {}, []
byid = {i["id"]: i for i in items}
for k, t in enumerate(tabs):
    for it in t["items"]:
        if it["id"] in byid and it["id"] not in tab_of: tab_of[it["id"]] = k; order.append(it["id"])
first_tab = {}
for k, t in enumerate(tabs): first_tab.setdefault(t["id"].split(":")[0], k)
order += [i for i in byid if i not in tab_of]
block_owner, plain = {}, []
our_blocks = {NAME[b["id"]] for b in blocks}
w("H", len(order))
for rid in order:
    i = byid[rid]; n = NAME[rid]; z, e = name_of(rid)
    c = i["components"] if isinstance(i["components"], dict) else {}
    blk = our(i["block"]) if i.get("block") else ""
    if blk and block_owner.setdefault(blk, n) != n: plain.append(n); blk = ""
    if blk and blk not in our_blocks: blk = ""
    s(n); s(z or e); s(e); s(blk)
    # 石墨电极原版耐久 96000（arcfurnace_electrodeDamage），装不下 u16：登记一半，电弧炉每 2 刻扣 1
    dmg = 48000 if rid == "immersiveengineering:graphite_electrode" else c.get("minecraft:max_damage", 0)
    w("BHB", c.get("minecraft:max_stack_size", 64), min(dmg, 65535), tab_of.get(rid, first_tab.get(rid.split(":")[0], 0)))
open(ENG + "/world/data/tech.bin", "wb").write(out)
print("页签", len(tabs), "方块", len(blocks), "状态", total, "外形", len(shapes), "物品", len(order), "字节", len(out))
print("和别的物品共用方块、只能当普通物品的：", plain)

# ---------------- 配方 ----------------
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
        n = our(v["item"])
        if n in all_items: return n
        miss_ing.setdefault(v["item"], who); return None
    if v.get("type") == "neoforge:compound": return ing(v["children"], who)
    if "items" in v: return ing(v["items"], who)
    if "basePredicate" in v: return ing(v["basePredicate"], who)
    miss_ing.setdefault(json.dumps(v)[:80], who); return None
def loaded(j):
    for c in j.get("neoforge:conditions", []):
        t = c.get("type", "")
        if t == "neoforge:mod_loaded" and c.get("modid") not in SHORT and c.get("modid") != "minecraft": return False
        if t == "neoforge:not" and c.get("value", {}).get("type") == "neoforge:mod_loaded" and c["value"].get("modid") in SHORT: return False
        if t == "neoforge:tag_empty": return not itags.get(c["tag"].replace("minecraft:", ""), [])
    return True
rules = {k: [] for k in ("shaped", "loose", "smelt", "blast")}
special = {}
for ns, z in JARS.items():
    for p in sorted(z.namelist()):
        if not re.match(rf"data/{ns}/recipe/.*\.json$", p): continue
        j = js(z.read(p)); t = j.get("type", "")
        if not loaded(j): continue
        res_ = j.get("result", {})
        rid = (res_.get("id") or res_.get("item")) if isinstance(res_, dict) else res_
        o = our(rid) if isinstance(rid, str) else None
        k = res_.get("count", 1) if isinstance(res_, dict) else 1
        book = [j.get("category", "misc"), j.get("group", "")]
        if t in ("minecraft:crafting_shaped", "mekanism:mek_data", "immersiveengineering:shaped_fluid", "immersiveengineering:turn_and_copy", "immersiveengineering:rgb", "immersiveengineering:no_container_shaped", "computercraft:impostor_shaped", "computercraft:transform_shaped"):
            if o not in all_items or "pattern" not in j: continue
            key = {a: ing(b, o) for a, b in j["key"].items()}
            if None in key.values(): continue
            pat = j["pattern"]; wide = max(map(len, pat))
            # 工程师蓝图：类别在 immersiveengineering:blueprint 组件里，写成 blueprint#类别
            bp = (res_.get("components") or {}).get("immersiveengineering:blueprint") if isinstance(res_, dict) else None
            rules["shaped"].append([wide, [key.get(c, "") for row in pat for c in row.ljust(wide)], o + ("#" + bp if bp else ""), k] + book)
        elif t in ("minecraft:crafting_shapeless", "immersiveengineering:shapeless_fluid", "immersiveengineering:damage_tool", "computercraft:impostor_shapeless", "computercraft:transform_shapeless"):
            if o not in all_items: continue
            l = [ing(x, o) for x in j["ingredients"]]
            if None not in l: rules["loose"].append([l, o, k] + book)
        elif t in ("minecraft:smelting", "minecraft:blasting"):
            a = ing(j["ingredient"], o)
            if a and o in all_items: rules["smelt" if t.endswith("smelting") else "blast"].append([a, o, j.get("cookingtime", 200)] + book)
        elif not t.startswith("minecraft:"):
            j["_id"] = p.split("/recipe/", 1)[1][:-5]
            special.setdefault(t, []).append(j)
# 通用机械只留终极一级、机器全删（2026-12-21）：低级的和合金机器没了，补工作台配方。
# 线缆/管道 = 基础那份 + 三种合金（原版 8 个基础 → 8 个高级 → 8 个精英 → 8 个终极，每步加一块合金，总料一样）；
# 物流管道的基础电路 = 锇锭 + 20 份红石（2 个红石粉）；合金 = 冶金灌注机的料（铜 + 1 红石、灌注合金 + 2 钻石、强化合金 + 4 黑曜石）。
# 储罐、能量立方：照终极那张，中间的低一级换成空 / 钢机壳。
special = {t: v for t, v in special.items() if not t.startswith("mekanism")}
_M = lambda n: NAME["mekanism:" + n]
_ALLOYS = [_M("alloy_infused"), _M("alloy_reinforced"), _M("alloy_atomic")]
rules["loose"] += [
    [["#c:ingots/steel", "#c:ingots/steel", "redstone"] + _ALLOYS, _M("ultimate_universal_cable"), 8, "misc", ""],
    [["#c:ingots/steel", "#c:ingots/steel", "bucket"] + _ALLOYS, _M("ultimate_mechanical_pipe"), 8, "misc", ""],
    [["#c:ingots/steel", "#c:ingots/steel", "#c:ingots/osmium", "redstone", "redstone"] + _ALLOYS, _M("ultimate_logistical_transporter"), 8, "misc", ""],
    [["#c:ingots/copper", "redstone"], _M("alloy_infused"), 1, "misc", ""],
    [[_M("alloy_infused"), "diamond", "diamond"], _M("alloy_reinforced"), 1, "misc", ""],
    [[_M("alloy_reinforced"), "obsidian", "obsidian", "obsidian", "obsidian"], _M("alloy_atomic"), 1, "misc", ""],
]
for _t in ("#c:ingots/steel", "#c:ingots/osmium", "#c:ingots/copper", "#c:ingots/iron", "#c:gems/diamond"): needt[_t[1:]] = itags[_t[1:]]
_A, _I = _M("alloy_atomic"), "#c:ingots/iron"
rules["shaped"] += [
    [3, [_A, _I, _A, _I, "", _I, _A, _I, _A], _M("ultimate_fluid_tank"), 1, "misc", ""],
    [3, [_A, _M("energy_tablet"), _A, "#c:gems/diamond", _M("steel_casing"), "#c:gems/diamond", _A, _M("energy_tablet"), _A], _M("ultimate_energy_cube"), 1, "misc", ""],
]
# 高炉配方：咱们的高炉照熔炉配方挑着烧，这里只补熔炉没有的
have_smelt = {x[0] for x in rules["smelt"]}
rules["smelt"] += [x for x in rules.pop("blast") if x[0] not in have_smelt]
print({k: len(v) for k, v in rules.items()}, "模组配方", sum(len(v) for v in special.values()), "种类", len(special))
print("缺原料（配方没要）：", sorted(miss_ing)[:40], len(miss_ing))

# ---------------- 掉落 ----------------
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
    if t == "table_bonus": return {"chance": c["chances"][0]}
    if t in ("random_chance", "random_chance_with_enchanted_bonus"): return {"chance": c.get("chance", c.get("unenchanted_chance", 1))}
    if t == "match_tool":
        it = c.get("predicate", {}).get("items")
        if isinstance(it, str): return ("#" + (it[11:] if it.startswith("#minecraft:") else it[1:])) if it.startswith("#") else our(it)
        if isinstance(it, list) and it: return {"any": [our(x) for x in it]}
        if c.get("predicate", {}).get("predicates", {}).get("minecraft:enchantments"): return False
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
        elif t == "apply_bonus" and f.get("formula", "").endswith("ore_drops"): continue  # 时运：咱们没有附魔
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
        n = our(e["name"])
        r = {"item": n if n in all_items else None}
        f = funcs(e) + extra
        if f: r["mod"] = f
    elif t == "dynamic" or "drop" in t or "multiblock" in t or "bc" in t:
        # 方块实体里的东西、多方块拆掉还原原料：sim 里各方块自己管
        r = {"dynamic": e.get("name", t)}
    else: return None
    if c is not True: r["if"] = c
    return r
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
loot = {}
for b in blocks:
    ns, p = b["id"].split(":"); n = NAME[b["id"]]
    pth = f"data/{ns}/loot_table/blocks/{p}.json"
    if pth not in NAMESETS[ns]: loot[n] = []; continue
    pools = pools_of(js(JARS[ns].read(pth)))
    loot[n] = 1 if pools == [{"e": [{"item": n}]}] else pools
used_tags = {x[1:] for x in re.findall(r'"#([^"|]+)', json.dumps(rules))} | {x for x in re.findall(r'"#([^"]+)"', json.dumps(loot))}
fuel = {}
for ns, z in JARS.items():
    p = f"data/neoforge/data_maps/item/furnace_fuels.json"
    if p not in NAMESETS[ns]: continue
    j = js(z.read(p))
    for k, v in j["values"].items():
        l = itags.get(k[1:] if not k.startswith("#minecraft:") else k[11:], []) if k[0] == "#" else [our(k)]
        for n in l:
            if n in new_items: fuel[n] = v["burn_time"]
rules["fuel"] = fuel
rules["remain"] = {NAME[i["id"]]: our(i["remainder"]) for i in items if i.get("remainder") and our(i["remainder"]) in all_items}
old_tags = set()
for f in ("rules", "mob_rules", "gun_rules", "furniture_rules", "backpack_rules", "warborn_rules", "food_rules"):
    old_tags |= set(json.load(open(f"{ENG}/sim/data/{f}.json", encoding="utf8")).get("tags", {}))

# 模组配方：物品 id 换成咱们的名字；标签留着（# 开头），用到的标签一起导出
def remap(v):
    if isinstance(v, dict):
        o = {}
        for k, x in v.items():
            if k in ("item", "id") and isinstance(x, str) and ":" in x:
                n = our(x); o[k] = n if n else "?" + x
            elif k == "tag" and isinstance(x, str):
                t = x[10:] if x.startswith("minecraft:") else x
                if itags.get(t): needt[t] = itags[t]
                o[k] = t
            else: o[k] = remap(x)
        return o
    if isinstance(v, list): return [remap(x) for x in v]
    return v

# ---------------- 电弧炉回收（ArcRecyclingCalculator，原版开服时现算；这里离线照算一遍） ----------------
def recycling():
    rev = {v: k for k, v in NAME.items()}
    def rid_of(n): return rev.get(n, "minecraft:" + n)
    PREF = ["immersiveengineering", "minecraft"]
    def preferred(names):
        # IEApi.getPreferredElementbyMod：preferredOres 里靠前的模组，再按 id 排
        if not names: return None
        return min(names, key=lambda n: (PREF.index(rid_of(n).split(":")[0]) if rid_of(n).split(":")[0] in PREF else len(PREF), rid_of(n)))
    tags_of = {}
    for t, l in itags.items():
        for n in l: tags_of.setdefault(n, []).append(t)
    for v in tags_of.values(): v.sort()
    def path(t): return t.split(":", 1)[1] if ":" in t else t
    PREFIX = {"ingots": (1, 1), "nuggets": (1, 9), "storage_blocks": (9, 1), "plates": (1, 1), "wires": (1, 2), "gears": (4, 1), "rods": (1, 2), "fences": (5, 3), "cut_blocks": (9, 4), "cut_stairs": (9, 4), "cut_slabs": (9, 8)}
    def match_prefix(n, keys):
        # TagUtils.getMatchingPrefixAndRemaining
        for t in tags_of.get(n, []):
            pth = path(t)
            for k in keys:
                if pth.startswith(k):
                    m = pth[len(k):].lstrip("/") if pth[len(k):].startswith("/") else pth[len(k):]
                    if m: return k, m
        return None
    def broken(n):
        # ApiUtils.breakStackIntoPreciseIngots
        ty = match_prefix(n, list(PREFIX))
        if not ty: return None
        a, b = PREFIX[ty[0]]
        return preferred(itags.get("c:ingots/" + ty[1], [])), a / b
    ignored = set(itags.get("immersiveengineering:recycling/ignored_components", []))
    def valid_out(n): return bool(n) and n not in ignored
    black = set(itags.get("immersiveengineering:recycling/blacklist", []))
    facts_cls = {NAME[i["id"]]: i.get("classes", []) for i in items if i["id"] in NAME}
    SIMPLE = ("DiggerItem", "ShearsItem", "SwordItem", "ArmorItem", "AnimalArmorItem", "BucketItem", "HammerItem", "WirecutterItem", "ScrewdriverItem", "DrillheadItem", "JerrycanItem")
    def simple(n):
        if n in facts_cls: return any(c.rsplit(".", 1)[-1] in SIMPLE for c in facts_cls[n])
        if rid_of(n).startswith("minecraft:"):
            # 原版的工具、武器、盔甲、马铠、桶（26.3 没有这些类了，按名字认）
            if n in ("shears", "bucket", "turtle_helmet", "wolf_armor") or n.endswith(("_horse_armor", "_sword", "_pickaxe", "_axe", "_shovel", "_hoe", "_helmet", "_chestplate", "_leggings", "_boots")): return True
            if n.endswith("_bucket") and n not in ("milk_bucket", "powder_snow_bucket"): return True
        return False
    allowed = set()
    def ie(*ps): return {NAME.get("immersiveengineering:" + p) for p in ps} - {None}
    allowed |= ie("gunpart_barrel", "gunpart_drum", "gunpart_hammer")
    allowed |= set(itags.get("c:plates", []))
    for t, l in itags.items():
        if path(t).startswith(("rods/", "wires/", "gears/", "scaffoldings/", "scaffolding_stairs/", "scaffolding_slabs/", "fences/", "cut_blocks/", "cut_stairs/", "cut_slabs/")): allowed |= set(l)
        if t.startswith("c:sheetmetals/") or t == "c:sheetmetal_slabs": allowed |= set(l)
    allowed |= ie("alu_wallmount", "steel_wallmount", "steel_slope", "alu_slope", "alu_post", "steel_post", "steel_trapdoor", "steel_door", "alu_catwalk", "alu_catwalk_stairs", "steel_catwalk", "steel_catwalk_stairs")
    allowed |= ie("razor_wire", "metal_barrel", "fluid_pipe", "pipe_valve", "fluid_placer", "connector_structural", "chute_iron", "chute_steel", "chute_aluminum", "chute_copper")
    allowed |= {"heavy_weighted_pressure_plate", "light_weighted_pressure_plate", "hopper", "iron_trapdoor", "iron_door", "iron_bars", "cauldron", "chain", "iron_chain", "minecart", "anvil", "chipped_anvil", "damaged_anvil", "lightning_rod"}
    allowed |= set(itags.get("immersiveengineering:recycling/whitelist", []))
    allowed -= black
    def is_allowed(n): return n not in black and (n in allowed or simple(n))
    def cands(v):
        if v is None: return []
        if isinstance(v, list): return [x for e in v for x in cands(e)]
        if isinstance(v, str): v = {"tag": v[1:]} if v.startswith("#") else {"item": v}
        if "tag" in v:
            t = v["tag"]; t = t[10:] if t.startswith("minecraft:") else t
            return list(itags.get(t, []))
        if "item" in v:
            n = our(v["item"]); return [n] if n in all_items else []
        if v.get("type") == "neoforge:compound": return cands(v["children"])
        if "items" in v: return cands(v["items"])
        if "basePredicate" in v: return cands(v["basePredicate"])
        return []
    CRAFT = ("minecraft:crafting_shaped", "minecraft:crafting_shapeless", "mekanism:mek_data", "immersiveengineering:shaped_fluid", "immersiveengineering:turn_and_copy", "immersiveengineering:rgb", "immersiveengineering:no_container_shaped", "immersiveengineering:shapeless_fluid", "immersiveengineering:damage_tool", "computercraft:impostor_shaped", "computercraft:transform_shaped", "computercraft:impostor_shapeless", "computercraft:transform_shapeless")
    recs = []
    for ns, z in [("minecraft", VJAR)] + list(JARS.items()):
        for p in sorted(z.namelist()):
            if not re.match(rf"data/{ns}/recipe/.*\.json$", p): continue
            j = js(z.read(p))
            if j.get("type") not in CRAFT or not loaded(j): continue
            r = j.get("result", {})
            rid = (r.get("id") or r.get("item")) if isinstance(r, dict) else r
            o = our(rid) if isinstance(rid, str) else None
            if o not in all_items or not is_allowed(o): continue
            k = r.get("count", 1) if isinstance(r, dict) else 1
            if "pattern" in j:
                ins = [j["key"][c] for row in j["pattern"] for c in row if c != " "]
            else:
                ins = j.get("ingredients", [])
            recs.append((o, k, ins))
    validated, nonvalid, invalid_count = [], [], 0
    for o, k, ins in recs:
        b = broken(o)
        if b and valid_out(b[0]) and b[1] > 0:
            validated.append({"stack": o, "out": {b[0]: b[1]}, "q": {}}); continue
        outs, miss, bad = {}, {}, False
        for v in ins:
            c = cands(v)
            if not c: bad = True; break
            st = preferred(c)
            b = broken(st)
            if b is None:
                if is_allowed(st) and valid_out(st): miss[st] = miss.get(st, 0) + 1
            elif b[0] and b[1] > 0 and valid_out(b[0]):
                outs[b[0]] = outs.get(b[0], 0) + b[1]
        if bad or not (outs or miss): continue
        calc = {"stack": o, "out": {x: v / k for x, v in outs.items()}, "q": {x: v / k for x, v in miss.items()}}
        if calc["out"] and not calc["q"]: validated.append(calc)
        else: nonvalid.append(calc); invalid_count += 1
    def ok(c): return bool(c["out"]) and not c["q"]
    def validate(c, v):
        if ok(c): return True
        if not ok(v): return False
        if v["stack"] in c["q"]:
            amt = c["q"].pop(v["stack"])
            for x, a in v["out"].items(): c["out"][x] = c["out"].get(x, 0) + a * amt
        return ok(c)
    t = 0
    while nonvalid and t < invalid_count * 10:
        t += 1
        new = []
        for v in validated:
            for c in nonvalid:
                if v["stack"] in c["q"] and validate(c, v) and c not in new: new.append(c)
        if not new: break
        nonvalid = [c for c in nonvalid if c not in new]
        validated += new
    done, res = set(), []
    for c in validated + nonvalid:
        if c["stack"] in done or not c["out"]: continue
        done.add(c["stack"])
        outs = []
        for x, a in c["out"].items():
            ty = match_prefix(x, ["ingots"])
            nug = preferred(itags.get("c:nuggets/" + ty[1], [])) if ty else None
            outs.append([x, a, nug])
        res.append({"input": c["stack"], "outputs": outs})
    return res
arc_rec = recycling()
print("电弧炉回收配方", len(arc_rec), [r["input"] for r in arc_rec[:12]])
out_r = {t: [remap(x) for x in v] for t, v in special.items()}
out_r["immersiveengineering:arc_recycling"] = arc_rec
json.dump(out_r, open(ENG + "/sim/data/tech_recipes.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
rules["tags"] = {t: itags[t] for t in sorted(set(needt) | used_tags | {t for t in itags if t.split(":")[0] in SHORT or t.startswith("c:")}) if t in itags and itags[t] and t not in old_tags}
rules["loot"] = loot
rules["block_tags"] = {t: l for t, l in sorted(btags_all.items()) if t.split(":")[0] in SHORT and l}
json.dump(rules, open(ENG + "/sim/data/tech_rules.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
print("模组配方种类：", {t: len(v) for t, v in sorted(special.items())})

# ---- 工程师蓝图上的线稿（BlueprintRenderer.getBlueprintDrawable，原版运行时按物品模型的贴图像素现算；这里离线算好）----
# 写成 client/data/ie_blueprint.bin：每个产物 = 名字、wMax、线（两端点，已按 wMax 缩放）、阴影区（条纹数、方向、像素点）
import struct as _st, zlib as _zl
def png_rgba(data):
    """最小 PNG 解码 → (w, h, [(r,g,b,a)])"""
    assert data[:8] == b"\x89PNG\r\n\x1a\n"
    i, idat, plte, trns = 8, b"", None, None
    while i < len(data):
        n, t = _st.unpack(">I4s", data[i:i + 8]); c = data[i + 8:i + 8 + n]; i += 12 + n
        if t == b"IHDR": w, h, bd, ct, _, _, il = _st.unpack(">IIBBBBB", c)
        elif t == b"PLTE": plte = c
        elif t == b"tRNS": trns = c
        elif t == b"IDAT": idat += c
    assert il == 0 and (bd == 8 or ct in (0, 3)), (bd, il, ct)
    ch = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[ct]
    if bd < 8: ch_b = 1; stride = (w * bd + 7) // 8
    else: ch_b = ch; stride = w * ch
    raw = _zl.decompress(idat); prev = bytearray(stride); out = []; p = 0
    for y in range(h):
        f = raw[p]; line = bytearray(raw[p + 1:p + 1 + stride]); p += 1 + stride
        for x in range(stride):
            a = line[x - ch_b] if x >= ch_b else 0; b = prev[x]; c_ = prev[x - ch_b] if x >= ch_b else 0
            if f == 1: line[x] = (line[x] + a) & 255
            elif f == 2: line[x] = (line[x] + b) & 255
            elif f == 3: line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                pa, pb, pc = abs(b - c_), abs(a - c_), abs(a + b - 2 * c_)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c_)) & 255
        prev = line
        if bd < 8: line = bytes((line[(x * bd) // 8] >> (8 - bd - (x * bd) % 8)) & ((1 << bd) - 1) for x in range(w))
        for x in range(w):
            v = line[x * ch:(x + 1) * ch]
            if bd < 8 and ct == 0: v = bytes([v[0] * 255 // ((1 << bd) - 1)])
            if ct == 6: out.append(tuple(v))
            elif ct == 2: out.append((v[0], v[1], v[2], 255))
            elif ct == 0: out.append((v[0], v[0], v[0], 255))
            elif ct == 4: out.append((v[0], v[0], v[0], v[1]))
            else: out.append((plte[v[0] * 3], plte[v[0] * 3 + 1], plte[v[0] * 3 + 2], trns[v[0]] if trns and v[0] < len(trns) else 255))
    return w, h, out
def _f32(x): return _st.unpack("<f", _st.pack("<f", x))[0]
def _i32(x): x &= 0xFFFFFFFF; return x - (1 << 32) if x >= 1 << 31 else x
class _JHashMap:
    """java.util.HashMap<Integer, …> 的键顺序（桶号 = spread(hash) & (n-1)，桶内按插入顺序，扩容时拆成高低两半保持顺序）"""
    def __init__(self, cap): self.n = cap; self.buckets = [[] for _ in range(cap)]; self.size = 0; self.vals = {}
    def _idx(self, k, n): h = k & 0xFFFFFFFF; return (h ^ (h >> 16)) & (n - 1)
    def put(self, k, v):
        if k not in self.vals:
            self.vals[k] = []
            self.buckets[self._idx(k, self.n)].append(k); self.size += 1
            if self.size > self.n * 3 // 4:
                old = self.buckets; self.n *= 2; self.buckets = [[] for _ in range(self.n)]
                for b in old:
                    for key in b: self.buckets[self._idx(key, self.n)].append(key)
        if v not in self.vals[k]: self.vals[k].append(v)
    def keys(self): return [k for b in self.buckets for k in b]
def blueprint_lines(images):
    """images = [(w, h, 像素)]，顺序同模型四边形里贴图第一次出现的顺序"""
    lines = []; test = set()
    # HashMultimap.create()：Maps.newHashMapWithExpectedSize(12) → HashMap(16)
    area = _JHashMap(16); wmax = 0
    def px(img, x, y):
        w, _, d = img; r, g, b, a = d[y * w + x]
        return _i32(a << 24 | b << 16 | g << 8 | r)  # NativeImage.getPixelRGBA = ABGR
    for img in images:
        temp = set(); w, h = img[0], img[1]
        if h > w: h = w
        wmax = max(wmax, w)
        for hh in range(h):
            for ww in range(w):
                argb = px(img, ww, hh)
                r = _f32((argb >> 16 & 255) / 255); g = _f32((argb >> 8 & 255) / 255); b = _f32((argb & 255) / 255)
                inten = _f32(_f32(_f32(r + b) + g) / 3)
                if (argb >> 24 & 255) > 0:
                    tp = (ww, hh, w)
                    if tp not in test:
                        added = False
                        for key in area.keys():
                            for p in area.vals[key]:
                                mod = _f32(w / p[2])
                                pc = px(img, int(_f32(p[0] * mod)), int(_f32(p[1] * mod)))
                                dr = _f32(r - _f32((pc >> 16 & 255) / 255)); dg = _f32(g - _f32((pc >> 8 & 255) / 255)); db = _f32(b - _f32((pc & 255) / 255))
                                if (_f32(_f32(_f32(dr * dr) + _f32(dg * dg)) + _f32(db * db))) ** 0.5 < 0.25:
                                    area.put(key, tp); added = True; break
                            if added: break
                        if not added: area.put(argb, tp)
                        test.add(tp)
                    for i in range(4):
                        xx = -1 if i == 0 else 1 if i == 1 else 0; yy = -1 if i == 2 else 1 if i == 3 else 0
                        u, v = ww + xx, hh + yy; delta = 1.0
                        if 0 <= u < w and 0 <= v < h:
                            nb = px(img, u, v)
                            if (nb >> 24 & 255) > 0:
                                ni = _f32(((nb >> 16 & 255) + (nb >> 8 & 255) + (nb & 255)) / 765)
                                cl = lambda x: max(0.0, min(1.0, abs(x)))
                                d = max(cl(_f32(inten - ni)), cl(_f32(r - _f32((nb >> 16 & 255) / 255))), cl(_f32(g - _f32((nb >> 8 & 255) / 255))), cl(_f32(b - _f32((nb & 255) / 255))))
                                delta = 0.0 if d < 0.25 else 1.0 if d > 0.4 else d
                        if delta > 0:
                            temp.add(((ww + (0 if i == 0 else 1 if i == 1 else 0), hh + (0 if i == 2 else 1 if i == 3 else 0), w),
                                      (ww + (0 if i == 0 else 1), hh + (0 if i == 2 else 1), w)))
        lines += list(temp)
    keys = area.keys()
    lum = lambda c: (0.241 * (c >> 16 & 255) + 0.691 * (c >> 8 & 255) + 0.068 * (c & 255)) ** 0.5
    keys.sort(key=lum)
    styles = {}; n, d = 2, 0  # d：0 竖 1 横 2 斜
    for k in keys:
        styles.setdefault((n, d), set()).update((p[0], p[1]) for p in area.vals[k])
        d = (d + 1) % 3
        if d == 0: n += 1
    cl = set()
    for a, b in lines:
        cl.add(((int(_f32(_f32(a[0] / a[2]) * wmax)), int(_f32(_f32(a[1] / a[2]) * wmax))), (int(_f32(_f32(b[0] / b[2]) * wmax)), int(_f32(_f32(b[1] / b[2]) * wmax)))))
    return wmax, sorted(cl), styles
_IE = JARS["immersiveengineering"]
_bp_out = []
for _n in _IE.namelist():
    if _n.startswith("data/immersiveengineering/recipe/") and _n.endswith(".json"):
        _r = js(_IE.read(_n))
        if _r.get("type") == "immersiveengineering:blueprint":
            _o = _r["result"]; _oid = _o.get("id") if isinstance(_o, dict) else _o
            if _oid and _oid not in _bp_out: _bp_out.append(_oid)
_bp = bytearray()
_cnt = 0
for _oid in _bp_out:
    _ns, _p = _oid.split(":")
    _m = js(_IE.read(f"assets/{_ns}/models/item/{_p}.json"))
    assert _m.get("parent") == "minecraft:item/generated", _oid
    _imgs = []
    for _i in range(10):
        _t = _m["textures"].get(f"layer{_i}")
        if _t is None: break
        _tns, _tp = _t.split(":")
        _img = png_rgba(JARS[_tns].read(f"assets/{_tns}/textures/{_tp}.png"))
        if _t not in [x[0] for x in _imgs]: _imgs.append((_t, _img))
    _w, _ls, _sty = blueprint_lines([x[1] for x in _imgs])
    _name = our(_oid)
    if not _name: continue
    _nb = _name.encode()
    _bp += _st.pack("<B", len(_nb)) + _nb + _st.pack("<HI", _w, len(_ls))
    for (_a, _b) in _ls: _bp += _st.pack("<4B", _a[0], _a[1], _b[0], _b[1])
    _bp += _st.pack("<H", len(_sty))
    for (_k, _d), _pts in sorted(_sty.items()):
        _bp += _st.pack("<BBI", _k, _d, len(_pts))
        for _x, _y in sorted(_pts): _bp += _st.pack("<2B", _x, _y)
    _cnt += 1
open(ENG + "/client/data/ie_blueprint.bin", "wb").write(_st.pack("<H", _cnt) + bytes(_bp))
print("蓝图线稿：", _cnt, "个产物，", len(_bp), "字节")

# ---- 工程师手册（blusunrize.lib.manual + IEManual / IEManualInstance）：目录树、正文（配置值已填好）、特殊元素都在这里算好，写成 client/data/ie_manual.json ----
# 和原版的差别：要进度才显示的三篇（机械狼、玄奥组件、共振观测仪）一直显示（咱们没有进度）；咱们没有的东西（装备、武器、矿车、村民、皮肤）那几篇不要。
MAN = "assets/immersiveengineering/manual/"
IEZ = JARS["immersiveengineering"]
MAN_SKIP = {"other_engineers", "ear_defenders", "engineers_skyhook", "accumulator_backpack", "shaders", "storage_minecarts",
            "heavy_plated_shield", "revolver", "revolver_cartridges", "railgun", "chemical_thrower", "tesla_coil", "turrets"}
MAN_CFG = {"machines.coredrill.consumption": 40, "machines.dieselGen_output": 4096, "machines.excavator.consumption": 4096, "machines.excavator.yield": 38400,
           "machines.preheater_consumption": 32, "machines.radio_tower_consumption": 128, "machines.resonanz_observer_paper_duration": 60,
           "machines.resonanz_observer_radius": 32, "ores.bauxite.min_y": 32, "ores.bauxite.max_y": 112, "ores.lead.min_y": -32, "ores.lead.max_y": 80,
           "ores.silver.min_y": -48, "ores.silver.max_y": 32, "ores.nickel.min_y": -64, "ores.nickel.max_y": 24, "ores.deep_nickel.min_y": -120,
           "ores.deep_nickel.max_y": -8, "ores.uranium.min_y": -64, "ores.uranium.max_y": -16, "machines.wireConnectorInput": [256, 1024, 4096],
           "wires.wireTransferRate": [2048, 8192, 32768], "tools.chemthrower.scroll": True,
           # 沉浸原油 ClientProxy.completed 的 addConfigGetter（默认配置）；抽油机天数 = (原油储层最小 + 最大) / 2 / 速度 / 24000
           "pumpjack_consumption": 1024, "pumpjack_speed": 15, "pumpjack_days": (2500000 + 32500000) // 2 // 15 // 24000, "portablegenerator_flux": 256,
           "distillationtower_operationcost": 1024, "coker_operationcost": 1024, "hydrotreater_operationcost_lower": 80, "hydrotreater_operationcost_upper": 512,
           "autolubricant_speedup": 1.25}
MB_SCALE = {"alloy_smelter": 20, "arcfurnace": 12, "assembler": 12, "auto_workbench": 15, "blast_furnace": 16, "bottling_machine": 12, "bucket_wheel": 12,
            "chunk_loader": 12, "coke_oven": 16, "crusher": 12, "diesel_generator": 12, "excavator": 12, "fermenter": 12, "improved_blast_furnace": 14,
            "lightning_rod": 12, "metal_press": 13, "mixer": 12, "radio_tower": 5, "refinery": 13, "sawmill": 12, "sheetmetal_tank": 12, "shelf": 13,
            "silo": 10, "squeezer": 12}
# 原油的 getManualScale；投影仪界面的预览也用它，所以写进 tech_multiblocks.json
MB_SCALE.update({"distillationtower": 6, "pumpjack": 12, "cokerunit": 4, "hydrotreater": 12, "derrick": 10, "oiltank": 12})
for (_ns, _bn, _tmpl, *_r), _m in zip(MB, mb_out["list"]): _m["scale"] = MB_SCALE[_tmpl]
json.dump(mb_out, open(ENG + "/sim/data/tech_multiblocks.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
def jtrim(s):
    a, b = 0, len(s)
    while a < b and ord(s[a]) <= 32: a += 1
    while b > a and ord(s[b - 1]) <= 32: b -= 1
    return s[a:b]
def man_cfg(rep):
    seg = rep[:-1].split(";")
    v = MAN_CFG[seg[2]]
    t = seg[1].lower()
    if t == "b": return (seg[3] if v else (seg[4] if len(seg) > 4 else "")) if len(seg) > 3 else str(v).lower()
    if t == "i": return str(int(v))
    if t == "ia":
        if len(seg) > 3:
            if seg[3].startswith("l"): return ", ".join(str(v[i]) for i in range(int(seg[3][1:])))
            return str(v[int(seg[3])])
        return ", ".join(map(str, v))
    raise ValueError(rep)
def man_format(s):
    # IEManualInstance.formatText（<keybind> 只在不要的那几篇里）
    s = s.replace("<br>", "\n")
    for _ in range(50):
        a = s.find("<config")
        if a < 0: break
        rep = s[a:s.index(">", a) + 1]
        s = s.replace(rep, man_cfg(rep), 1)
    for _ in range(50):
        a = s.find("<dim")
        if a < 0: break
        rep = s[a:s.index(">", a) + 1]
        seg = rep[:-1].split(";")
        if len(seg) < 2: break
        path = seg[1].split(":")[-1]
        s = s.replace(rep, " ".join(w[:1].upper() + w[1:].lower() for w in path.split("_") if w.lower() != "the"), 1)
    for _ in range(50):
        a = s.find("<keybind")
        if a < 0: break
        rep = s[a:s.index(">", a) + 1]
        # 咱们只有投影仪的“镜像投影”（M，和世界地图同键）
        s = s.replace(rep, "M" if rep == "<keybind;key.immersivepetroleum.projector.flip>" else "", 1)
    return s
def man_read(name, ns="immersiveengineering"):
    for l in ("zh_cn", "en_us"):
        p = f"assets/{ns}/manual/{l}/{name}.txt"
        if p in NAMESETS[ns]: break
    c = JARS[ns].read(p).decode("utf8")
    e = c.index("\n"); title = jtrim(c[:e]); c = c[e + 1:]
    e = c.index("\n"); sub = jtrim(c[:e]); c = jtrim(c[e + 1:])
    raw = re.sub(r"[^\\][\\]\r?\n\r?", "", c).replace("\\\\", "\\")
    return title, sub, man_format(raw)
def man_loc(s): return s if ":" in s else "immersiveengineering:" + s
def man_recipe(loc):
    ns, p = man_loc(loc).split(":", 1)
    b = jread(ns, f"data/{ns}/recipe/{p}.json") if ns in JARS else None
    if b is None and f"data/{ns}/recipe/{p}.json" in VNAMES: b = VJAR.read(f"data/{ns}/recipe/{p}.json")
    return js(b) if b else None
def man_ing(v):
    # Ingredient.getItems：标签展开成物品；有数量的（IngredientWithSize）返回 (物品表, 数量)
    n = 1
    if isinstance(v, dict) and "basePredicate" in v: n = v.get("count", 1); v = v["basePredicate"]
    s = ing(v, "manual")
    out = []
    for x in (s.split("|") if s else []):
        for y in (itags.get(x[1:], []) if x.startswith("#") else [x]):
            if y not in out: out.append(y)
    return out, n
def man_stack(o):
    # 物品 json（ItemStack.CODEC）
    if isinstance(o, str): o = {"id": o}
    rid = o.get("id") or o.get("item")
    n = our(rid) if isinstance(rid, str) else None
    return (n if n in all_items else ""), o.get("count", 1)
def lab(n): return str(n) if n > 1 else ""
def bucket_frac(a):
    from fractions import Fraction
    from decimal import Decimal, ROUND_HALF_EVEN
    FR = {Fraction(1, 2): "\u00bd", Fraction(1, 4): "\u00bc", Fraction(3, 4): "\u00be", Fraction(1, 3): "\u2153", Fraction(2, 3): "\u2154",
          Fraction(1, 5): "\u2155", Fraction(2, 5): "\u2156", Fraction(3, 5): "\u2157", Fraction(4, 5): "\u2158", Fraction(1, 8): "\u215b",
          Fraction(3, 8): "\u215c", Fraction(1, 9): "\u2151", Fraction(1, 10): "\u2152"}
    r = ""
    if a >= 1000: r += str(a // 1000); a %= 1000
    if a > 0:
        k = Fraction(a, 1000)
        if k in FR: r += ("" if not r else " ") + FR[k]
        else:
            d = str(Decimal(a / 1000).quantize(Decimal("0.00"), ROUND_HALF_EVEN))
            r = r + d[1:] if r else d
    return r
FTAGS = tag_sources("fluid")
def fluid_tag(t, seen=()):
    out = []
    for v in FTAGS.get(t, []):
        v = v.rstrip("?")
        if v.startswith("#"):
            u = v[1:]; u = u[10:] if u.startswith("minecraft:") else u
            if u not in seen: out += fluid_tag(u, seen + (u,))
        elif v not in out: out.append(v)
    return out
def fluid_bucket(f):
    ns, p = (f.split(":", 1) if ":" in f else ("minecraft", f))
    p = p.replace("flowing_", "").replace("_flowing", "")
    n = our(f"{ns}:{p}_bucket")
    return n if n in all_items else None
def fluid_in(v):
    # FluidTagInput.getFluids：标签里的每种流体（流动的那种的桶也是同一个桶）
    fl = fluid_tag(v["tag"][10:] if v["tag"].startswith("minecraft:") else v["tag"]) if "tag" in v else [v.get("id") or v.get("fluid")]
    out = []
    for f in fl:
        b = fluid_bucket(f)
        if b and b not in out: out.append(b)
    return out
def crafting_of(j):
    # (宽, 高, 原料表, 产物, 数量)；ShapedRecipe.getIngredients / 无形状的（no_container_item 包着一个普通配方）
    j = j.get("baseRecipe", j)
    res_ = j.get("result", {})
    o, k = man_stack(res_) if isinstance(res_, (dict, str)) else ("", 1)
    if "pattern" in j:
        pat = j["pattern"]; w = max(map(len, pat)); h = len(pat)
        key = {a: man_ing(b)[0] for a, b in j["key"].items()}
        return w, h, [key.get(c, []) for row in pat for c in row.ljust(w)], o, k
    if "ingredients" in j:
        l = [man_ing(x)[0] for x in j["ingredients"]]
        return min(max(len(l), 1), 3), (len(l) - 1) // 3 + 1, l, o, k
    return None
def pos_stack(e):
    # ManualUtils.parsePosItemStack
    if "id" in e and isinstance(e["id"], str): n, c = man_stack(e); return [e["x"], e["y"], [n] if n else [], lab(c)]
    if "stacks" in e: return [e["x"], e["y"], [man_stack(s)[0] for s in e["stacks"] if man_stack(s)[0]], ""]
    return [e["x"], e["y"], man_ing({k: v for k, v in e.items() if k not in ("x", "y")})[0], ""]
def man_crafting(o):
    # ManualElementCrafting：每行一组配方（多个就翻页），布局照 addRecipe / addFixedRecipe
    if isinstance(o.get("recipes"), list):
        rows = [el if isinstance(el, list) and not (el and isinstance(el[0], dict) and "x" in el[0]) else [el] for el in o["recipes"]]
    else: rows = [[o]]
    lay = [[] for _ in rows]; hp = [0] * len(rows); prov = []
    for i, row in enumerate(rows):
        for ref in row:
            if isinstance(ref, list):
                rec = [pos_stack(e) for e in ref]
                h = max([0] + [s[1] for s in rec]) + 18
                if hp[i] < h:
                    off = (h - hp[i]) // 2; hp[i] = h
                    for q in range(i + 1):
                        for old in lay[q]:
                            for s in old: s[1] += off
                else:
                    off = (hp[i] - h) // 2
                    for s in rec: s[1] += off
                lay[i].append(rec); continue
            loc = ref if isinstance(ref, str) else ref.get("recipe")
            assert loc, ref
            j = man_recipe(loc)
            c = crafting_of(j) if j and loaded(j) else None
            if not c or not c[3]:
                if j: print("手册：产物咱们没有", loc)
                continue
            w, h, ings, out_, k = c
            yo = max(0, (hp[i] - 18 * h) // 2) if hp[i] - 18 * h > 0 else 0
            xb = (120 - (w + 2) * 18) // 2
            st = [[xb + wp * 18, hp_ * 18 + yo, ings[hp_ * w + wp], ""] for hp_ in range(h) for wp in range(w) if hp_ * w + wp < len(ings)]
            st.append([xb + w * 18 + 18, h * 9 - 8 + yo, [out_], lab(k)])
            if hp[i] < h * 18: hp[i] = h * 18
            lay[i].append(st); prov.append(out_)
    out_rows, y = [], 0
    for i in range(len(rows)):
        if not lay[i]: continue
        pages = []
        for st in lay[i]:
            mx = max(s[0] for s in st)
            pages.append({"ar": [mx - 17, y + hp[i] // 2 - 5], "st": [[s[0], s[1] + y, s[2], s[3]] for s in st]})
        out_rows.append({"nav": y + hp[i] // 2 - 5 if len(lay[i]) > 1 else None, "pages": pages})
        y += hp[i] + 8
    return {"k": "rec", "px": sum(h + 8 for h in hp), "rows": out_rows}, prov
def ie_crafting(recs, yoff):
    # ManualElementIECrafting：一行，多个配方翻页；按钮在 yOff / 2 - 3
    if not recs: return {"k": "rec", "ie": True, "px": 18, "rows": []}
    px = max(s[1] for r in recs for s in r["st"]) + 18
    return {"k": "rec", "ie": True, "px": px, "rows": [{"nav": yoff // 2 - 3 if len(recs) > 1 else None, "pages": recs}]}
def ie_refs(o):
    l = o["recipes"] if isinstance(o.get("recipes"), list) else [o["recipe"]]
    return [x if isinstance(x, str) else x for x in l]
def by_ref(kind, refs):
    out = []
    pool = special.get(kind, [])
    for r in refs:
        if isinstance(r, str) or "recipe" in r:
            loc = man_loc(r if isinstance(r, str) else r["recipe"])
            out += [x for x in pool if man_loc(x["_id"]) == loc]
        else:
            n = man_stack(r)[0]
            out += [x for x in pool if any(man_stack(o)[0] == n for o in (x.get("results") or [x.get("result")]) if o)]
    return out
def man_blueprint(o):
    recs, yoff, prov = [], 0, []
    for r in by_ref("immersiveengineering:blueprint", ie_refs(o)):
        ins = [man_ing(x) for x in r.get("inputs", [])]
        if not ins: continue
        out_, k = man_stack(r["result"])
        h = math.ceil(len(ins) / 2.0); mid = int(h / 2.0 * 18.0)
        st = [[32 + i % 2 * 18, i // 2 * 18, l, lab(n)] for i, (l, n) in enumerate(ins)]
        st.append([86, mid - 9, [out_] if out_ else [], lab(k)])
        st.append([8, mid - 9, ["blueprint#" + r["category"]], ""])
        recs.append({"ar": [69, mid - 5], "st": st}); yoff = max(yoff, h * 18); prov.append(out_)
    return ie_crafting(recs, yoff), prov
def man_bottling(o):
    recs, yoff, prov = [], 0, []
    for r in by_ref("immersiveengineering:bottling_machine", ie_refs(o)):
        outs = [man_stack(x) for x in r.get("results", [])]
        h = math.ceil(len(outs) / 2.0); mid = int(h / 2.0 * 18.0)
        ins = [man_ing(x) for x in (r["inputs"] if "inputs" in r else [r["input"]])]
        st = [[26 - i % 2 * 18, 8 + i // 2 * 18, l, lab(n)] for i, (l, n) in enumerate(ins)]
        st.append([48, mid - 8, fluid_in(r["fluid"]), bucket_frac(r["fluid"]["amount"])])
        st += [[70 + (i + 2) % 2 * 18, -10 + (i + 2) // 2 * 18, [n] if n else [], lab(k)] for i, (n, k) in enumerate(outs)]
        recs.append({"ar": [48, h * 18 + 1], "st": st})
        if h * 18 > yoff: yoff = h * 18 + 14
        prov += [n for n, _ in outs]
    return ie_crafting(recs, yoff), prov
def man_mixer(o):
    want = [x["fluid"] for x in (o["recipes"] if isinstance(o.get("recipes"), list) else [o["recipe"]])]
    recs, yoff, prov = [], 0, []
    for f in want:
        for r in special.get("immersiveengineering:mixer", []):
            if r["result"]["id"] != f: continue
            ins = [man_ing(x) for x in r.get("inputs", [])]
            h = math.ceil(len(ins) / 2.0); mid = int(h / 2.0 * 18.0)
            st = [[8, mid - 9, fluid_in(r["fluid"]), bucket_frac(r["fluid"]["amount"])]]
            st += [[32 + i % 2 * 18, i // 2 * 18, l, lab(n)] for i, (l, n) in enumerate(ins)]
            b = fluid_bucket(f)
            st.append([86, mid - 9, [b] if b else [], bucket_frac(r["result"]["amount"])])
            recs.append({"ar": [69, mid - 5], "st": st}); yoff = max(yoff, h * 18); prov.append(b)
    return ie_crafting(recs, yoff), prov
MB_BY_TMPL = {tmpl: (ns, bn, trig) for ns, bn, tmpl, master, trig, size, mo, sh in MB}
def mb_blocks(tmpl):
    return next(m["blocks"] for m in mb_out["list"] if m["block"] == NAME[f"{MB_BY_TMPL[tmpl][0]}:{MB_BY_TMPL[tmpl][1]}"])
def mb_mats(bl):
    # BasicClientProperties.getTotalMaterials：不是 multiblockslave 的格子的 pick 物品，同样的合起来（模板顺序：按 y、x、z）
    out = []
    for b in sorted(bl, key=lambda b: (b[1], b[0], b[2])):
        n = b[3].split("[")[0]
        n = n if n in all_items else ""
        for e in out:
            if e[0] == n: e[1] += 1; break
        else: out.append([n, 1])
    return out
def man_multiblock(o):
    name = o["name"]
    if name == "feedthrough":
        bl = [[0, 0, 0, "connector_hv[facing=east]"], [1, 0, 0, "bookshelf"], [2, 0, 0, "connector_hv[facing=west]"]]
        return {"k": "mb", "scale": 12, "blocks": bl, "trigger": [-1, 0, 0], "mats": [["connector_hv", 2], ["bookshelf", 1, "block.immersiveengineering.arb_solid"]], "formed": []}
    if name == "excavator_demo":
        # UnionMultiblock：挖掘机不动，斗轮逆时针转 90° 挪到 (1, -2, 4)；坐标减去最小角
        parts = [("excavator", (0, 0, 0), 0), ("bucket_wheel", (1, -2, 4), 1)]
        rot = lambda p, r: (p[2], p[1], -p[0]) if r else tuple(p)
        sizes = {"excavator": (3, 3, 6), "bucket_wheel": (7, 7, 1)}
        mn = [0, 0, 0]
        for t, off, r in parts:
            sx, sy, sz = sizes[t]
            for fx in (0, 1):
                for fy in (0, 1):
                    for fz in (0, 1):
                        q = rot((sx * fx, sy * fy, sz * fz), r)
                        mn = [min(mn[i], q[i] + off[i]) for i in range(3)]
        bl, mats, formed = [], [], []
        for t, off, r in parts:
            for b in mb_blocks(t):
                q = rot(b[:3], r)
                bl.append([q[0] + off[0] - mn[0], q[1] + off[1] - mn[1], q[2] + off[2] - mn[2], b[3]])
            for n, c in mb_mats(mb_blocks(t)):
                for e in mats:
                    if e[0] == n: e[1] += c; break
                else: mats.append([n, c])
            formed.append([NAME[f"immersiveengineering:{t}"], [off[i] - mn[i] for i in range(3)], 90 if r else 0])
        return {"k": "mb", "scale": 12, "blocks": bl, "trigger": [0, 0, 0], "mats": mats, "formed": formed}
    tmpl = name.split("/")[-1]
    ns, bn, trig = MB_BY_TMPL[tmpl]
    bl = mb_blocks(tmpl)
    return {"k": "mb", "scale": MB_SCALE[tmpl], "blocks": bl, "trigger": list(trig), "mats": mb_mats(bl), "formed": [[NAME[f"{ns}:{bn}"], [0, 0, 0], 0]]}
def first_item(v): l = man_ing(v)[0]; return l[0] if l else None
def man_table(t):
    # IEManual.DYNAMIC_TABLES：行 = [种类（i 物品名 / k 语言键）, 引用, 数值]；名字、排序在客户端（要显示名）
    rows = []
    if t in ("fermenter", "squeezer"):
        want = {"fermenter": "immersiveengineering:ethanol", "squeezer": "immersiveengineering:plantoil"}[t]
        for r in special.get(f"immersiveengineering:{t}", []):
            f = r.get("fluid")
            if f and f.get("id") == want and (n := first_item(r["input"])): rows.append(["i", n, f["amount"]])
        return {"k": "table", "rows": rows, "unit": "mB", "rev": True}
    if t == "thermoelectric":
        for r in special.get("immersiveengineering:thermoelectric_source", []):
            b = our(r["singleBlock"]) if "singleBlock" in r else (btags_all.get(r["blockTag"][10:] if r["blockTag"].startswith("minecraft:") else r["blockTag"]) or [None])[0]
            if b: rows.append(["i", b, r["tempKelvin"]])
        rows += [["k", "block.minecraft.water", 300], ["k", "block.minecraft.lava", 1300]]
        return {"k": "table", "rows": rows, "unit": "K", "rev": True}
    for r in special.get("immersiveengineering:generator_fuel", []):
        for f in (fluid_tag(r["fluidTag"]) if "fluidTag" in r else r.get("fluids", [])):
            ns, p = f.split(":", 1) if ":" in f else ("minecraft", f)
            if "flowing" in p: p = p.replace("flowing_", "").replace("_flowing", "")
            rows.append(["k", f"fluid_type.{ns}.{p}" if ns != "minecraft" else f"block.minecraft.{p}", r["burnTime"]])
    return {"k": "table", "rows": rows, "unit": "ticks", "rev": False}
def man_specials(j):
    out, prov = [], []
    for anchor, v in j.items():
        if anchor == "require_advancement": continue
        for o in (v if isinstance(v, list) else [v]):
            t = o["type"].split(":")[-1]; el, p = None, []
            if t == "crafting": el, p = man_crafting(o)
            elif t == "blueprint": el, p = man_blueprint(o)
            elif t == "bottling": el, p = man_bottling(o)
            elif t == "mixer": el, p = man_mixer(o)
            elif t == "multiblock": el = man_multiblock(o)
            elif t == "dynamic_table": el = man_table(o["table"])
            elif t == "item_display":
                l = [o["id"]] if "id" in o else o["items"]
                el = {"k": "items", "items": [man_stack(x)[0] for x in l]}
            elif t == "image":
                el = {"k": "img", "imgs": [["ie/" + i["location"][len("textures/"):-4], i["uMin"], i["uSize"], i["vMin"], i["vSize"]] for i in o["images"]]}
            else: raise ValueError(t)
            el["a"], el["o"] = anchor, o.get("offset", 0)
            out.append(el); prov += [(x, anchor, el["o"]) for x in p if x]
    return out, prov
def mineral_text():
    # IEManual.getMineralVeinTexts：每种矿脉一页（按名字排）；物品名在客户端填（\u0001名字\u0002）
    import functools
    zh = lambda k: lang.get(k, ["", k])[0] or lang.get(k, ["", k])[1]
    mins = []
    for r in special.get("immersiveengineering:mineral_mix", []):
        pn = r["_id"].split("/")[-1]
        k = f"desc.immersiveengineering.info.mineral.{pn}"
        mins.append((zh(k) if k in lang else pn, r))
    mins.sort(key=lambda x: x[0].lower())
    text, specials = "", []
    for nm, r in mins:
        def tagname(t):
            ns, p = (t.split(":", 1) if ":" in t else ("minecraft", t))
            k = f"tag.biome.{ns}.{p}".replace("/", ".")
            return zh(k) if k in lang else p
        ors = [functools.reduce(lambda a, b: zh("ie.manual.entry.minerals.biomes_or").replace("%1$s", a).replace("%2$s", b), [tagname(t) for t in grp]) for grp in r["biome_predicates"]]
        biome = functools.reduce(lambda a, b: zh("ie.manual.entry.minerals.biomes_and").replace("%1$s", a).replace("%2$s", b), ors) if ors else ""
        opening = zh("ie.manual.entry.minerals.biomes").replace("%1$s", nm).replace("%2$s", biome)
        def lst(l):
            s, items_ = "", []
            for c in sorted(l, key=lambda c: -c["chance"]):
                o = c["output"]
                n = (itags.get(o["tag"][10:] if o["tag"].startswith("minecraft:") else o["tag"]) or [""])[0] if "tag" in o else man_stack(o)[0]
                pct = f"{c['chance'] * 100:05.2f}"
                pct = re.sub(r"\G0", "\u00a0", pct) if False else (lambda q: "\u00a0" * (len(q) - len(q.lstrip("0"))) + q.lstrip("0"))(pct)
                s += "\n" + pct + "% \u0001" + n + "\u0002"; items_.append(n)
            return s, items_
        os_, oi = lst(r["ores"]); ss, si = lst(r["spoils"])
        desc = zh("ie.manual.entry.minerals_desc").replace("%1$s", opening).replace("%2$s", os_).replace("%3$s", ss)
        rid = "immersiveengineering:" + r["_id"]
        specials.append({"k": "items", "items": oi + si, "a": rid, "o": 0})
        if text: text += "<np>"
        text += "<&" + rid + ">" + desc
    return text, specials
# 目录树：先是代码里加的（资源 0、工具 50、更新 -2），再按 autoload.json 读（权重 = 加进去时那一层已有几个）
class MNode:
    def __init__(s, cat=None, entry=None, w=0.0): s.cat, s.entry, s.w, s.kids = cat, entry, w, []
    def sub(s, c, w):
        for k in s.kids:
            if k.cat == c: return k
        n = MNode(cat=c, w=w); s.kids.append(n); return n
root = MNode(cat="manual")
entries, links = {}, []
res_cat = root.sub("resources", 0); tools_cat = root.sub("tools", 50); root.sub("updates", -2)
def add_entry(node, name, w, extra=None, ns="immersiveengineering"):
    j = js(JARS[ns].read(f"assets/{ns}/manual/{name}.json"))
    t, sub, x = man_read(name, ns)
    els, prov = man_specials(j)
    if extra: x += extra[0]; els += extra[1]
    key = name if ns == "immersiveengineering" else f"{ns}:{name}"
    entries[key] = {"t": t, "s": sub, "x": x, "e": els}
    links.extend((p, key, a, o) for p, a, o in prov)
    node.kids.append(MNode(entry=key, w=w))
mt, ms = mineral_text()
add_entry(res_cat, "mineral_deposits", None, (mt, ms))
def autoload(o, node):
    for e in o.get("entry_list", []):
        src, w = (e, len(node.kids)) if isinstance(e, str) else (e["source"], e["weight"])
        if src in MAN_SKIP: node.kids.append(MNode(entry=None, w=w)); continue
        add_entry(node, src, w)
    for k, v in o.items():
        if isinstance(v, dict): autoload(v, node.sub(k, v.get("category_weight", 0)))
autoload(js(IEZ.read(MAN + "autoload.json")), root)
# ---- 沉浸原油（ClientProxy.setupManualPages + 它的 autoload.json，“原油处理”一类，权重 100）----
# 代码加的两篇在前：油藏（0）、火炬塔（12）；autoload 的按加进去时已有几篇排；汽艇、燃烧瓶咱们没有，占着位置不显示。
def jfmt(t, *args):
    # String.format：%n$s / %s / %d
    i = [0]
    def one(m):
        if m.group(0) == "%%": return "%"
        if m.group(1): v = args[int(m.group(1)) - 1]
        else: v = args[i[0]]; i[0] += 1
        return str(v)
    return re.sub(r"%(?:(\d+)\$)?[sd]|%%", one, t)
def zhk(k): return lang[k][0] or lang[k][1] if k in lang else k
def ffmt(v):
    # DecimalFormat("#,###.##")
    t = f"{v:,.2f}".rstrip("0").rstrip(".")
    return t
def fluid_key(f):
    ns, p = (f.split(":", 1) if ":" in f else ("minecraft", f))
    p = p.replace("flowing_", "").replace("_flowing", "")
    return f"fluid_type.{ns}.{p}" if ns != "minecraft" else f"block.minecraft.{p}"
pet = root.sub("immersivepetroleum:petroleum", 100)
IPZ = JARS["immersivepetroleum"]
def reservoir_entry():
    text = "".join(zhk(f"ie.manual.entry.reservoirs.oil{i}") for i in range(5) if f"ie.manual.entry.reservoirs.oil{i}" in lang)
    res = [js(IPZ.read(n)) for n in sorted(x for x in NAMESETS["immersivepetroleum"] if x.startswith("data/immersivepetroleum/recipe/reservoirs/") and x.endswith(".json"))]
    els = []
    for i, r in enumerate(res):
        nm = r["name"]; k = f"desc.immersivepetroleum.info.reservoir.{nm}"
        local = zhk(k) if k in lang else nm
        vowel = local.lower()[:1] in "aeiou"
        # 中文文件里这两条是空的（不是没有）
        aoran = lang.get("ie.manual.entry.reservoirs.vowel" if vowel else "ie.manual.entry.reservoirs.consonant", ["", ""])[0]
        dims = r["dimensions"]
        if dims["list"]:
            dl = ", ".join(f"<dim;{d}>" for d in dims["list"])
            dbw = jfmt(zhk("ie.manual.entry.reservoirs.dim.invalid" if dims["isBlacklist"] else "ie.manual.entry.reservoirs.dim.valid"), local, dl, aoran)
        else: dbw = jfmt(zhk("ie.manual.entry.reservoirs.dim.any"), local, aoran)
        bio = r["biomes"]
        bbw = jfmt(zhk("ie.manual.entry.reservoirs.bio.invalid" if bio["isBlacklist"] else "ie.manual.entry.reservoirs.bio.valid"), ", ".join(b.split(":")[-1] for b in bio["list"])) if bio["list"] else zhk("ie.manual.entry.reservoirs.bio.any")
        fname = "\u0001#" + fluid_key(r["fluid"]) + "\u0002"
        rep_ = ""
        if r["fluidtrace"] > 0:
            rep_ = jfmt(zhk("ie.manual.entry.reservoirs.replenish"), r["fluidtrace"], fname, ffmt(r["equilibrium"] // 1000)) if r["equilibrium"] > 0 else jfmt(zhk("ie.manual.entry.reservoirs.replenish_depleted"), r["fluidtrace"], fname)
        anchor = f"immersivepetroleum:{nm}"
        text += "<&" + anchor + ">" + jfmt(zhk("ie.manual.entry.reservoirs.content"), dbw, fname, ffmt(r["fluidminimum"] // 1000), ffmt(r["fluidcapacity"] // 1000), rep_, bbw)
        if i < len(res) - 1: text += "<np>"
        els.append({"k": "items", "items": [fluid_bucket(r["fluid"])], "a": anchor, "o": 0})
    text = re.sub(r"\r\n|\r|\n", "\n", text)
    entries["immersivepetroleum:reservoir"] = {"t": zhk("ie.manual.entry.reservoirs.title"), "s": zhk("ie.manual.entry.reservoirs.subtitle"), "x": man_format(text), "e": els}
    pet.kids.append(MNode(entry="immersivepetroleum:reservoir", w=0))
reservoir_entry()
def flarestack_entry():
    # 外层按流体注册顺序（IE 在 IP 前；标签里只有静止的那种），每种一行
    reg_order = ["immersiveengineering:creosote", "immersiveengineering:plantoil", "immersiveengineering:ethanol", "immersivepetroleum:crudeoil", "immersivepetroleum:diesel_sulfur",
                 "immersivepetroleum:diesel", "immersivepetroleum:lubricant", "immersivepetroleum:gasoline", "immersivepetroleum:naphtha", "immersivepetroleum:benzol",
                 "immersivepetroleum:petroleum_gas", "immersivepetroleum:kerosene", "immersivepetroleum:napalm"]
    fl = sorted(dict.fromkeys(fluid_tag("immersivepetroleum:burnable_in_flarestack")), key=lambda f: reg_order.index(f) if f in reg_order else len(reg_order))
    rows = [["", "#" + fluid_key(f)] for f in fl]
    extra_t, extra_e, nxt, page = "", [], 0, 0
    while nxt < len(rows):
        n = 12 if page == 0 else 14
        key = f"flarestack_table{page}"
        extra_t += "<&" + key + ">"
        extra_e.append({"k": "table", "plain": rows[nxt:nxt + n], "a": key, "o": 0})
        nxt += n; page += 1
    add_entry(pet, "flarestack", 12, (extra_t, extra_e), ns="immersivepetroleum")
flarestack_entry()
for src in js(IPZ.read("assets/immersiveengineering/manual/autoload.json"))["immersivepetroleum:petroleum"]["entry_list"]:
    nm = src.split(":")[1]
    if nm in ("speedboat", "molotov"): pet.kids.append(MNode(entry=None, w=len(pet.kids))); continue
    add_entry(pet, nm, len(pet.kids), ns="immersivepetroleum")
# atOffsetFrom(资源, ores, 0.5)
res_cat.kids[0].w = next(k.w for k in res_cat.kids if k.entry == "ores") + 0.5
def jkey(s): return s.encode("utf-16-be")
def man_sort(n):
    n.kids = [k for k in n.kids if k.cat or k.entry]
    for k in n.kids:
        if k.cat: man_sort(k)
    n.kids = [k for k in n.kids if k.entry or k.kids]
    n.kids.sort(key=lambda k: (k.w, 0 if k.cat is None else 1, (k.cat if ":" in k.cat else "immersiveengineering:" + k.cat) if k.cat else "", jkey(entries[k.entry]["t"]) if k.entry else b""))
man_sort(root)
def tree_json(n): return [{"e": k.entry} if k.entry else {"c": k.cat, "k": tree_json(k)} for k in n.kids]
order = []
def leaves(n):
    for k in n.kids:
        if k.entry: order.append(k.entry)
        else: leaves(k)
leaves(root)
lk = {}
for e in order:
    for p, n, a, o in links:
        if n == e: lk[p] = [n, a, o]
def cat_key(c): return f"manual.{c.split(':')[0]}.{c.split(':')[1]}" if ":" in c else f"manual.immersiveengineering.{c}"
cats = {c: lang.get(cat_key(c), ["", c])[0] or lang.get(cat_key(c), ["", c])[1] for c in
        ["manual"] + [k.cat for k in root.kids if k.cat]}
json.dump({"tree": tree_json(root), "cats": cats, "entries": entries, "links": lk}, open(ENG + "/client/data/ie_manual.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))
print("工程师手册：", len(entries), "篇，", len(lk), "个物品链接")
