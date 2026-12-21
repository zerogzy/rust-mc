# 三个材质包 → assets/data/packs.bin（叠在 jar 上，直接替换原版的文件；格式同 extra.bin）
# 用法：python -I 导出.py <资源库目录>（里面有 wild_vanilla、fresh_ores、saturated_grass 的 原始文件\*.zip）
# - Saturated Grass 1.2：草的色图。
# - Wild Vanilla 1.0：花草的立体模型、随机朝向/变体，标题画面全景图。
# - Fresh Ores and Ingots：矿物、锭的新图标，手上和地上用 3D 模型（respackopts 的默认设置：
#   ground 开、itemFrames 关、gui 关、Outlines 开）。改名彩蛋（nameable_variants、展示柜）用户定了不做。
#   polytone 的紫水晶半透明不搬（原版紫水晶贴图没有半透明像素，没区别）；着色器的发光像素在引擎 entity.wgsl 里照做。
# 三个包授权不明：只自己用。以后 Conquest 的叠加包排在这个后面，冲突的以 Conquest 为准。
import io, json, os, struct, sys, zipfile
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.abspath(__file__)))
OUT = "../../engine/crates/assets/data/packs.bin"
JAR = os.path.expandvars(r"%USERPROFILE%/horizon-tools/minecraft-26.3/versions/26.3/26.3.jar")
P = "assets/minecraft/"
files = {}

def pack(name):
    d = f"{SRC}/{name}/原始文件"
    return zipfile.ZipFile(os.path.join(d, os.listdir(d)[0]))

def js(b):
    return json.loads(b.decode("utf-8-sig"))

def put(k, b):
    if k.endswith(".json"):
        b = json.dumps(js(b) if isinstance(b, bytes) else b, separators=(",", ":"), ensure_ascii=False).encode()
    files[k] = b

# ---- Saturated Grass ----
z = pack("saturated_grass")
put("textures/colormap/grass.png", z.read(P + "textures/colormap/grass.png"))

# ---- Wild Vanilla ----
z = pack("wild_vanilla")
for n in z.namelist():
    if not n.startswith(P) or n.endswith("/"):
        continue
    k = n[len(P):]
    if k == "blockstates/grass.json":  # 1.20.3 以前的名字，26.3 没有这个方块
        continue
    if k.startswith("models/") and not k.endswith(".json"):  # Blockbench 工程、放错地方的图
        continue
    if k == "models/block/rose_bush.json":  # 原包里没用到、贴图路径也是坏的
        continue
    put(k, z.read(n))

jar = zipfile.ZipFile(JAR)
jn = set(jar.namelist())

# ---- Fresh Ores and Ingots ----
z = pack("fresh_ores")
names = set(z.namelist())

def plain(m):
    """去掉改名彩蛋：custom_name 的 select 直接换成它的默认分支。"""
    if isinstance(m, dict):
        if m.get("type", "").endswith("select") and m.get("property", "").endswith("component"):
            return plain(m["fallback"])
        return {k: plain(v) for k, v in m.items()}
    if isinstance(m, list):
        return [plain(v) for v in m]
    return m

for n in sorted(names):
    if not n.startswith(P) or n.endswith("/") or n.endswith(".rpo"):
        continue
    k = n[len(P):]
    if k.startswith("items/alt/") or "nameable_variants" in k or k.startswith("models/item/no_outline/") or k.startswith("polytone/"):
        continue
    if k.startswith("items/"):
        # 默认设置命中第 1 个（ground 开、itemFrames 关、gui 关）
        item = k[len("items/"):-len(".json")]
        if P + k not in jn:  # 别的版本才有的东西（冰晶、冰锥）
            continue
        put(k, plain(js(z.read(f"{P}items/alt/{item}/{item}1.json"))))
        continue
    put(k, z.read(n))

# ---- 检查：模型引用的贴图 / 父模型在包里或 jar 里都找得到 ----
have = lambda p: p in files or P + p in jn
strip = lambda s: s.split(":")[-1]
bad = []
for k, b in files.items():
    if k.startswith("models/") and k.endswith(".json"):
        m = json.loads(b)
        par = m.get("parent")
        if par and not strip(par).startswith("builtin/") and not have(f"models/{strip(par)}.json"):
            bad.append((k, par))
        for t in m.get("textures", {}).values():
            if not t.startswith("#") and not have(f"textures/{strip(t)}.png"):
                bad.append((k, t))
    if k.startswith("items/"):
        def walk(m):
            if isinstance(m, dict):
                if m.get("type", "").endswith("model") and "model" in m and not have(f"models/{strip(m['model'])}.json"):
                    bad.append((k, m["model"]))
                for v in m.values():
                    walk(v)
            elif isinstance(m, list):
                for v in m:
                    walk(v)
        walk(json.loads(b))
for b in bad:
    print("找不到", b)

with open(OUT, "wb") as f:
    f.write(struct.pack("<H", len(files)))
    for k in sorted(files):
        kb = k.encode()
        f.write(struct.pack("<H", len(kb)) + kb + struct.pack("<I", len(files[k])) + files[k])
print(len(files), "个文件", os.path.getsize(OUT), "字节")
