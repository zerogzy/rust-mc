# 老模块的新名字表（openspec 变更 mod-registry，design.md D5）。用法：python -I legacy_ids.py
#
# 读：
# - crates/world/tests/data/names-v2.tsv：改动前（main 86e9f11）导出的全部方块状态名和物品名；
# - 本机原版 26.3 jar：哪些名字是原版的（blockstates/、items/ 里有的）；
# - tools/科技导出/tech_facts.json.gz、tools/食物导出/food_facts.json.gz：科技、食物模组的完整 id；
# - 原模组 jar（只列条目名、读 neoforge.mods.toml 和语言文件，不执行）：和当初各导出脚本用的同一份——背包、枪械、WarBorn、
#   农夫琐事2 在资源库（C:\Users\12953\Documents\CraftSim\资源库\<模组>\原始文件\），家具在
#   C:\Users\12953\Desktop\MC-1.21.1-底层改写\mods\（只读，不在那里写东西）。
# 写：crates/world/data/legacy_ids.tsv，每行 `b|i <TAB> 旧名字 <TAB> 完整 id`（b = 方块，i = 物品），顺序同 names-v2.tsv。
#
# 规则（照当初各导出脚本的改名反推）：旧名字等于某个模组的路径，或者等于「模组前缀_路径」（重名时加的前缀，
# 森罗厨房 cookery_、沉浸工程 ie_ ……）。两个模组都有同名路径时，带前缀的归前缀那个模组、不带的归另一个。
# 还对不上的查下面的手写表；手写表里也没有的报错退出。
import glob, gzip, json, os, re, sys, zipfile

os.chdir(os.path.dirname(os.path.abspath(__file__)))
sys.stdout.reconfigure(encoding="utf-8")
ROOT = "../.."
NAMES = f"{ROOT}/crates/world/tests/data/names-v2.tsv"
OUT = f"{ROOT}/crates/world/data/legacy_ids.tsv"
VJAR = os.path.expandvars(r"%USERPROFILE%/horizon-tools/minecraft-26.3/versions/26.3/26.3.jar")
MODDIR = "C:/Users/12953/Desktop/MC-1.21.1-底层改写/mods"
LIB = "C:/Users/12953/Documents/CraftSim/资源库"

# 重名时加的前缀（tools/食物导出/导出.py、tools/科技导出/导出.py 的 MODS）
PREFIX = {
    "farmersdelight": "fd", "corn_delight": "corn", "kaleidoscope_cookery": "cookery", "kaleidoscope_grilling": "grilling",
    "kaleidoscope_tavern": "tavern", "butchercraft": "butcher",
    "immersiveengineering": "ie", "immersivepetroleum": "ip", "mekanism": "mek", "mekanismgenerators": "mekgen",
    "computercraft": "cc", "cc_system_devices": "ccs",
}

# 原模组 jar：(找 jar 的式样, 命名空间)。命名空间以 jar 里 neoforge.mods.toml 的第一个 modId 为准（下面会核对）。
JARS = [
    (f"{MODDIR}/*refurbished_furniture-neoforge-1.21.1-*.jar", "refurbished_furniture"),
    (f"{LIB}/sophisticatedbackpacks/原始文件/sophisticatedbackpacks.jar", "sophisticatedbackpacks"),
    (f"{LIB}/pointblank/原始文件/pointblank-neoforge-1.21-*.jar", "pointblank"),
    (f"{LIB}/warborn/原始文件/warborn.jar", "warbornrenewed"),
    (f"{LIB}/farmers_dislikes/原始文件/farmers_dislikes.jar", "farmers_dislikes"),
]

# 手写表：(b|i, 旧名字) → (完整 id, 理由)。自动规则对不上、或者对上了不止一个时用。
MANUAL = {}
def manual(kind, old, rid, why):
    for k in kind:
        MANUAL[(k, old)] = (rid, why)

# 本项目自己做的圆枝干（用户已定：rustmc）
for w in ("oak", "birch", "spruce", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "pale_oak", "poplar"):  # world/src/branch.rs 的 WOODS
    manual("bi", f"{w}_branch", f"rustmc:{w}_branch", "本项目自己做的圆枝干，用 rustmc 命名空间（design.md D5）")
# 为农夫琐事补的：原 jar 里没有（用户已定挂在 farmers_dislikes 下）
for n in ("water_bottle", "partial_milk_bucket_1", "partial_milk_bucket_2", "partial_water_bucket_1", "partial_water_bucket_2"):
    manual("i", n, f"farmers_dislikes:{n}", "为农夫琐事补的物品，原 jar 里没有，挂在 farmers_dislikes 下（design.md D5，用户已定）")
# 合并过的：农夫乐事、森罗厨房、农夫琐事都有煎蛋，农夫乐事、农夫琐事都有牛奶瓶
manual("bi", "fried_egg", "farmersdelight:fried_egg", "合并过的名字归农夫乐事；森罗厨房的同名 id 登记成别名（design.md D5）")
manual("i", "milk_bottle", "farmersdelight:milk_bottle", "合并过的名字归农夫乐事（design.md D5）")
# 科技导出时照 cc_sable_control 克隆出来的两样（tools/科技导出/导出.py 的 _sys_b、_sys_i），facts 里没有
for n in ("system_computer", "system_pocket_computer"):
    manual("bi" if n == "system_computer" else "i", n, f"cc_system_devices:{n}", "科技导出时照 cc_sable_control 的 cc_system_devices 克隆的，facts 里没有（tools/科技导出/导出.py）")
# Better Animals Plus：本机找不到它的原 jar（底层改写\mods、资源库都没有），modid 照它导出的模型文件里写的
# 资源命名空间 betteranimalsplus（tools/生物导出/来源/turkey_whole_*.json）和 Java 包名 dev.itsmeow.betteranimalsplus
BAP = ["venison_raw", "venison_cooked", "pheasant_raw", "pheasant_cooked", "turkey_leg_raw", "turkey_leg_cooked", "turkey_raw", "turkey_cooked",
       "antler", "pheasant_egg", "turkey_egg", "bear_skin_brown", "bear_skin_black", "bear_skin_kermode", "wolf_pelt_snowy", "wolf_pelt_timber",
       "wolf_pelt_black", "wolf_pelt_arctic", "wolf_pelt_brown", "wolf_pelt_red", "deer_spawn_egg", "reindeer_spawn_egg", "gazelle_spawn_egg",
       "boar_spawn_egg", "brownbear_spawn_egg", "blackbear_spawn_egg", "feralwolf_spawn_egg", "coyote_spawn_egg", "badger_spawn_egg",
       "squirrel_spawn_egg", "pheasant_spawn_egg", "turkey_spawn_egg"]
for n in BAP:
    manual("i", n, f"betteranimalsplus:{n}", "Better Animals Plus 的物品；本机没有它的原 jar，命名空间照它的资源文件和包名定为 betteranimalsplus")

# ---------------- 读 ----------------

def read_names():
    blocks, items, seen = [], [], set()
    for line in open(NAMES, encoding="utf-8"):
        f = line.rstrip("\n").split("\t")
        if f[0] == "b":
            n = f[2].split("[")[0]
            if n not in seen:
                seen.add(n)
                blocks.append(n)
        elif f[0] == "i":
            items.append(f[2])
    return blocks, items

def vanilla():
    z = zipfile.ZipFile(VJAR)
    vb, vi = set(), set()
    for n in z.namelist():
        m = re.match(r"assets/minecraft/blockstates/([^/]+)\.json$", n)
        if m: vb.add(m.group(1))
        m = re.match(r"assets/minecraft/items/([^/]+)\.json$", n)
        if m: vi.add(m.group(1))
    return vb, vi

# 来源：命名空间 → (方块路径集合, 物品路径集合)
SRC = {}
def add(ns, b=(), i=()):
    s = SRC.setdefault(ns, (set(), set()))
    s[0].update(b)
    s[1].update(i)

def from_facts(path, keep_block=lambda b: True, keep_item=lambda i, blocks: True):
    d = json.load(gzip.open(path, "rt", encoding="utf-8"))
    blocks = [b for b in d["blocks"] if keep_block(b)]
    ids = {b["id"] for b in blocks}
    for b in blocks:
        ns, p = b["id"].split(":")
        add(ns, b=[p])
    for i in d["items"]:
        if keep_item(i, ids):
            ns, p = i["id"].split(":")
            add(ns, i=[p])

# 科技导出没要的（照抄 tools/科技导出/导出.py 的 NO_ITEM、ITEM_ONLY_NO、MEK_KEEP、unwanted_block 和物品的筛法）：
# 不筛的话，沉浸工程和通用机械的同名路径（crusher、ingot_lead……）、沉浸原油和森罗酒馆的 molotov 会对上两个
TECH = ("immersiveengineering", "immersivepetroleum", "mekanism", "mekanismgenerators", "computercraft", "cc_system_devices")
NO_ITEM = re.compile(r"^immersiveengineering:(gunpart_\w+|sword_steel|armor_(steel|faraday)_\w+|revolver|speedloader|chemthrower|railgun|bullet_(?!buckshot)\w+|empty_casing|shield|"
                     r"toolupgrade_(revolver|railgun|chemthrower|shield|powerpack|skyhook)_\w+|earmuffs|powerpack|skyhook|turret_(gun|chem)|shader\w*|shader_bag\w*|banner_pattern_\w+)$"
                     r"|^mekanism:(mekasuit_\w+|meka_tool|atomic_disassembler|flamethrower|electric_bow|module_\w+|modification_station|jetpack\w*|free_runners\w*|scuba_\w+|hdpe_elytra)$"
                     r"|^mekanismgenerators:module_\w+$|^immersivepetroleum:(debug|speedboat|molotov|molotov_lit|upgrade_\w+)$|^computercraft:cable$|^immersiveengineering:(fusilier|commando|bulwark)_spawn_egg$")
ITEM_ONLY_NO = {"mekanism:bounding_block"}
MEK_KEEP = {f"mekanism:{n}" for n in ("ultimate_universal_cable", "ultimate_mechanical_pipe", "ultimate_logistical_transporter", "ultimate_fluid_tank", "ultimate_energy_cube",
            "hazmat_mask", "hazmat_gown", "hazmat_pants", "hazmat_boots", "osmium_ore", "deepslate_osmium_ore", "raw_osmium", "ingot_osmium",
            "alloy_infused", "alloy_reinforced", "alloy_atomic", "energy_tablet", "steel_casing")} | {"mekanismgenerators:solar_generator", "mekanismgenerators:solar_panel"}
def mek_dropped(rid): return rid.split(":")[0] in ("mekanism", "mekanismgenerators") and rid not in MEK_KEEP or rid.startswith("computercraft:")
def tech_block(b):
    ns = b["id"].split(":")[0]
    if ns == "immersiveposts" or ns not in TECH: return False
    if NO_ITEM.match(b["id"]) or mek_dropped(b["id"]): return False
    return not any(c.endswith(".LiquidBlock") for c in b["classes"])
def tech_item(i, blocks):
    return (i["id"].split(":")[0] in TECH and not NO_ITEM.match(i["id"]) and not mek_dropped(i["id"]) and i["id"] not in ITEM_ONLY_NO
            and not (i.get("block") and i["block"].split(":")[0] in TECH and i["block"] not in blocks))

def from_jar(pattern, ns):
    hits = sorted(glob.glob(pattern), key=len)
    if not hits:
        sys.exit(f"找不到 jar：{pattern}")
    z = zipfile.ZipFile(hits[0])
    names = z.namelist()
    toml = z.read("META-INF/neoforge.mods.toml").decode("utf-8", "replace")
    first = re.search(r'modId\s*=\s*"([^"]+)"', toml)[1]
    if first != ns:
        sys.exit(f"{hits[0]} 的 modId 是 {first}，不是 {ns}")
    b, i = set(), set()
    for n in names:
        m = re.match(rf"assets/{ns}/blockstates/([^/]+)\.json$", n)
        if m: b.add(m[1])
        m = re.match(rf"assets/{ns}/(?:models/item|items)/([^/]+)\.json$", n)
        if m: i.add(m[1])
    lang = f"assets/{ns}/lang/en_us.json"
    if lang in names:
        for k in json.loads(z.read(lang).decode("utf-8-sig")):
            m = re.match(rf"(block|item)\.{re.escape(ns)}\.([a-z0-9_./-]+)$", k)
            if m:
                (b if m[1] == "block" else i).add(m[2])
                if m[1] == "block": i.add(m[2])
    add(ns, b=b, i=i)

# ---------------- 对 ----------------

def ours(p):
    # WarBorn 的路径里有 -，当初改成了 _（tools/WarBorn导出/导出.py 的 ours）
    return p.replace("-", "_")

def candidates(kind, n, legacy):
    out = set()
    for ns, (bs, its) in SRC.items():
        paths = bs if kind == "b" else its | bs
        for p in paths:
            if ours(p) == n:
                out.add((ns, p, False))
        s = PREFIX.get(ns)
        if s and n.startswith(s + "_"):
            rest = n[len(s) + 1:]
            for p in paths:
                if ours(p) == rest:
                    out.add((ns, p, True))
    # 同一个模组里既有原样对上的、又有把 - 换成 _ 才对上的（WarBorn 的 arm-bandage 只是个模型，注册名是 arm_bandage）：要原样的
    exact = {(ns, p) for ns, p, pre in out if not pre and p == n}
    out = {c for c in out if c[2] or c[1] == n or (c[0], n) not in exact}
    # 两个模组都有同名路径：带前缀的那个模组已经用掉了这个路径（它的旧名字是「前缀_路径」），不带前缀的归另一个
    bare = {c for c in out if not c[2]}
    if len(bare) > 1:
        out -= {c for c in bare if PREFIX.get(c[0]) and f"{PREFIX[c[0]]}_{n}" in legacy}
    return out

def main():
    blocks, items = read_names()
    vb, vi = vanilla()
    from_facts("../科技导出/tech_facts.json.gz", tech_block, tech_item)
    from_facts("../食物导出/food_facts.json.gz")
    for pattern, ns in JARS:
        from_jar(pattern, ns)
    legacy = [("b", n) for n in blocks if n not in vb] + [("i", n) for n in items if n not in vi]
    names_of = {k: {n for kk, n in legacy if kk == k} for k in "bi"}
    rows, bad = [], []
    for kind, n in legacy:
        if (kind, n) in MANUAL:
            rows.append((kind, n, MANUAL[(kind, n)][0]))
            continue
        c = candidates(kind, n, names_of[kind])
        # 为家具模组补的苍白橡木款（26.3 新加的木头，原模组 1.21.1 没有；tools/家具导出/导出.py 照深色橡木的抄了一份）
        if not c and n.startswith("pale_oak_") and "dark_oak_" + n[len("pale_oak_"):] in SRC["refurbished_furniture"][0 if kind == "b" else 1]:
            c = {("refurbished_furniture", n, False)}
        if len(c) == 1:
            ns, p, _ = next(iter(c))
            rows.append((kind, n, f"{ns}:{p}"))
        else:
            bad.append((kind, n, sorted(f"{ns}:{p}" + ("（前缀）" if pre else "") for ns, p, pre in c)))
    if bad:
        for kind, n, c in bad:
            print(f"未消歧 {kind} {n}：{c if c else '没有候选'}")
        sys.exit(f"{len(bad)} 个名字没对上")
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        for kind, n, rid in rows:
            f.write(f"{kind}\t{n}\t{rid}\n")
    print(f"老模块名字 {len(legacy)} 个（方块 {len(names_of['b'])}，物品 {len(names_of['i'])}），写出 {len(rows)} 行：{OUT}")

main()
