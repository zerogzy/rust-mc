# 精妙背包（Sophisticated Backpacks 3.26.19 + Core）的素材 → mods/sophisticatedbackpacks 自带的资源和配方。
# 用法：python -I 导出.py <资源库目录>（里面有 sophisticatedbackpacks、sophisticatedcore）
# - assets/：贴图、模型、物品外观、文字；data/：配方（没有的原料按用户定的换掉）；src/resources.in：打包清单
# 模组作者 P3pp3rF1y，保留所有权利：只自己用，发布前必须拿到授权或换掉。
import json, os, shutil, sys
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.realpath(__file__)))
# 下文会清空旧资源，拒绝在脱离所属模组的副本里运行。
if os.path.basename(os.path.dirname(os.getcwd())) != "sophisticatedbackpacks" or not os.path.isfile("../Cargo.toml"):
    sys.exit("导出脚本不在 sophisticatedbackpacks 模组目录下")
MOD = ".."
NS = "sophisticatedbackpacks"
B = SRC + "/sophisticatedbackpacks/资源/assets/sophisticatedbackpacks"
C = SRC + "/sophisticatedcore/资源/assets/sophisticatedcore"
R = SRC + "/sophisticatedbackpacks/资源/data/sophisticatedbackpacks/recipe"
files = {}
def load(p): return json.load(open(p, encoding="utf8"))
def raw(p): return open(p, "rb").read()
def put(k, v):
    assert k not in files, k
    files[k] = v if isinstance(v, bytes) else json.dumps(v, separators=(",", ":"), ensure_ascii=False).encode()

TIERS = ["leather", "copper", "iron", "gold", "diamond"]
BACKPACKS = ["backpack", "copper_backpack", "iron_backpack", "gold_backpack", "diamond_backpack"]
UPGRADES = ["upgrade_base", "pickup_upgrade", "advanced_pickup_upgrade", "filter_upgrade", "advanced_filter_upgrade", "magnet_upgrade", "advanced_magnet_upgrade",
    "feeding_upgrade", "advanced_feeding_upgrade", "compacting_upgrade", "advanced_compacting_upgrade", "void_upgrade", "advanced_void_upgrade",
    "restock_upgrade", "advanced_restock_upgrade", "deposit_upgrade", "advanced_deposit_upgrade", "refill_upgrade", "advanced_refill_upgrade",
    "inception_upgrade", "everlasting_upgrade", "smelting_upgrade", "auto_smelting_upgrade", "crafting_upgrade", "stonecutter_upgrade", "anvil_upgrade",
    "stack_upgrade_starter_tier", "stack_upgrade_tier_1", "stack_upgrade_tier_2", "stack_upgrade_tier_3", "stack_upgrade_tier_4", "stack_upgrade_omega_tier",
    "stack_downgrade_tier_1", "stack_downgrade_tier_2", "stack_downgrade_tier_3",
    "stack_upgrade_starter_tier_to_tier_1_conversion", "stack_upgrade_starter_tier_to_tier_2_conversion", "stack_upgrade_starter_tier_to_tier_3_conversion",
    "stack_upgrade_starter_tier_to_tier_4_conversion", "stack_upgrade_tier_1_to_tier_2_conversion", "stack_upgrade_tier_1_to_tier_3_conversion",
    "stack_upgrade_tier_1_to_tier_4_conversion", "stack_upgrade_tier_2_to_tier_3_conversion", "stack_upgrade_tier_2_to_tier_4_conversion",
    "stack_upgrade_tier_3_to_tier_4_conversion", "tool_swapper_upgrade", "advanced_tool_swapper_upgrade", "tank_upgrade"]

# ---- 贴图 ----
for f in os.listdir(B + "/textures/block"):
    if f.endswith(".png") and "netherite" not in f:
        put("textures/block/" + f, raw(f"{B}/textures/block/{f}"))
put("textures/block/tank_glass.png", raw(f"{B}/textures/entity/tank_glass.png"))
for n in UPGRADES:
    put(f"textures/item/{n}.png", raw(f"{B}/textures/item/{n}.png"))
for f in ["empty_axe_slot", "empty_hammer_slot", "empty_hoe_slot", "empty_pickaxe_slot", "empty_shovel_slot", "empty_weapon_slot"]:
    put(f"textures/item/{f}.png", raw(f"{B}/textures/item/{f}.png"))
for f in os.listdir(C + "/textures/item"):
    put("textures/item/" + f, raw(f"{C}/textures/item/{f}"))
for f in os.listdir(C + "/textures/gui"):
    put("textures/gui/" + f, raw(f"{C}/textures/gui/{f}"))

# ---- 背包模型：BackpackDynamicModel 的拼法烘成固定的几种 ----
def part(n): return load(f"{B}/models/block/backpack_{n}.json")
display = {k: v for k, v in load(f"{B}/models/block/backpack.json")["display"].items() if ":" not in k}
names = []
for t, tier in enumerate(TIERS):
    for left in ("pouch", "tank"):
        for right in ("pouch", "tank"):
            for straps in (1, 0):
                parts = ["base", "front_pouch", f"left_{left}", f"right_{right}"] + (["straps"] if straps else [])
                tex, els = {}, []
                for p in parts:
                    j = part(p)
                    tex.update(j["textures"])
                    els += j["elements"]
                tex["clips"] = f"sophisticatedbackpacks:block/{tier}_clips"
                n = f"block/{tier}_{left[0]}{right[0]}{straps}"
                names.append(n)
                put(f"models/{n}.json", {"textures": tex, "elements": els, "display": display})
# 储罐里的液体（画的时候按装了多少切）
for side in ("left", "right"):
    j = part(f"{side}_tank_fluid")
    put(f"models/block/{side}_fluid.json", j)
    put(f"models/block/{side}_fluid_lava.json", {**j, "textures": {"fluid": "minecraft:block/lava_still"}})
# 放在地上的：方块本身不画（颜色每个背包不一样，由方块实体渲染器照物品画），只留碎屑贴图
put("models/block/placed.json", {"textures": {"particle": "sophisticatedbackpacks:block/backpack_cloth"}, "elements": []})
for n in BACKPACKS:
    put(f"blockstates/{n}.json", {"variants": {"": {"model": "sophisticatedbackpacks:block/placed"}}})
    tier = TIERS[BACKPACKS.index(n)]
    put(f"items/{n}.json", {"model": {"type": "model", "model": f"{NS}:block/{tier}_pp1",
        # 平常的物品外观用默认颜色（别处按编号画的不会露出记号色）；按颜色画走 alts 里带记号的那份
        "tints": [{"type": "constant", "value": 0xCC613A}, {"type": "constant", "value": 0x622E1A}]}})
for n in UPGRADES:
    put(f"items/{n}.json", {"model": {"type": "model", "model": f"{NS}:item/{n}"}})
    put(f"models/item/{n}.json", {"parent": "item/generated", "textures": {"layer0": f"{NS}:item/{n}"}})

# ---- 文字 ----
SKIP = (NS + ".configuration", "sophisticatedcore.configuration", "commands.")
en = {**load(C + "/lang/en_us.json"), **load(B + "/lang/en_us.json")}
en = {k: v for k, v in en.items() if not k.startswith(SKIP)}
for code in ("en_us", "zh_cn"):
    own = {}
    for d in (C, B):
        if os.path.exists(f"{d}/lang/{code}.json"):
            own.update(load(f"{d}/lang/{code}.json"))
    put(f"lang/{code}.json", {k: own.get(k, v) for k, v in en.items()})

# ---- 配方 ----
SUB = {"#c:chests/wooden": "chest|trapped_chest", "#c:chests": "chest|trapped_chest|ender_chest", "#c:leathers": "leather", "#c:strings": "string",
    "#c:ingots/copper": "copper_ingot", "#c:ingots/iron": "iron_ingot", "#c:ingots/gold": "gold_ingot", "#c:gems/diamond": "diamond", "#c:gems/lapis": "lapis_lazuli",
    "#c:dusts/redstone": "redstone", "#c:ender_pearls": "amethyst_shard", "minecraft:ender_pearl": "amethyst_shard", "#c:obsidians": "obsidian", "#c:rods/wooden": "stick",
    "#c:storage_blocks/copper": "copper_block", "#c:storage_blocks/iron": "iron_block", "#c:storage_blocks/gold": "gold_block", "#c:storage_blocks/diamond": "diamond_block",
    "#c:storage_blocks/netherite": "emerald_block", "#c:nether_stars": "heart_of_the_sea", "minecraft:end_crystal": "echo_shard", "minecraft:ender_eye": "echo_shard",
    "minecraft:glistering_melon_slice": "melon_slice",
    "#c:glass_blocks": "|".join(["glass", "tinted_glass"] + [c + "_stained_glass" for c in ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]])}
def ing(v):
    k = "#" + v["tag"] if "tag" in v else v["item"]
    return SUB.get(k, k.split(":")[-1])
def full(k): return k if ":" in k else "minecraft:" + k
recipes = {}
def recipe(f):
    j = load(f"{R}/{f}.json")
    key = {}
    for c, v in j["key"].items():
        l = [NS + ":" + i if i in BACKPACKS + UPGRADES else full(i) for i in ing(v).split("|")]
        key[c] = l[0] if len(l) == 1 else l
    r = {"id": j["result"]["id"], **({"count": j["result"]["count"]} if j["result"].get("count", 1) > 1 else {})}
    recipes[f] = {"type": "minecraft:crafting_shaped", "category": "misc", "pattern": j["pattern"], "key": key, "result": r}
# 中间那个背包、升级卡带着内容的（backpack_upgrade、upgrade_next_tier）写成普通的有形状配方，内容由物品的 assembled 带过去
for n in BACKPACKS + UPGRADES:
    if os.path.exists(f"{R}/{n}.json"):
        recipe(n)
for f in ["iron_backpack_from_copper", "advanced_magnet_upgrade_from_basic", "stack_upgrade_tier_1_from_starter"]:
    recipe(f)

# ---- 写出去 ----
out = {f"assets/{NS}/{k}": v for k, v in files.items()}
out.update({f"data/{NS}/recipe/{k}.json": json.dumps(v, indent=1, ensure_ascii=False).encode() for k, v in recipes.items()})
for d in ("assets", "data"):
    shutil.rmtree(f"{MOD}/{d}", ignore_errors=True)
for k, v in out.items():
    os.makedirs(os.path.dirname(f"{MOD}/{k}"), exist_ok=True)
    open(f"{MOD}/{k}", "wb").write(v)
with open(f"{MOD}/src/resources.in", "w", encoding="utf8", newline="\n") as f:
    f.write("[\n" + "".join(f'    ("{k}", include_bytes!("../{k}")),\n' for k in sorted(out)) + "]\n")
print("文件", len(files), "配方", len(recipes), "模型", len(names))
