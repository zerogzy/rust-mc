# 农夫琐事2 的素材 → 引擎用的文件。用法：python -I 导出.py <资源库\farmers_dislikes>，然后再跑 ..\生物导出\导出.py。
# - assets/data/farm.bin：方块状态、模型、贴图、声音（叠在 jar 上的文件，格式同 extra.bin）
# - 生物导出/来源：老鼠、麻雀、稻草人的模型代码和皮肤
# - client/src/clips.rs：老鼠、麻雀的动作关键帧
# 模组作者 Eugene，保留所有权利：只自己用，发布前必须拿到授权或换掉。
import io, json, os, re, struct, sys
from PIL import Image
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.abspath(__file__)))
ENG = "../../engine/crates"
A = SRC + "/资源/assets/farmers_dislikes"
J = SRC + "/反编译源码/cn/eugene/farmersdislikes"
files = {}
def text(p): return open(p, encoding="utf8").read()
def clean(s):
    s = s.replace("farmers_dislikes:block/spruce_trapdoor", "minecraft:block/spruce_trapdoor")
    return json.dumps(json.loads(s.replace("farmers_dislikes:", "minecraft:")), separators=(",", ":")).encode()
BLOCKS = ["bee_feeder", "chicken_cage", "dung_block", "fern_weeds", "laid_chicken_egg", "placed_bucket", "short_weeds", "trough"]
used = set()
def model(n):
    n = n.removeprefix("minecraft:")
    p = f"{A}/models/{n}.json"
    if n in used or not os.path.exists(p): return
    used.add(n)
    b = clean(text(p)); files[f"models/{n}.json"] = b
    j = json.loads(b)
    if j.get("parent"): model(j["parent"])
    for t in (j.get("textures") or {}).values():
        t = (t if isinstance(t, str) else t.get("sprite", "")).removeprefix("minecraft:")
        q = f"{A}/textures/{t}.png"
        if os.path.exists(q) and not t.endswith("spruce_trapdoor"): files[f"textures/{t}.png"] = open(q, "rb").read()
def refs(v):
    if isinstance(v, dict):
        if isinstance(v.get("model"), str): yield v["model"]
        for x in v.values(): yield from refs(x)
    elif isinstance(v, list):
        for x in v: yield from refs(x)
for b in BLOCKS:
    s = json.loads(clean(text(f"{A}/blockstates/{b}.json")))
    if b == "placed_bucket":  # 没有的桶不要
        s["variants"] = {k: v for k, v in s["variants"].items() if re.match(r"content=(empty|milk|water|lava|powder_snow),", k)}
    files[f"blockstates/{b}.json"] = json.dumps(s, separators=(",", ":")).encode()
    for m in refs(s): model(m)
def item(n, m=None, tint=None):
    d = {"type": "model", "model": f"item/{m or n}"}
    if tint is not None: d["tints"] = [{"type": "constant", "value": tint}]
    files[f"items/{n}.json"] = json.dumps({"model": d}).encode()
    model(f"item/{m or n}")
for n in ["chicken_cage", "dung_block", "trough", "mature_compost", "truffle", "fried_egg", "shepherd_staff", "scarecrow", "wooden_sickle", "stone_sickle", "copper_sickle", "iron_sickle", "golden_sickle", "diamond_sickle"]: item(n)
files["items/bee_feeder.json"] = b'{"model":{"type":"model","model":"block/bee_feeder_0"}}'
item("milk_bottle", tint=15658718)
item("water_bottle", "milk_bottle", 0x385DC6)
# 模组没给糖浆上色，看着和奶瓶一样，这里上个糖色
item("sugar_syrup", tint=0xE8A83A)
for k in ("rat", "sparrow"):
    n = k + "_spawn_egg"; item(n)
# 没装满的桶：手里拿的就是地上那个桶的模型
for c in ("milk", "water"):
    d = json.loads(text(f"{A}/models/item/partial_{c}_bucket.json"))["display"]
    for l in (1, 2):
        n = f"partial_{c}_bucket_{l}"
        files[f"items/{n}.json"] = json.dumps({"model": {"type": "model", "model": f"item/{n}"}}).encode()
        files[f"models/item/{n}.json"] = json.dumps({"parent": f"block/placed_bucket_{c}_{l}", "display": d}).encode()
files["textures/gui/container/chicken_cage.png"] = open(A + "/textures/gui/container/chicken_cage.png", "rb").read()
files["textures/block/bucket_milk.png"] = open(A + "/textures/block/bucket_milk.png", "rb").read()
for f in os.listdir(A + "/sounds"): files["sounds/" + f] = open(A + "/sounds/" + f, "rb").read()
files["farm_sounds.json"] = text(A + "/sounds.json").replace("farmers_dislikes:", "").encode()
miss = {t for n, b in files.items() if n.startswith("models/") for t in re.findall(rb'minecraft:([a-z_]+/[a-z0-9_/]+)', b)}
print("引用到 jar 里的：", sorted(x.decode() for x in miss if f"textures/{x.decode()}.png" not in files and f"models/{x.decode()}.json" not in files))
o = bytearray(struct.pack("<H", len(files)))
for k, v in files.items(): o += struct.pack("<H", len(k)) + k.encode() + struct.pack("<I", len(v)) + v
open(ENG + "/assets/data/farm.bin", "wb").write(o)
print("文件", len(files), "字节", len(o))

# ---- 生物模型：改写成 生物导出 认得的写法 ----
for n in ("Rat", "Scarecrow", "Sparrow"):
    s = text(f"{J}/client/model/{n}Model.java")
    s = s[s.index("createBodyLayer"):s.index("LayerDefinition.create(")]
    s = re.sub(r"\s+", " ", s)
    s = s.replace("PartPose.ZERO", "PartPose.offset(0.0F, 0.0F, 0.0F)").replace("CubeDeformation.NONE", "new CubeDeformation(0.0F)")
    s = s.replace("(float) Math.PI", "3.1415927F").replace("(float) -Math.PI", "-3.1415927F").replace("(float)Math.PI", "3.1415927F").replace("(float)-Math.PI", "-3.1415927F")
    s = re.sub(r"\.addOrReplaceChild\( ?", ".addOrReplaceChild(", s).replace(" .texOffs", ".texOffs").replace(" .addBox", ".addBox")
    s = re.sub(r"(PartPose\.\w+\([^)]*\)) ?\);", r"\1);", s)
    k = [0]
    def name(m): k[0] += 1; return f"{m[1]}PartDefinition unused{k[0]} = {m[2]}.addOrReplaceChild("
    s = re.sub(r"([;{] )(\w+)\.addOrReplaceChild\(", name, s)
    if n == "Rat": s = s.replace('"root"', '"rat"')
    s = s.replace("; ", ";\n    ")
    head = s[s.index("PartDefinition"):]
    open(f"../生物导出/来源/模型/Model{n}.java", "w", encoding="utf8").write(f"// 农夫琐事2（Eugene，保留所有权利）\npublic static LayerDefinition createBodyLayer() {{\n    MeshDefinition mesh = new MeshDefinition();\n    {head}LayerDefinition.create(mesh, 64, 64);\n}}\n")
    Image.open(f"{A}/textures/entity/{n.lower()}.png").convert("RGBA").save(f"../生物导出/来源/皮肤/{n.lower()}.png")

# ---- 动作 ----
out = ["//! 老鼠、麻雀的动作关键帧（工具\\农夫导出 从农夫琐事2 生成，别手改）。", "", "use crate::mobs::{Clip, Track};", ""]
for f in ("Rat", "Sparrow"):
    s = text(f"{J}/client/animation/{f}Animations.java")
    for d in re.split(r"public static final AnimationDefinition ", s)[1:]:
        n = f"{f}_{d.split(' ')[0]}".upper()
        out.append("#[rustfmt::skip]")
        out.append(f"pub static {n}: Clip = Clip {{\n    len: {float(re.search(r'withLength\(([\d.]+)F', d)[1])},\n    tracks: &[")
        for a in re.split(r"\.addAnimation\(", d)[1:]:
            b = re.search(r'"(\w+)"', a)[1]; b = "rat" if b == "root" else b
            t = re.search(r"Targets\.(\w+)", a)[1] == "POSITION"
            ks = re.findall(r"Keyframe\(([\d.]+)F, KeyframeAnimations\.\w+\(([^)]*)\), (?:\w+\.)?(\w+)", a)
            assert ks and len({k[2] for k in ks}) == 1
            vs = ", ".join(f"({float(k[0])}, [{', '.join(str(float(x.strip().rstrip('FD'))) for x in k[1].split(','))}])" for k in ks)
            out.append(f'        Track {{ bone: "{b}", shift: {str(t).lower()}, smooth: {str(ks[0][2] == "CATMULLROM").lower()}, keys: &[{vs}] }},')
        out.append("    ],\n};\n")
open(ENG + "/client/src/clips.rs", "w", encoding="utf8", newline="\n").write("\n".join(out))
