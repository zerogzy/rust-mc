# 把 来源/模型 里的模型代码和 来源/皮肤 的贴图压成引擎用的 mobs.bin（骨骼 + 烘好的顶点 + 动作姿势）和 mobs.png（图集），
# 顺便做出 来源/物品 里那些物品的外观文件。用法：python -I 导出.py
# 不会动的零件直接烘进离它最近的、会动的那根骨头里，一只动物只剩十几根骨头要算。
import re, os, math, struct, json, colorsys
from PIL import Image
os.chdir(os.path.dirname(os.path.abspath(__file__)))
OUT = "../../crates/client/data"
ITEMS = "../../crates/assets/data"
# Better Animal Models 是模组：零件和姿势原样写成文本，由模组自己搭（贴图直接放在模组的 assets/ 里，不进图集）
MOD = "../../mods/betteranimalmodels/data/models.txt"
MOD_MODELS = ["Cow", "Pig", "Sheep", "Chicken", "Wolf", "Fox", "Cat"]

# 名字: (文件, 取哪个函数, 会动的零件, 会藏起来的零件)
Q = "lLeg01 lArm01 rLeg01 rArm01"
H = "lHindLeg01 lForeleg01 rHindLeg01 rForeleg01"
WING = "lWing01 rWing01 lLeg01 rLeg01"
MODELS = {
    "badger": ("ModelBadger", "createBodyLayer", Q, ""),
    "boar": ("ModelBoar", "createBodyLayer", f"head {Q}", ""),
    "blackbear": ("ModelBlackBear", "createBodyLayer", f"chest neck head lowerJaw {Q}", "upperTeeth"),
    "brownbear": ("ModelBrownBear", "createBodyLayer", f"chest neck head lowerJaw {Q}", "upperTeeth"),
    "deer": ("ModelDeer", "createBodyLayer", f"chest neck head lowerJaw {H}", ""),
    "reindeer": ("ModelReindeer", "createBodyLayer", f"body lowerNeck snout lowerJawBack {H}", ""),
    "blackbuck": ("ModelGazelle", "createBlackbuck", f"chest neck head lowerJaw tail {H}", ""),
    "chinkara": ("ModelGazelle", "createChinkara", f"chest neck head lowerJaw tail {H}", ""),
    "erlanger": ("ModelGazelle", "createErlanger", f"chest neck head lowerJaw tail {H}", ""),
    "springbok": ("ModelGazelle", "createSpringbok", f"chest neck head lowerJaw tail {H}", ""),
    "feralwolf": ("ModelFeralWolf", "createBodyLayer", f"head tail01 {H}", ""),
    "coyote": ("ModelCoyote", "createBodyLayer", "body head tail01 lowerJaw lHindLeg01 lArm01 rHindLeg01 rArm01 lForePaw rForePaw", "rUpperFang_r1 lUpperFang_r1"),
    "squirrel": ("ModelSquirrel", "createBodyLayer", "lowerBody head tail01 lLeg01 lArm rLeg01 rArm", ""),
    "pheasant": ("ModelPheasant", "createBodyLayer", f"neck01 {WING}", "lWingFeathers rWingFeathers"),
    "turkey": ("ModelTurkey", "createBodyLayer", f"neck head {WING}", "lWingFeathers rWingFeathers"),
    # 农夫琐事2（tools\\农夫导出 先跑一遍）
    "rat": ("ModelRat", "createBodyLayer", "rat head mouth main_body front_legs left_legs left_leg right_leg tail", ""),
    "sparrow": ("ModelSparrow", "createBodyLayer", "bird body head tail left_wing right_wing left_leg right_leg", ""),
    "scarecrow": ("ModelScarecrow", "createBodyLayer", "scarecrow", ""),
}

def num(s): return float(s.strip().rstrip("Ff"))
def mat(r, p):
    """Rz·Ry·Rx，再平移（原版 ModelPart.translateAndRotate）"""
    cx, sx, cy, sy, cz, sz = [f(a) for a in r for f in (math.cos, math.sin)]
    return [[cz*cy, cz*sy*sx - sz*cx, cz*sy*cx + sz*sx, p[0]], [sz*cy, sz*sy*sx + cz*cx, sz*sy*cx - cz*sx, p[1]], [-sy, cy*sx, cy*cx, p[2]]]
def mul(a, b): return [[sum(a[i][k]*b[k][j] for k in range(3)) + (a[i][3] if j == 3 else 0) for j in range(4)] for i in range(3)]
def apply(m, v, w): return [sum(m[i][k]*v[k] for k in range(3)) + m[i][3]*w for i in range(3)]
I = mat((0, 0, 0), (0, 0, 0))

def body(src, fn):
    s = src[src.index(f"LayerDefinition {fn}("):]
    return s[:s.index("LayerDefinition.create(")]

def parts(code):
    r, var = [], {}
    var[re.search(r"PartDefinition (\w+) = \w+\.getRoot", code)[1]] = None
    for m in re.finditer(r"PartDefinition (\w+) = (\w+)\.addOrReplaceChild\(\"(\w+)\", (.*?), PartPose\.(offset|offsetAndRotation)\((.*?)\)\);", code, re.S):
        v, parent, name, cubes, _, pose = m.groups()
        p = [num(x) for x in pose.split(",")] + [0.0]*3
        u = (0, 0); mir = False; boxes = []
        for c in re.finditer(r"\.(texOffs|mirror|addBox)\(((?:[^()]|\([^()]*\))*)\)", cubes):
            a = c[2]
            if c[1] == "texOffs": u = [int(x) for x in a.split(",")]
            elif c[1] == "mirror": mir = a.strip() != "false"
            else:
                g = re.search(r"new CubeDeformation\((.*?)\)", a)
                d = [num(x) for x in re.sub(r",\s*new CubeDeformation\(.*", "", a).split(",")]
                boxes.append((d[:3], d[3:6], num(g[1]) if g else 0.0, tuple(u), mir))
        var[v] = name
        r.append(dict(name=name, parent=var[parent], pivot=p[:3], rot=p[3:6], boxes=boxes))
    assert len(r) == code.count("addOrReplaceChild"), (len(r), code.count("addOrReplaceChild"))
    assert sum(len(p["boxes"]) for p in r) == code.count("addBox(")
    return r

def cube(b):
    (x, y, z), (w, h, d), g, (u, v), mir = b
    x0, y0, z0, x1, y1, z1 = x-g, y-g, z-g, x+w+g, y+h+g, z+d+g
    if mir: x0, x1 = x1, x0
    c = [(x1, y0, z0), (x1, y1, z0), (x0, y1, z0), (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1), (x0, y0, z0)]
    a = [u, u+d, u+d+w, u+d+w+w, u+d+w+d, u+d+w+d+w]; t = [v, v+d, v+d+h]
    F = [((4, 3, 7, 0), a[1], t[0], a[2], t[1], (0, -1, 0)), ((1, 2, 6, 5), a[2], t[1], a[3], t[0], (0, 1, 0)), ((7, 3, 6, 2), a[0], t[1], a[1], t[2], (-1, 0, 0)),
         ((0, 7, 2, 1), a[1], t[1], a[2], t[2], (0, 0, -1)), ((4, 0, 1, 5), a[2], t[1], a[4], t[2], (1, 0, 0)), ((3, 4, 5, 6), a[4], t[1], a[5], t[2], (0, 0, 1))]
    for q, u1, v1, u2, v2, n in F:
        p = [c[i] for i in q]
        # 薄片（某一维是 0）的侧面没有面积，不要
        e = lambda i, j: [p[j][k]-p[i][k] for k in range(3)]
        A, B = e(0, 1), e(1, 2)
        cr = [A[1]*B[2]-A[2]*B[1], A[2]*B[0]-A[0]*B[2], A[0]*B[1]-A[1]*B[0]]
        if sum(k*k for k in cr) < 1e-9: continue
        uv = [(u2, v1), (u1, v1), (u1, v2), (u2, v2)]
        yield p, uv, ((-n[0] if mir else n[0]), n[1], n[2])

ROT = re.compile(r"setRotat(?:e|ion)Angle(Deg)?\((?:this\.)?(\w+), ([^,()]+), ([^,()]+), ([^,()]+)\);|(?:this\.)?(\w+)\.([xyz])Rot = (-?[\d.]+)F?;")
def pose(text):
    r = {}
    for m in ROT.finditer(text):
        if m[2]:
            k = math.pi/180 if m[1] else 1
            r[m[2]] = [num(m[i])*k for i in (3, 4, 5)]
        else: r.setdefault(m[6], [None]*3)["xyz".index(m[7])] = num(m[8])
    return r
def between(s, a, b):
    i = s.index(a) + len(a)
    return s[i:s.index(b, i)]
def poses(name, s):
    if "void setupAnim(" not in s: return {}
    a = s[s.index("void setupAnim("):]
    if name in ("wolf", "feralwolf"):
        x = between(a, "isInSittingPose()) {\n", "if (!sit)")
        i = x.index("} else {")
        return {"stand": pose(x[i:]), "sit": pose(x[:i])}
    if name == "cat":
        return {"stand": pose(between(a, "{", "this.headPitch(")), "lie": pose(between(a, "isLying()) {", "} else if")), "sit": pose(between(a, "cat.isInSittingPose()) {", "} else {"))}
    if name == "fox":
        return {"stand": pose(between(a, "{", "this.lHindLeg01.xRot")), "sleep": pose(between(a, "if(fox.isSleeping()) {", "this.head.xRot = 0.0F")), "sit": pose(between(a, "if(fox.isSitting()) {", "this.head.xRot -="))}
    if name == "coyote":
        return {"stand": pose(between(a, "void resetSitPose() {", "}")), "sit": pose(between(a, "void sitPose() {", "}"))}
    if name == "turkey":
        return {"stand": pose(between(a, "isTailUp()) {", "ageInTicks > 0").split("} else {")[1]), "fan": pose(between(a, "isTailUp()) {", "} else {"))}
    return {}

out = bytearray()
def s8(t): out.append(len(t)); out.extend(t.encode())
def f32(*v): out.extend(struct.pack(f"<{len(v)}f", *v))
def u16(v): out.extend(struct.pack("<H", v))

# ---- 皮肤图集 ----
skins = []
for f in sorted(os.listdir("来源/皮肤")):
    skins.append((f[:-4], Image.open("来源/皮肤/" + f).convert("RGBA")))
skins.sort(key=lambda s: (-s[1].height, -s[1].width, s[0]))
W = 1024
x = y = row = 0; at = []
for n, im in skins:
    if x + im.width > W: x, y, row = 0, y + row, 0
    at.append((n, x, y, im.width, im.height)); x += im.width; row = max(row, im.height)
HT = y + row
atlas = Image.new("RGBA", (W, HT))
for (n, x, y, w, h), (_, im) in zip(at, skins): atlas.paste(im, (x, y))
os.makedirs(OUT, exist_ok=True)
atlas.save(OUT + "/mobs.png", optimize=True)
u16(len(at))
for n, x, y, w, h in at: s8(n); u16(x); u16(y); u16(w); u16(h)

def load(name, file, fn):
    """零件（转角是站着的）、按名字查的零件、别的姿势、源码"""
    src = open(f"来源/模型/{file}.java", encoding="utf8").read()
    ps = parts(body(src, fn))
    idx = {p["name"]: p for p in ps}
    assert len(idx) == len(ps), (name, "零件重名")
    po = poses(name, src)
    stand = po.pop("stand", {})
    for k, v in stand.items():
        if k not in idx: print(name, "没有零件", k); continue
        idx[k]["rot"] = [a if b is None else b for a, b in zip(idx[k]["rot"], v)]
    return ps, idx, po, src

# ---- Better Animal Models 的模型 ----
def words(*v): return " ".join(x if isinstance(x, str) else f"{x:.9g}" for x in v)
lines = ["# tools/生物导出/导出.py 从 ModelNew*.java 生成，不要手改；格式见 src/model.rs"]
for n in MOD_MODELS:
    name = n.lower()
    ps, idx, po, src = load(name, "ModelNew" + n, "createBodyLayer")
    tex = re.search(r"LayerDefinition\.create\(\w+, (\d+), (\d+)\)", src)
    lines.append(words("layer", name, tex[1], tex[2]))
    for p in ps:
        lines.append(words("part", p["name"], p["parent"] or "-", *p["pivot"], *p["rot"]))
        for (o, s, g, uv, mir) in p["boxes"]: lines.append(words("box", *uv, *o, *s, g, int(mir)))
    for pose_name, turns in po.items():
        lines.append(words("pose", pose_name))
        for k, r in turns.items():
            lines.append(words("rot", k, *[a if b is None else b for a, b in zip(idx[k]["rot"], r)]))
open(MOD, "w", encoding="utf8", newline="\n").write("\n".join(lines) + "\n")
print("模组的模型", len(MOD_MODELS), "行", len(lines))

u16(len(MODELS))
tot = [0, 0]
for name, (file, fn, moving, hidden) in MODELS.items():
    ps, idx, po, src = load(name, file, fn)
    move = set(moving.split()) | set(hidden.split())
    for v in po.values():
        for k, r in v.items():
            r[:] = [a if b is None else b for a, b in zip(idx[k]["rot"], r)]
            if max(abs(a-b) for a, b in zip(r, idx[k]["rot"])) > 1e-4: move.add(k)
    assert move <= set(idx), (name, move - set(idx))
    bones, verts, where = [("root", -1, I, [0, 0, 0])], [[]], {None: (0, I)}
    for p in ps:
        b, m = where[p["parent"]]
        if p["name"] in move:
            bones.append((p["name"], b, mul(m, mat((0, 0, 0), p["pivot"])), p["rot"]))
            verts.append([])
            where[p["name"]] = b, m = len(bones) - 1, I
        else:
            m = mul(m, mat(p["rot"], p["pivot"]))
            where[p["name"]] = b, m
        for c in p["boxes"]:
            for q, uv, n in cube(c): verts[b].append(([apply(m, v, 1) for v in q], uv, apply(m, n, 0)))
    s8(name)
    out.append(len(bones))
    for n, par, m, r in bones:
        s8(n); out.append(par & 255); f32(*[v for row in m for v in row]); f32(*r)
    out.append(len(po))
    bi = {b[0]: i for i, b in enumerate(bones)}
    for n, v in po.items():
        l = [(bi[k], r) for k, r in v.items() if k in bi]
        s8(n); out.append(len(l))
        for k, r in l: out.append(k); f32(*r)
    quads = [(b, q) for b in range(len(bones)) for q in verts[b]]
    u16(len(quads))
    for b, (q, uv, n) in quads:
        for v, t in zip(q, uv):
            f32(*v, *t); out.extend(struct.pack("<4b", *[round(k*127) for k in n], b))
    tot[0] += len(bones); tot[1] += len(quads)
    print(name, "零件", len(ps), "骨头", len(bones), "面", len(quads))
open(OUT + "/mobs.bin", "wb").write(out)
print("骨头", tot[0], "面", tot[1], "字节", len(out), "图集", W, HT)

# ---- 物品外观（叠在 jar 上的文件） ----
files = {}
def flat(n):
    files[f"items/{n}.json"] = json.dumps({"model": {"type": "model", "model": f"item/{n}"}}).encode()
    files[f"models/item/{n}.json"] = json.dumps({"parent": "item/generated", "textures": {"layer0": f"item/{n}"}}).encode()
def png(im):
    import io
    b = io.BytesIO(); im.save(b, "PNG", optimize=True); return b.getvalue()
for f in sorted(os.listdir("来源/物品")):
    if f.endswith(".png") and "block" not in f:
        flat(f[:-4]); files[f"textures/item/{f}"] = open("来源/物品/" + f, "rb").read()
for k in ("raw", "cooked"):
    j = json.load(open(f"来源/物品/turkey_whole_{k}.json", encoding="utf8"))
    j["textures"] = {"particle": f"item/turkey_{k}"}
    files[f"models/item/turkey_{k}.json"] = json.dumps(j).encode()
    files[f"items/turkey_{k}.json"] = json.dumps({"model": {"type": "model", "model": f"item/turkey_{k}"}}).encode()
    files[f"textures/item/turkey_{k}.png"] = open(f"来源/物品/turkey_block_whole_{k}.png", "rb").read()
# 刷怪蛋：自己画的蛋形，底色 + 斑点用模组给的两种颜色
EGG = {"pheasant": (0x8e6b0b, 0xd8af3c), "squirrel": (0x89806f, 0xb2a489), "badger": (0x0c0c0c, 0xd3d3d3), "turkey": (0x857445, 0x5099ba), "brownbear": (0x4F2900, 0x8E500E),
       "blackbear": (0x000000, 0x333333), "deer": (0x8e510b, 0xc6863b), "feralwolf": (0xbababa, 0x232323), "coyote": (0x866a31, 0xb69762), "reindeer": (0x8e510b, 0x017700),
       "boar": (0x3d3c3b, 0xbca895), "gazelle": (0x593306, 0xedc391)}
ROW = {1: (6, 9), 2: (5, 10), 3: (4, 11), 4: (4, 11), 5: (3, 12), 6: (3, 12), 7: (2, 13), 8: (2, 13), 9: (2, 13), 10: (2, 13), 11: (2, 13), 12: (3, 12), 13: (4, 11), 14: (6, 9)}
SPOT = {(6, 3), (7, 3), (6, 4), (9, 5), (10, 5), (10, 6), (4, 7), (5, 7), (4, 8), (5, 8), (8, 9), (9, 9), (8, 10), (9, 10), (12, 8), (12, 9), (4, 12), (5, 12), (10, 12), (11, 12), (7, 13)}
for n, (a, b) in EGG.items():
    im = Image.new("RGBA", (16, 16))
    for y, (x0, x1) in ROW.items():
        for x in range(x0, x1+1):
            c = b if (x, y) in SPOT else a
            c = [c >> 16 & 255, c >> 8 & 255, c & 255]
            edge = x in (x0, x1) or y in (1, 14)
            k = 0.62 if edge else 1.15 if x + y < 11 else 0.85 if x + y > 20 else 1.0
            im.putpixel((x, y), tuple(min(255, int(v*k + (10 if not edge else 0))) for v in c) + (255,))
    flat(n + "_spawn_egg"); files[f"textures/item/{n}_spawn_egg.png"] = png(im)
os.makedirs(ITEMS, exist_ok=True)
o = bytearray(struct.pack("<H", len(files)))
for k, v in files.items(): o += struct.pack("<H", len(k)) + k.encode() + struct.pack("<I", len(v)) + v
open(ITEMS + "/extra.bin", "wb").write(o)
print("物品文件", len(files), "字节", len(o))
