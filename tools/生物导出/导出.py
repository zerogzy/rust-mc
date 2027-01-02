# 把 来源/模型 里的模型代码（Better Animal Models、Better Animals Plus）的零件和姿势原样写成文本，由模组自己搭（贴图直接放在模组的 assets/ 里）。
# 顺便画出 Better Animals Plus 的刷怪蛋图。用法：python -I 导出.py
# 农夫琐事2 的老鼠、麻雀、稻草人在 mods/farmers_dislikes/tools/模型.py。
import re, os, math
from PIL import Image
os.chdir(os.path.dirname(os.path.abspath(__file__)))
PLUS = "../../mods/betteranimalsplus"
# 模组: (写到哪, [(名字, 文件, 取哪个函数)])
MODS = {
    "betteranimalmodels": ("../../mods/betteranimalmodels/data/models.txt", [(n.lower(), "ModelNew" + n, "createBodyLayer") for n in ("Cow", "Pig", "Sheep", "Chicken", "Wolf", "Fox", "Cat")]),
    "betteranimalsplus": (PLUS + "/data/models.txt",
        [(n.lower(), "Model" + n, "createBodyLayer") for n in ("Badger", "Boar", "BlackBear", "BrownBear", "Deer", "Reindeer", "FeralWolf", "Coyote", "Squirrel", "Pheasant", "Turkey")]
        + [(n.lower(), "ModelGazelle", "create" + n) for n in ("Blackbuck", "Chinkara", "Erlanger", "Springbok")]),
}

def num(s): return float(s.strip().rstrip("Ff"))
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

# ---- 模组的模型 ----
def words(*v): return " ".join(x if isinstance(x, str) else f"{x:.9g}" for x in v)
for path, models in MODS.values():
    lines = ["# tools/生物导出/导出.py 从 Model*.java 生成，不要手改；格式见 src/model.rs"]
    for name, file, fn in models:
        ps, idx, po, src = load(name, file, fn)
        tex = re.compile(r"LayerDefinition\.create\(\w+, (\d+), (\d+)\)").search(src, src.index(f"LayerDefinition {fn}("))
        lines.append(words("layer", name, tex[1], tex[2]))
        for p in ps:
            lines.append(words("part", p["name"], p["parent"] or "-", *p["pivot"], *p["rot"]))
            for (o, s, g, uv, mir) in p["boxes"]: lines.append(words("box", *uv, *o, *s, g, int(mir)))
        for pose_name, turns in po.items():
            lines.append(words("pose", pose_name))
            for k, r in turns.items():
                lines.append(words("rot", k, *[a if b is None else b for a, b in zip(idx[k]["rot"], r)]))
    open(path, "w", encoding="utf8", newline="\n").write("\n".join(lines) + "\n")
    print("模组的模型", len(models), "行", len(lines))

# ---- Better Animals Plus 的刷怪蛋：自己画的蛋形，底色 + 斑点用模组给的两种颜色 ----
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
    im.save(f"{PLUS}/assets/betteranimalsplus/textures/item/{n}_spawn_egg.png", "PNG", optimize=True)
