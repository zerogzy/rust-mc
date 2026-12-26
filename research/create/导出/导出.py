# 机械动力（Create 6.0.10）→ 引擎用的文件。C 写，A 接。用法：python -I 导出.py
# 格式和 tools\科技导出\导出.py 写的 tech.bin 完全一样（A 照 world/src/tech.rs 抄一份 create.rs、assets/src/lib.rs 叠加表加一项就能读）。
# 输入：
# - 方块、状态、形状、物品、创造栏：research\参考数据\inventory\facts.json（tools\模型比对 的 inventory 任务在原版客户端里导出）
# - 外观：原版客户端的 create-1.21.1-6.0.10.jar；原版贴图/模型：26.3 jar，26.3 没有的从 1.21.1 jar 补
# 写到 ..\产出\：
# - world/data/create.bin：页签、方块、状态、外形、物品、名字（格式见 world/src/pack.rs）
# - assets/data/create.bin：方块状态、模型（OBJ / composite 烘成 quads）、贴图、声音、文字（叠在 jar 上）
# - world/data/create_dynamic.txt：整块由方块实体画的方块（RenderShape ≠ MODEL），方块状态里模型换成了 air，见文件头
# - 名字对照.txt：create:xxx → 咱们的名字
# 不在这里的（另有数据文件）：零件模型（create_parts）、连接贴图表、贴图位移表、动画、交互，见 ..\计划.md
# 授权：Create 代码 MIT，美术保留所有权利 → 只自己用。
import gzip, json, os, re, struct, sys, zipfile
os.chdir(os.path.dirname(os.path.abspath(__file__)))
ROOT = os.path.abspath("../../..")
OUT = os.path.abspath("../产出")
JAR = zipfile.ZipFile(f"{ROOT}/tools/模型比对/原版客户端/游戏目录/mods/create-1.21.1-6.0.10.jar")
JNAMES = set(JAR.namelist())
VJAR = zipfile.ZipFile(os.path.expandvars(r"%USERPROFILE%/horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"))
VNAMES = set(VJAR.namelist())
OLD = zipfile.ZipFile("C:/Users/12953/Desktop/MC-1.21.1-底层改写/纯净版/1.21.1-client.jar")
ONAMES = set(OLD.namelist())
NEO = zipfile.ZipFile("C:/Users/12953/Desktop/MC-1.21.1-底层改写/测试服/libraries/net/neoforged/neoforge/21.1.266-rewrite/neoforge-21.1.266-rewrite-universal.jar")
NS, SHORT, CLS = "create", "create", "Cr"
facts = json.load(open(f"{ROOT}/research/参考数据/inventory/facts.json", encoding="utf-8"))
inv = json.load(open(f"{ROOT}/research/参考数据/inventory/inventory.json", encoding="utf-8"))
# 引擎里已有的名字（cargo test -p world --test integration -- dump_names:: --ignored 导出；审查时生成的那份）
have_lines = [l.split() for l in open(f"{ROOT}/research/审查/names.txt", encoding="utf-8") if l.strip()]
have_blocks = {n for k, n in have_lines if k == "b"}
have_items = {n for k, n in have_lines if k == "i"}
have = have_blocks | have_items
VANILLA = {re.match(r"assets/minecraft/(?:items|blockstates)/(\w+)\.json$", n)[1] for n in VNAMES if re.match(r"assets/minecraft/(?:items|blockstates)/\w+\.json$", n)}
def js(b): return json.loads(b.decode("utf-8-sig") if isinstance(b, bytes) else b)
def jread(path): return JAR.read(path) if path in JNAMES else None

# ---------------- 不要的 ----------------
# 流体方块（蜂蜜、巧克力）：引擎还没有模组流体，和科技模组一样先不要方块（桶留着）
def unwanted_block(b): return any(c.endswith(".LiquidBlock") for c in b["classes"])
blocks = [b for b in facts["blocks"] if not unwanted_block(b)]
block_ids = {b["id"] for b in blocks}
items = [i for i in facts["items"] if not (i.get("block") and i["block"] not in block_ids)]
print("不要的方块：", [b["id"] for b in facts["blocks"] if unwanted_block(b)])

# ---------------- 改名 ----------------
# 和原版同一样东西：合并成原版的（26.3 有铜粒了；Create 自己的配方用 c:nuggets/copper 标签）
MERGE = {"create:copper_nugget": "copper_nugget"}
items = [i for i in items if i["id"] not in MERGE]
ids = [b["id"] for b in blocks] + [i["id"] for i in items]
NAME = dict(MERGE)
for i in dict.fromkeys(ids):
    p = i.split(":")[1]
    NAME[i] = f"create_{p}" if p in have or p in VANILLA else p
def our(rid):
    if ":" not in rid: rid = "minecraft:" + rid
    if rid.startswith("minecraft:"): return rid[10:]
    return NAME.get(rid)
assert len(set(NAME.values())) == len(NAME)
print("改名：", sorted(k for k, v in NAME.items() if v != k.split(":")[1] and k not in MERGE), "合并：", MERGE)

# ---------------- 名字 ----------------
lang = {}
en = js(JAR.read("assets/create/lang/en_us.json")); zh = js(JAR.read("assets/create/lang/zh_cn.json"))
for k, v in en.items(): lang.setdefault(k, [zh.get(k, ""), v])
for k, v in zh.items(): lang.setdefault(k, [v, en.get(k, v)])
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
    return f"{SHORT}/{p}" if ns == NS else None
def texture(ref):
    if ref.startswith("#"): return ref
    t = res(ref)
    ns = ref.split(":", 1)[0] if ":" in ref else "minecraft"
    if t is None: missing.add(ref); return ref
    if ns == "minecraft":
        if f"assets/minecraft/textures/{t}.png" in VNAMES: return t
        # 26.3 里没有：1.21.1 原版的旧贴图，放到 create_mc/ 下
        b = OLD.read(f"assets/minecraft/textures/{t}.png") if f"assets/minecraft/textures/{t}.png" in ONAMES else None
        if b is None: missing.add(ref); return t
        files[f"textures/create_mc/{t}.png"] = b
        return f"create_mc/{t}"
    key = f"textures/{t}.png"
    if key not in files:
        p = ref.split(":", 1)[1]
        b = jread(f"assets/{ns}/textures/{p}.png")
        if b is None: missing.add(ref)
        else:
            files[key] = b
            m = jread(f"assets/{ns}/textures/{p}.png.mcmeta")
            if m: files[key + ".mcmeta"] = m
    return t
def mod_json(ref):
    ns, p = ref.split(":", 1) if ":" in ref else ("minecraft", ref)
    if ns == "minecraft":
        if f"assets/minecraft/models/{p}.json" in VNAMES: return js(VJAR.read(f"assets/minecraft/models/{p}.json"))
        if f"assets/minecraft/models/{p}.json" in ONAMES: return js(OLD.read(f"assets/minecraft/models/{p}.json"))
        return None
    if ns != NS: return None
    b = jread(f"assets/{ns}/models/{p}.json")
    return js(b) if b else None

# --- OBJ（neoforge:obj）---
def read_obj(ref, textures, flip_v):
    """neoforge:obj → [(4 个点 ×16, 4 个 uv ×16, 贴图引用)]；面多于 4 个点的扇形拆开，三角形最后一点重复"""
    ns, p = ref.split(":", 1)
    raw = jread(f"assets/{ns}/{p}")
    if raw is None: missing.add(ref); return []
    base = p.rsplit("/", 1)[0]
    mats = {}
    v, vt, out, cur = [], [], [], None
    lines = [l.split() for l in raw.decode("utf-8", "replace").splitlines()]
    for t in lines:
        if t and t[0] == "v": v.append([float(x) for x in t[1:4]])
        elif t and t[0] == "vt": vt.append([float(x) for x in t[1:3]])
    for t in lines:
        if not t: continue
        if t[0] == "mtllib":
            m = jread(f"assets/{ns}/{base}/{t[1]}")
            if m is None: missing.add(f"{ns}:{base}/{t[1]}"); continue
            name = None
            for ml in m.decode("utf-8", "replace").splitlines():
                mt = ml.split()
                if not mt: continue
                if mt[0] == "newmtl": name = mt[1]; mats[name] = None
                elif mt[0] == "map_Kd" and name: mats[name] = mt[1]
        elif t[0] == "usemtl": cur = t[1]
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
                textures.setdefault("mtl_" + cur, texture(tex))
                tex = "#mtl_" + cur
            polys = [vs] if len(vs) <= 4 else [[vs[0], vs[i], vs[i + 1]] for i in range(1, len(vs) - 1)]
            for q in polys:
                if len(q) == 3: q = q + [q[2]]
                out.append(([x[0] for x in q], [x[1] for x in q], tex))
    return out
def quads_json(qs):
    return [{"v": [[round(c, 5) for c in p] for p in q[0]], "uv": [[round(c, 5) for c in u] for u in q[1]], "t": q[2]} for q in qs]

def elements_of(j):
    while j is not None:
        if "elements" in j: return j["elements"]
        j = mod_json(j["parent"]) if "parent" in j else None
    return None
def textures_of(j):
    out, chain = {}, []
    while j is not None:
        chain.append(j)
        j = mod_json(j["parent"]) if "parent" in j else None
    for c in reversed(chain): out.update(c.get("textures", {}))
    return out
def write_model(m, j): files[f"models/{m}.json"] = json.dumps(j, separators=(",", ":")).encode()

def convert(j, name_hint):
    """模型 JSON（可能带 loader）→ 引擎认的 JSON"""
    j = dict(j)
    for k in ("credit", "groups", "texture_size", "render_type", "format_version", "automatic_culling", "dynamic"): j.pop(k, None)
    l = j.pop("loader", None)
    if l == "neoforge:obj":
        tex = {k: texture(v) if isinstance(v, str) else v for k, v in j.get("textures", {}).items()}
        qs = read_obj(j["model"], tex, j.get("flip_v", False))
        o = {k: v for k, v in j.items() if k in ("parent", "display", "gui_light", "ambientocclusion")}
        o["textures"] = tex
        o["quads"] = quads_json(qs)
        if "parent" in o: o["parent"] = model(o["parent"])
        return o
    if l == "neoforge:composite":
        # 子模型的元素合到一起，贴图键加前缀
        els, tex = [], {}
        for ci, (cn, c) in enumerate(j.get("children", {}).items()):
            if isinstance(c, str): c = {"parent": c}
            if c.get("loader") or (c.get("parent") and (mod_json(c["parent"]) or {}).get("loader")):
                cc = convert(c if c.get("loader") else mod_json(c["parent"]) | {k: v for k, v in c.items() if k != "parent"}, name_hint)
                for q in cc.get("quads", []):
                    if q["t"].startswith("#"): q = dict(q, t=f"#c{ci}_{q['t'][1:]}")
                    els.append(("q", q))
                for k, v in cc.get("textures", {}).items(): tex[f"c{ci}_{k}"] = v
                continue
            for k, v in textures_of(c).items():
                tex[f"c{ci}_{k}"] = (f"#c{ci}_{v[1:]}" if v.startswith("#") else texture(v)) if isinstance(v, str) else v
            for e in elements_of(c) or []:
                e = json.loads(json.dumps(e))
                for f in e.get("faces", {}).values():
                    if f.get("texture", "").startswith("#"): f["texture"] = f"#c{ci}_{f['texture'][1:]}"
                for k in ("name", "color", "uuid", "box_uv"): e.pop(k, None)
                if e.pop("shade", True) is False: e["shade_direction_override"] = "up"
                els.append(("e", e))
        o = {k: v for k, v in j.items() if k in ("display", "gui_light", "ambientocclusion")}
        o["parent"] = model(j["parent"]) if "parent" in j else "block/block"
        o["textures"] = tex | {k: texture(v) for k, v in j.get("textures", {}).items() if isinstance(v, str)}
        if any(k == "e" for k, _ in els): o["elements"] = [e for k, e in els if k == "e"]
        if any(k == "q" for k, _ in els): o["quads"] = [e for k, e in els if k == "q"]
        return o
    if l:
        unsupported.setdefault(l, name_hint)
        return {"parent": "block/block", "textures": {"particle": "block/iron_block"}, "elements": []}
    if "parent" in j and not j["parent"].split(":")[-1].startswith("builtin/"): j["parent"] = model(j["parent"])
    if "textures" in j: j["textures"] = {k: texture(v) if isinstance(v, str) else v for k, v in j["textures"].items()}
    for e in j.get("elements", []):
        for k in ("name", "color", "uuid", "box_uv"): e.pop(k, None)
        # 1.21.1 的 "shade": false → 26.3 的写法（Mojang 升级时原版 177 处全换成了 up，这里照做）
        if e.pop("shade", True) is False: e["shade_direction_override"] = "up"
    j.pop("overrides", None)
    return j

done_models = set()
def model(ref):
    m = res(ref)
    if m is None: missing.add(ref); return ref
    ns = ref.split(":", 1)[0] if ":" in ref else "minecraft"
    if ns == "minecraft":
        # 26.3 没有的原版模型（1.21.1 的旧模型）：抄到 create_mc/ 下
        if f"assets/minecraft/models/{m}.json" not in VNAMES and f"assets/minecraft/models/{m}.json" in ONAMES:
            nm = f"create_mc/{m}"
            if nm not in done_models:
                done_models.add(nm); write_model(nm, convert(js(OLD.read(f"assets/minecraft/models/{m}.json")), ref))
            return nm
        return m
    if m in done_models: return m
    done_models.add(m)
    j = mod_json(ref)
    if j is None: missing.add(ref); return m
    write_model(m, convert(j, ref))
    return m

def remap_state(s):
    def walk(v):
        if isinstance(v, dict): return {k: (model(x) if k == "model" and isinstance(x, str) else walk(x)) for k, x in v.items()}
        if isinstance(v, list): return [walk(x) for x in v]
        return v
    return walk(s)

# ---- 方块状态 ----
# RenderShape 不是 MODEL 的状态：区块网格里不画（原版整块交给方块实体渲染器 / 不画），模型换成 air。
# 原来的模型名记进 create_dynamic.txt，物品和粒子还用它们。
dynamic = []
for b in blocks:
    p = b["id"].split(":")[1]
    s = jread(f"assets/create/blockstates/{p}.json")
    if s is None: print("没有方块状态：", b["id"]); continue
    st = remap_state(js(s))
    shapes_ = {x["render"] for x in b["states"]}
    # BracketedKineticBlockModel（传动轴、齿轮、大齿轮）：世界里 getQuads 只给支架（没支架就是空），整根轴/齿轮由方块实体渲染器画。
    # 清点任务的 chunk_vs_json 实测：这三种方块 6/6 个状态区块网格里 0 个面。当成 ENTITYBLOCK_ANIMATED 处理（支架另算，见 计划.md）。
    if inv["blocks"][b["id"]]["model_classes"].keys() == {"com.simibubi.create.content.kinetics.simpleRelays.BracketedKineticBlockModel"}:
        shapes_ = {"BRACKETED"}
    if shapes_ != {"MODEL"}:
        def blank(v):
            if isinstance(v, dict): return {k: ("block/air" if k == "model" else blank(x)) for k, x in v.items()}
            if isinstance(v, list): return [blank(x) for x in v]
            return v
        dynamic.append((NAME[b["id"]], sorted(shapes_ - {"MODEL"})[0], json.dumps(st, separators=(",", ":"))))
        if "MODEL" not in shapes_: st = blank(st)
        else:
            # 只有一部分状态不画（皮带：没机壳的中段；滑动门：visible=false）：按 variants 的键逐条看，对应的状态全都不画才换成 air
            assert "variants" in st, b["id"]
            def match(key, props): return all(props.get(k) == v for k, v in (kv.split("=") for kv in key.split(",") if kv))
            for key in list(st["variants"]):
                rs = {x["render"] for x in b["states"] if match(key, x["props"])}
                if rs == {"MODEL"}: continue
                assert "MODEL" not in rs, (b["id"], key)
                st["variants"][key] = blank(st["variants"][key])
    files[f"blockstates/{NAME[b['id']]}.json"] = json.dumps(st, separators=(",", ":")).encode()

# ---- 物品 ----
no_item_model = []
for i in items:
    p = i["id"].split(":")[1]
    raw = jread(f"assets/create/models/item/{p}.json")
    if raw is None:
        if i.get("block") and jread(f"assets/create/models/block/{p}.json"):
            files[f"items/{NAME[i['id']]}.json"] = json.dumps({"model": {"type": "model", "model": model(f"create:block/{p}")}}).encode(); continue
        no_item_model.append(i["id"]); continue
    j = js(raw)
    ref = f"create:item/{p}"
    if not any(k in j for k in ("parent", "elements", "textures", "loader")) and j.get("overrides"):
        ok = [o for o in j["overrides"] if all(v <= 0 for v in o["predicate"].values())]
        ref = (ok or j["overrides"])[-1 if ok else 0]["model"]
    files[f"items/{NAME[i['id']]}.json"] = json.dumps({"model": {"type": "model", "model": model(ref)}}).encode()
print("没有物品模型：", no_item_model)

# ---- 零件模型（PartialModel）也烘出来：方块实体渲染器、物品渲染器、实体渲染器要用（create_parts 按这里的模型名取）----
for k in inv["partials"]:
    if k.startswith("create:"): model(k)

# ---- 界面、粒子、实体、物品、特殊贴图 ----
for n in JNAMES:
    m = re.match(r"assets/create/textures/((gui|particle|entity|models|mob_effect|item|misc|special|block)/.*\.png(\.mcmeta)?)$", n)
    if m: files.setdefault(f"textures/{SHORT}/{m[1]}", JAR.read(n))
# ---- 声音 ----
snd = {}
for k, v in js(JAR.read("assets/create/sounds.json")).items():
    out = []
    for x in v["sounds"]:
        name = x if isinstance(x, str) else x["name"]
        sns, sp = name.split(":", 1) if ":" in name else ("minecraft", name)
        if sns == "minecraft": out.append(sp if isinstance(x, str) else dict(x, name=sp)); continue
        o = f"{SHORT}/{sp}"
        b = jread(f"assets/{sns}/sounds/{sp}.ogg")
        if b is None: missing.add("sound " + name); continue
        files[f"sounds/{o}.ogg"] = b
        out.append(o if isinstance(x, str) else dict(x, name=o))
    snd[f"{SHORT}.{k}"] = {"sounds": out} | ({"subtitle": v["subtitle"]} if "subtitle" in v else {})
files["create_sounds.json"] = json.dumps(snd).encode()
files["create_lang.json"] = json.dumps({k: v for k, v in lang.items() if not k.startswith("item.")}, ensure_ascii=False, separators=(",", ":")).encode()
print("找不到的资源：", sorted(missing)[:40], len(missing))
print("还没支持的模型加载器：", unsupported)
os.makedirs(f"{OUT}/assets/data", exist_ok=True); os.makedirs(f"{OUT}/world/data", exist_ok=True)
o = bytearray(struct.pack("<H", len(files)))
for k, v in files.items(): o += struct.pack("<H", len(k.encode())) + k.encode() + struct.pack("<I", len(v)) + v
open(f"{OUT}/assets/data/create.bin", "wb").write(o)
print("外观文件", len(files), "字节", len(o))
with open(f"{OUT}/world/data/create_dynamic.txt", "w", encoding="utf8") as f:
    f.write("# 区块网格里不画的方块：ENTITYBLOCK_ANIMATED = 整块由方块实体渲染器画；INVISIBLE = 不画；BRACKETED = 包装模型在世界里只画支架（传动轴/齿轮），轴和齿轮由渲染器画\n"
            "# 一部分状态不画的（皮带、滑动门）只把那些状态换成了 air。\n# 名字 形状 原来的方块状态（模型名已换成咱们的；渲染器、物品、粒子用）\n")
    for n, sh, st in dynamic: f.write(f"{n} {sh} {st}\n")
with open(f"{OUT}/名字对照.txt", "w", encoding="utf8") as f:
    for k, v in NAME.items(): f.write(f"{k} {v}\n")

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
    add(VJAR); add(NEO); add(JAR)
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
btags_all = resolve(tag_sources("block"), have_blocks | {NAME[b["id"]] for b in blocks})

# ---------------- 方块（world/data/create.bin，同 tech.bin）----------------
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
def cls_chain(classes):
    out = []
    for c in classes:
        short = c.split(".")[-1]
        if re.search(r"\$\d+$", short): continue
        short = short.split("$")[-1]
        if c.startswith("net.minecraft."): short = {"BushBlock": "VegetationBlock", "FarmBlock": "FarmlandBlock"}.get(short, short)
        out.append(short if c.startswith("net.minecraft.") else CLS + short)
    return ">".join(out)
out = bytearray()
def w(f, *a): out.extend(struct.pack("<" + f, *a))
def s(t): t = t.encode(); w("H", len(t)); out.extend(t)
tabs = list(facts["tabs"])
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
    n = NAME[b["id"]]
    s(n); z, e = name_of(b["id"]); s(z or e); s(e)
    s(cls_chain(b["classes"]))
    like = b["sound"].replace("minecraft:", ""); like = SOUND_FIX.get(like, like)
    if like not in have_blocks: print("声音没有对应方块：", b["id"], like); like = "iron_block"
    s(like)
    vals = []
    w("B", len(b["properties"]))
    for p in b["properties"]:
        d = b["default"][p["name"]]; v = [d] + [x for x in p["values"] if x != d]
        vals.append((p["name"], v)); s(p["name"])
        if len(v) < 256: w("B", len(v))
        else: w("BH", 0, len(v))
        for x in v: s(x)
    w("fB3f", b["destroy_time"], b["requires_tool"], b["friction"], b["speed_factor"], b["jump_factor"])
    own = sorted(t for t, l in btags_all.items() if n in l)
    w("H", len(own)); [s(t) for t in own]
    ent = b["block_entity"] != ""
    w("B", 3 if ent and b["push_reaction"] == "NORMAL" else PUSH[b["push_reaction"]]); s(b["instrument"]); w("f", b["explosion_resistance"])
    w("BBB", 1 if b["offset"] else 0, 0, 0)
    byprops = {tuple(sorted(x["props"].items())): x for x in b["states"]}
    def each(i, cur):
        if i == len(vals): yield dict(cur); return
        for v in vals[i][1]: yield from each(i + 1, cur + [(vals[i][0], v)])
    for st in each(0, []):
        x = byprops[tuple(sorted(st.items()))]; total += 1
        col, outl = clip(x["collision"]), x["outline"]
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
        w("HHBBIB6BI", shape(col), shape(outl), x["light"], 15 if solid else 1 if wet or full else 0, fl, 1 if wet else 0, *occ, sturdy(col))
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
    w("BHB", c.get("minecraft:max_stack_size", 64), min(c.get("minecraft:max_damage", 0), 65535), tab_of.get(rid, 0))
open(f"{OUT}/world/data/create.bin", "wb").write(out)
print("页签", len(tabs), "方块", len(blocks), "状态", total, "外形", len(shapes), "物品", len(order), "字节", len(out))
print("和别的物品共用方块、只能当普通物品的：", plain)
