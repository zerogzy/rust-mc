# 精妙背包（Sophisticated Backpacks 3.26.19 + Core）的素材 → 引擎用的文件。
# 用法：python -I 导出.py <资源库目录>（里面有 sophisticatedbackpacks、sophisticatedcore）
# - assets/data/backpack.bin：贴图、模型、物品外观、文字（叠在 jar 上的文件，格式同 extra.bin）
# - sim/data/backpack_rules.json：配方（没有的原料按用户定的换掉）
# 模组作者 P3pp3rF1y，保留所有权利：只自己用，发布前必须拿到授权或换掉。
import json, os, struct, sys
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.abspath(__file__)))
ENG = "../../engine/crates"
B = SRC + "/sophisticatedbackpacks/资源/assets/sophisticatedbackpacks"
C = SRC + "/sophisticatedcore/资源/assets/sophisticatedcore"
R = SRC + "/sophisticatedbackpacks/资源/data/sophisticatedbackpacks/recipe"
files = {}
def load(p): return json.load(open(p, encoding="utf8"))
def raw(p): return open(p, "rb").read()
def put(k, v): files[k] = v if isinstance(v, bytes) else json.dumps(v, separators=(",", ":"), ensure_ascii=False).encode()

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
# 颜色记号：tintindex 0/1 先烘成这两个颜色，画的时候换成背包的主色/边色（world/src/backpack.rs 里同样的数）
MAIN_MARK, ACCENT_MARK = 0x01FE01, 0x02FE02

def fix(s):  # 引用改到 minecraft 命名空间下自己的目录
    return s.replace("sophisticatedbackpacks:block/", "minecraft:block/sophisticated/").replace("sophisticatedbackpacks:item/", "minecraft:item/").replace("sophisticatedcore:item/", "minecraft:item/sophisticated/")

# ---- 贴图 ----
for f in os.listdir(B + "/textures/block"):
    if f.endswith(".png") and "netherite" not in f:
        put("textures/block/sophisticated/" + f, raw(f"{B}/textures/block/{f}"))
put("textures/block/sophisticated/tank_glass.png", raw(f"{B}/textures/entity/tank_glass.png"))
for n in UPGRADES:
    put(f"textures/item/{n}.png", raw(f"{B}/textures/item/{n}.png"))
for f in ["empty_axe_slot", "empty_hammer_slot", "empty_hoe_slot", "empty_pickaxe_slot", "empty_shovel_slot", "empty_weapon_slot"]:
    put(f"textures/item/sophisticated/{f}.png", raw(f"{B}/textures/item/{f}.png"))
for f in os.listdir(C + "/textures/item"):
    put("textures/item/sophisticated/" + f, raw(f"{C}/textures/item/{f}"))
for f in os.listdir(C + "/textures/gui"):
    put("textures/gui/sophisticated/" + f, raw(f"{C}/textures/gui/{f}"))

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
                n = f"block/sophisticated/{tier}_{left[0]}{right[0]}{straps}"
                names.append(n)
                put(f"models/{n}.json", json.loads(fix(json.dumps({"textures": tex, "elements": els, "display": display}))))
# 储罐里的液体（画的时候按装了多少切）
for side in ("left", "right"):
    j = part(f"{side}_tank_fluid")
    put(f"models/block/sophisticated/{side}_fluid.json", j)
    put(f"models/block/sophisticated/{side}_fluid_lava.json", {**j, "textures": {"fluid": "minecraft:block/lava_still"}})
# 放在地上的：方块本身不画（颜色每个背包不一样，client 的 backpack 按物品模型画），只留碎屑贴图
put("models/block/sophisticated/placed.json", {"textures": {"particle": "minecraft:block/sophisticated/backpack_cloth"}, "elements": []})
for n in BACKPACKS:
    put(f"blockstates/{n}.json", {"variants": {"": {"model": "minecraft:block/sophisticated/placed"}}})
    tier = TIERS[BACKPACKS.index(n)]
    put(f"items/{n}.json", {"model": {"type": "model", "model": f"block/sophisticated/{tier}_pp1",
        # 平常的物品外观用默认颜色（别处按编号画的不会露出记号色）；按颜色画走 alts 里带记号的那份
        "tints": [{"type": "constant", "value": 0xCC613A}, {"type": "constant", "value": 0x622E1A}]}})
for n in UPGRADES:
    put(f"items/{n}.json", {"model": {"type": "model", "model": f"item/{n}"}})
    put(f"models/item/{n}.json", {"parent": "item/generated", "textures": {"layer0": f"minecraft:item/{n}"}})

# ---- 文字 ----
def lang(code):
    out = {}
    for d, ns in ((C, "sophisticatedcore"), (B, "sophisticatedbackpacks")):
        p = f"{d}/lang/{code}.json"
        if os.path.exists(p):
            for k, v in load(p).items():
                k = k.replace("item.sophisticatedbackpacks.", "item.minecraft.").replace("block.sophisticatedbackpacks.", "block.minecraft.")
                out[k] = v
    return out
zh, en = lang("zh_cn"), lang("en_us")
put("backpack_lang.json", {k: [zh.get(k, v), v] for k, v in en.items() if not k.startswith(("sophisticatedbackpacks.configuration", "sophisticatedcore.configuration", "commands."))})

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
shaped, keep = [], []
KEEP_TYPES = ("sophisticatedbackpacks:backpack_upgrade", "sophisticatedcore:upgrade_next_tier")
for n in BACKPACKS + UPGRADES:
    p = f"{R}/{n}.json"
    if not os.path.exists(p):
        continue
    j = load(p)
    pat = j["pattern"]
    w = max(len(r) for r in pat)
    key = [ing(j["key"][c]) if c != " " else "" for r in pat for c in r.ljust(w)]
    row = [w, key, n, j["result"].get("count", 1), "misc", ""]
    (keep if j["type"] in KEEP_TYPES else shaped).append(row)
# 原来从别的转换来的几条（iron_backpack_from_copper、magnet 从基础版……）
for f in ["iron_backpack_from_copper", "advanced_magnet_upgrade_from_basic", "stack_upgrade_tier_1_from_starter"]:
    j = load(f"{R}/{f}.json")
    pat = j["pattern"]; w = max(len(r) for r in pat)
    key = [ing(j["key"][c]) if c != " " else "" for r in pat for c in r.ljust(w)]
    (keep if j["type"] in KEEP_TYPES else shaped).append([w, key, j["result"]["id"].split(":")[-1], j["result"].get("count", 1), "misc", ""])
rules = {"shaped": shaped, "keep": keep}
json.dump(rules, open(ENG + "/sim/data/backpack_rules.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))

o = bytearray(struct.pack("<H", len(files)))
for k, v in files.items():
    o += struct.pack("<H", len(k.encode())) + k.encode() + struct.pack("<I", len(v)) + v
open(ENG + "/assets/data/backpack.bin", "wb").write(o)
print("文件", len(files), "字节", len(o), "配方", len(shaped), "+", len(keep))
print("模型", len(names))
