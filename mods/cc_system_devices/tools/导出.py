# 系统电脑（cc_sable_control 0.3.0-rc.7 里的 cc_system_devices，样子用 CC: Tweaked 1.120.2 的高级电脑）的素材 → mods/cc_system_devices。
# 用法：python -I -X utf8 导出.py <资源库>（里面有 cc_sable_control/资源/、cc_tweaked/原始文件/*.jar）
# - assets/：方块状态、模型、贴图、字体、文字，命名空间照原来的两个模组；data/：配方、掉落；src/resources.in：打包清单
# - 电脑里的 ROM 在 mods/cc_system_devices/computer/rom，不归这里管
import glob, json, os, re, shutil, sys, zipfile
LIB = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.realpath(__file__)))
# 下文会清空旧资源，拒绝在脱离所属模组的副本里运行。
if os.path.basename(os.path.dirname(os.getcwd())) != "cc_system_devices" or not os.path.isfile("../Cargo.toml"):
    sys.exit("导出脚本不在 cc_system_devices 模组目录下")
MOD = ".."
CC, SYS = "computercraft", "cc_system_devices"
JAR = zipfile.ZipFile(glob.glob(f"{LIB}/cc_tweaked/原始文件/cc-tweaked-*.jar")[0])
NAMES = set(JAR.namelist())
OWN = f"{LIB}/cc_sable_control/资源"
files = {}
def put(k, v):
    assert k not in files, k
    files[k] = v if isinstance(v, bytes) else json.dumps(v, separators=(",", ":"), ensure_ascii=False).encode()
def own(p): return json.load(open(f"{OWN}/assets/{SYS}/{p}", encoding="utf8"))
def full(ref): return ref if ":" in ref else "minecraft:" + ref

# ---- 方块、物品的模型，连同它们用到的贴图 ----
todo = []
def texture(ref):
    ns, p = full(ref).split(":")
    if ns != CC or (k := f"assets/{CC}/textures/{p}.png") in files: return
    put(k, JAR.read(k))
    if k + ".mcmeta" in NAMES: put(k + ".mcmeta", JAR.read(k + ".mcmeta"))  # 光标闪的那几张是动画
def model(ref):
    ns, p = full(ref).split(":")
    k = f"assets/{ns}/models/{p}.json"
    if ns != CC or k in files: return
    j = json.loads(JAR.read(k)); put(k, j)
    if "parent" in j: model(j["parent"])
    for t in j.get("textures", {}).values():
        if not t.startswith("#"): texture(t)
state = own("blockstates/system_computer.json")
put(f"assets/{SYS}/blockstates/system_computer.json", state)
for v in state["variants"].values(): model(v["model"])
def item(name, ref): put(f"assets/{SYS}/items/{name}.json", {"model": {"type": "model", "model": ref}})
j = own("models/item/system_computer.json"); put(f"assets/{SYS}/models/item/system_computer.json", j); model(j["parent"])
item("system_computer", f"{SYS}:item/system_computer")
# 口袋电脑：关着、开着、光标在闪三种，按物品的样子挑（原来写在 overrides 里）
for n in ("", "_on", "_blinking"): model(f"{CC}:item/pocket_computer_advanced{n}")
item("system_pocket_computer", f"{CC}:item/pocket_computer_advanced")

# ---- 界面 ----
for p in ["border_advanced", "sidebar_advanced", "pocket_bottom_advanced", "term_font"] + [f"sprites/buttons/{n}{h}" for n in ("terminate", "turned_off", "turned_on") for h in ("", "_hover")]:
    k = f"assets/{CC}/textures/gui/{p}.png"; put(k, JAR.read(k))
put(f"assets/{SYS}/font/cc_system_smooth_cjk.ttf", open(f"{OWN}/assets/{SYS}/font/cc_system_smooth_cjk.ttf", "rb").read())

# ---- 文字 ----
for code in ("en_us", "zh_cn"):
    put(f"assets/{SYS}/lang/{code}.json", own(f"lang/{code}.json"))
    l = json.loads(JAR.read(f"assets/{CC}/lang/{code}.json"))
    put(f"assets/{CC}/lang/{code}.json", {k: v for k, v in l.items() if k.startswith(("gui.computercraft.tooltip.turn_o", "gui.computercraft.tooltip.terminate", "gui.computercraft.tooltip.computer_id"))})

# ---- 配方：模组没给，照 CC 的高级电脑、高级口袋电脑 ----
for ours, theirs in (("system_computer", "computer_advanced"), ("system_pocket_computer", "pocket_computer_advanced")):
    j = json.loads(JAR.read(f"data/{CC}/recipe/{theirs}.json"))
    j["result"]["id"] = f"{SYS}:{ours}"
    put(f"data/{SYS}/recipe/{ours}.json", j)

# ---- 掉落：抄方块实体的编号和名字、创造模式有编号才掉，这两样在代码里（blocks.rs） ----
put(f"data/{SYS}/loot_table/blocks/system_computer.json", {"type": "minecraft:block", "pools": [{"rolls": 1.0, "entries": [{"type": "minecraft:item", "name": f"{SYS}:system_computer"}]}]})

for d in ("assets", "data"): shutil.rmtree(f"{MOD}/{d}", ignore_errors=True)
for k, v in files.items():
    os.makedirs(os.path.dirname(f"{MOD}/{k}"), exist_ok=True)
    open(f"{MOD}/{k}", "wb").write(v)
with open(f"{MOD}/src/resources.in", "w", encoding="utf8", newline="\n") as f:
    f.write("[\n" + "".join(f'    ("{k}", include_bytes!("../{k}")),\n' for k in sorted(files) if not k.endswith(".ttf")) + "]\n")
print(len(files), "个文件", sum(map(len, files.values())), "字节")
