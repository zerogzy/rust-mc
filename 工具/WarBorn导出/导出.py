# WarBorn Renewed 的素材 → 引擎用的文件。
# 用法：python -I 导出.py <资源库\warborn\资源>（里面有 assets\warbornrenewed、assets\minecraft）
# - assets/data/warborn.bin：骨骼模型、动画、护甲贴图、物品图标、声音、文字（叠在 jar 上的文件，格式同 extra.bin）
# - sim/data/warborn_rules.json：配方（原版没有配方，按用户定的方案写；换迷彩 = 护甲 + 染料）
# 模组作者 liko，保留所有权利：只自己用，发布前必须拿到授权或换掉。
import json, os, struct, sys
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.abspath(__file__)))
ENG = "../../engine/crates"
A = SRC + "/assets/warbornrenewed"
files = {}
def load(p): return json.load(open(p, encoding="utf8"))
def raw(p): return open(p, "rb").read()
def put(k, v): files[k] = v if isinstance(v, bytes) else json.dumps(v, separators=(",", ":"), ensure_ascii=False).encode()
T = load("护甲表.json")
ours = lambda n: n.replace("-", "_")

# ---- 骨骼模型、动画、护甲贴图 ----
for f in os.listdir(A + "/geo"):
    if f.endswith(".geo.json"):
        put("warborn/geo/" + f[:-9] + ".json", load(f"{A}/geo/{f}"))
put("warborn/geo/binocular.json", load(f"{A}/geo/item/binocular.geo.json"))
for f in os.listdir(A + "/animations"):
    put("warborn/anim/" + f.replace(".animation.json", ".json"), load(f"{A}/animations/{f}"))
texs = {p["tex"] for p in T} | {f"reb-backpack-{v}" for v in ("desert", "emr", "green", "multicam", "white")} | {"binocol"}
for t in sorted(texs):
    put(f"warborn/textures/{t}.png", raw(f"{A}/textures/{t}.png"))

# ---- 物品图标：照 models/item/<名字>.json 的 layer0（望远镜是 gui 那个视角的） ----
names = [p["name"] for p in T] + [f"reb-backpack-{v}" for v in ("desert", "emr", "green", "multicam", "white")] + ["binocular"]
missing = []
for n in names:
    m = load(f"{A}/models/item/{n}.json")
    layer = (m.get("perspectives", {}).get("gui") or m)["textures"]["layer0"].split(":")[-1]
    p = f"{A}/textures/{layer}.png"
    if not os.path.exists(p):
        missing.append((n, layer))
        continue
    put(f"textures/item/{ours(n)}.png", raw(p))
    put(f"models/item/{ours(n)}.json", {"parent": "item/generated", "textures": {"layer0": f"minecraft:item/{ours(n)}"}})
    put(f"items/{ours(n)}.json", {"model": {"type": "model", "model": f"item/{ours(n)}"}})
# 原版就缺图的：原版显示成紫黑格子（缺图贴图），这里给它们一张一样的 16×16 紫黑格
def missing_png():
    import zlib
    rows = b"".join(b"\0" + b"".join((b"\xf8\x00\xf8" if (x < 8) != (y < 8) else b"\x00\x00\x00") for x in range(16)) for y in range(16))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 16, 16, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
for n, layer in missing:
    put(f"textures/item/{ours(n)}.png", missing_png())
    put(f"items/{ours(n)}.json", {"model": {"type": "model", "model": f"item/{ours(n)}"}})
    put(f"models/item/{ours(n)}.json", {"parent": "item/generated", "textures": {"layer0": f"minecraft:item/{ours(n)}"}})

# ---- 声音 ----
snd = load(A + "/sounds.json")
ev = {}
for k, v in snd.items():
    out = []
    for s in v["sounds"]:
        f = s["name"].split(":")[-1]
        put(f"sounds/warborn/{f}.ogg", raw(f"{A}/sounds/{f}.ogg"))
        out.append({"name": "warborn/" + f, "volume": s.get("volume", 1.0), "pitch": s.get("pitch", 1.0)})
    ev["warborn." + k] = {"sounds": out}
put("warborn_sounds.json", ev)

# ---- 文字（原版只有英文、俄文：中文我写） ----
en = {k: v for k, v in load(A + "/lang/en_us.json").items() if not k.startswith("_")}
ZH_ITEM = {
    "6b47": "6B47 头盔", "opscore": "Ops-Core FAST 头盔", "panama": "奔尼帽", "pastgt": "PASGT 头盔", "6b45": "6B45 防弹衣",
    "iotv": "IOTV 防弹背心", "warmor": "Warmor 三代防弹衣", "jpc": "Crye JPC 插板背心", "uwin": "UWIN 插板背心",
}
CAMO = {"atacsfg": "A-TACS FG", "desert": "沙漠", "emr": "EMR 数码", "green": "橄榄绿", "winteremr": "冬季 EMR", "black": "黑色", "mm14": "MM14",
        "multicam": "多地形", "white": "白色", "ucp": "UCP", "blue": "联合国蓝", "wood": "林地"}
zh = {}
for k, v in en.items():
    if not k.startswith("item.warbornrenewed."):
        continue
    n = k.split(".")[-1]
    fam, _, var = n.partition("-")
    if fam in ZH_ITEM and n not in ("opscore-fc-b2200-voevoda", "6b47-fc-b2200-sso"):
        if var == "standard" or var == "":
            zh[k] = ZH_ITEM[fam]
        else:
            zh[k] = f"{ZH_ITEM[fam]}（{CAMO[var]}）"
zh.update({
    "item.warbornrenewed.gpngv-nato-wood": "ECH 头盔 + GPNVG-18 夜视仪（林地）",
    "item.warbornrenewed.gpngv-nato-desert": "ECH 头盔 + GPNVG-18 夜视仪（沙漠）",
    "item.warbornrenewed.ratnik-10t-wood": "战士头盔 + 10T 夜视仪（林地）",
    "item.warbornrenewed.ratnik-10t-desert": "战士头盔 + 10T 夜视仪（沙漠）",
    "item.warbornrenewed.opscore-fc-b2200-voevoda": "Ops-Core 头盔 + FC-B2200 夜视仪（军阀）",
    "item.warbornrenewed.6b47-fc-b2200-sso": "6B47 头盔 + FC-B2200 夜视仪（特战）",
    "item.warbornrenewed.nato-wood-helmet": "北约头盔（林地）", "item.warbornrenewed.nato-wood-chestplate": "北约防弹衣（林地）",
    "item.warbornrenewed.nato-sand-helmet": "北约头盔（沙色）", "item.warbornrenewed.nato-sand-chestplate": "北约防弹衣（沙色）",
    "item.warbornrenewed.press-helmet": "记者头盔", "item.warbornrenewed.press-vest": "记者防弹背心",
    "item.warbornrenewed.arm_bandage": "手臂绷带", "item.warbornrenewed.leg_bandage": "腿部绷带", "item.warbornrenewed.binocular": "望远镜",
})
GH = {"desert": "沙漠", "jungle": "丛林", "winter": "雪地", "sosna": "松林", "autumn": "秋季"}
for v, c in GH.items():
    zh[f"item.warbornrenewed.ghillie-helmet-{v}"] = f"吉利服兜帽（{c}）"
    zh[f"item.warbornrenewed.ghillie-body-{v}"] = f"吉利服上衣（{c}）"
    zh[f"item.warbornrenewed.ghillie-legs-{v}"] = f"吉利服裤子（{c}）"
for v in ("desert", "emr", "green", "multicam", "white"):
    zh[f"item.warbornrenewed.reb-backpack-{v}"] = f"电子战背包（{CAMO[v]}）"
zh.update({
    "material.warbornrenewed.leather": "皮革", "material.warbornrenewed.kevlar": "凯夫拉", "material.warbornrenewed.ceramic": "陶瓷",
    "material.warbornrenewed.ar500_steel": "AR500 钢", "material.warbornrenewed.uhmwpe": "超高分子量聚乙烯（迪尼玛）",
    "material.warbornrenewed.composite": "复合材料", "material.warbornrenewed.titanium": "钛",
    "tooltip.warbornrenewed.material": "材料：%s", "tooltip.warbornrenewed.attributes": "属性",
    "tooltip.warbornrenewed.protection_class": "防护等级：NIJ %s 级", "tooltip.warbornrenewed.vision_capabilities": "视觉系统",
    "tooltip.warbornrenewed.vision.nvg": "夜视仪（NVG）", "tooltip.warbornrenewed.vision.thermal": "热成像",
    "tooltip.warbornrenewed.nvg.status": "夜视仪：%s", "tooltip.warbornrenewed.nvg.up": "翻起", "tooltip.warbornrenewed.nvg.down": "放下（开启）",
    "key.warbornrenewed.nvg_toggle": "开关夜视仪", "key.warbornrenewed.reb_backpack_toggle": "开关电子战背包", "key.categories.warbornrenewed": "WarBorn",
    "attribute.warbornrenewed.bullet_resistance": "防弹", "attribute.warbornrenewed.protection_class": "防护等级",
    "attribute.warbornrenewed.blast_damage_multiplier": "爆炸伤害倍率", "attribute.warbornrenewed.armor_movement_speed": "护甲移速",
    "curios.identifier.arms": "手臂", "curios.identifier.legs": "腿部", "curios.identifier.ghillie_hood": "吉利服兜帽",
    "curios.identifier.ghillie_top": "吉利服上衣", "curios.identifier.ghillie_pants": "吉利服裤子",
    "tooltip.warbornrenewed.reb.status": "电子战：%s", "tooltip.warbornrenewed.reb.enabled": "开启", "tooltip.warbornrenewed.reb.disabled": "关闭",
    "tooltip.warbornrenewed.reb.radius": "干扰半径：%s 格",
    "subtitle.warbornrenewed.armor.body_equip": "护甲板扣上", "subtitle.warbornrenewed.armor.body_unequip": "护甲板卸下",
    "subtitle.warbornrenewed.armor.helmet_equip": "头盔戴好", "subtitle.warbornrenewed.armor.helmet_unequip": "头盔摘下",
    "subtitle.warbornrenewed.vision.nvg_enable": "夜视仪开启", "subtitle.warbornrenewed.vision.nvg_disable": "夜视仪关闭",
})
def key(k):
    return k.replace("item.warbornrenewed.", "item.minecraft.").replace("-", "_") if k.startswith("item.") else k.replace("warbornrenewed.", "warborn.")
keep = ("item.", "material.", "tooltip.", "key.", "attribute.warbornrenewed.", "curios.identifier.", "subtitle.", "protection_class.")
lang = {key(k): [zh.get(k, v), v] for k, v in en.items() if k.startswith(keep) and "pack_id" not in k and "wrbdrones" not in k}
put("warborn_lang.json", lang)
lost = [k for k in en if k.startswith("item.") and k not in zh]
if lost: print("没写中文：", lost)

# ---- 配方（用户定的方案） ----
I = lambda *names: "|".join(names)
fam = lambda f: [ours(p["name"]) for p in T if ours(p["name"]).startswith(f + "_") and "fc_b2200" not in ours(p["name"])]
shaped = [
    # 装饰：奔尼帽 = 羊毛 + 线；吉利服 = 树叶 + 羊毛 + 线（树叶决定是哪一种）
    [3, ["#wool", "#wool", "#wool", "#wool", "string", "#wool"], "panama_green", 1, "equipment", "panama"],
    [3, ["paper", "paper", "paper", "", "string", ""], "arm_bandage", 1, "equipment", ""],
    [3, ["", "string", "", "paper", "paper", "paper"], "leg_bandage", 1, "equipment", ""],
    # 一级头盔：皮革 + 铁锭
    [3, ["leather", "iron_ingot", "leather", "leather", "", "leather"], "pastgt_green", 1, "equipment", "pastgt"],
    [3, ["iron_ingot", "leather", "iron_ingot", "leather", "", "leather"], "6b47_green", 1, "equipment", "6b47"],
    [3, ["leather", "leather", "leather", "iron_ingot", "", "iron_ingot"], "press_helmet", 1, "equipment", ""],
    # 二级：铁锭 ×5 + 线
    [3, ["iron_ingot", "iron_ingot", "iron_ingot", "iron_ingot", "string", "iron_ingot"], "opscore_standard", 1, "equipment", "opscore"],
    # 三级：铁锭 ×4 + 铁块
    [3, ["iron_ingot", "iron_block", "iron_ingot", "iron_ingot", "", "iron_ingot"], "nato_wood_helmet", 1, "equipment", "nato_helmet"],
    # 四级背心：皮革 + 砖
    [3, ["leather", "", "leather", "leather", "brick", "leather", "leather", "leather", "leather"], "iotv_green", 1, "equipment", "iotv"],
    [3, ["brick", "", "brick", "leather", "brick", "leather", "leather", "leather", "leather"], "nato_wood_chestplate", 1, "equipment", "nato_chest"],
    [3, ["leather", "", "leather", "brick", "leather", "brick", "leather", "leather", "leather"], "press_vest", 1, "equipment", ""],
    # JPC：铁块 ×2 + 皮革
    [3, ["leather", "", "leather", "iron_block", "leather", "iron_block", "leather", "leather", "leather"], "jpc", 1, "equipment", "jpc"],
    # 五级：砖 + 铁块
    [3, ["brick", "", "brick", "brick", "iron_block", "brick", "brick", "brick", "brick"], "uwin", 1, "equipment", "uwin"],
    # 6B45：铁锭 + 钻石 ×2
    [3, ["iron_ingot", "", "iron_ingot", "diamond", "iron_ingot", "diamond", "iron_ingot", "iron_ingot", "iron_ingot"], "6b45_wood", 1, "equipment", "6b45"],
    # Warmor：钻石 ×3 + 铁块
    [3, ["diamond", "", "diamond", "iron_ingot", "iron_block", "iron_ingot", "iron_ingot", "diamond", "iron_ingot"], "warmor_green", 1, "equipment", "warmor"],
    # 望远镜、电子战背包（方案里没有，我补的）
    [3, ["glass", "", "glass", "iron_ingot", "iron_ingot", "iron_ingot"], "binocular", 1, "equipment", ""],
    [3, ["iron_ingot", "redstone", "iron_ingot", "leather", "copper_ingot", "leather", "leather", "leather", "leather"], "reb_backpack_green", 1, "equipment", "reb"],
]
LEAVES = {"desert": "acacia_leaves", "jungle": "jungle_leaves", "winter": "birch_leaves", "sosna": "spruce_leaves", "autumn": "dark_oak_leaves"}
for v, l in LEAVES.items():
    shaped += [
        [3, [l, l, l, l, "string", l], f"ghillie_helmet_{v}", 1, "equipment", "ghillie_helmet"],
        [3, [l, "string", l, l, "#wool", l, l, l, l], f"ghillie_body_{v}", 1, "equipment", "ghillie_body"],
        [3, [l, "#wool", l, l, "string", l, l, "", l], f"ghillie_legs_{v}", 1, "equipment", "ghillie_legs"],
    ]
# 夜视仪 = 头盔 + 玻璃 ×2 + 红石 + 金锭（无序）；哪种头盔出哪种夜视仪
nvg = lambda helmet, out: [[helmet, "glass", "glass", "redstone", "gold_ingot"], out, 1, "equipment", "nvg"]
loose = [
    nvg("nato_wood_helmet", "gpngv_nato_wood"), nvg("nato_sand_helmet", "gpngv_nato_desert"),
    nvg(I("6b47_green", "6b47_emr", "6b47_winteremr"), "ratnik_10t_wood"), nvg("6b47_desert", "ratnik_10t_desert"),
    nvg("6b47_atacsfg", "6b47_fc_b2200_sso"), nvg(I(*fam("opscore")), "opscore_fc_b2200_voevoda"),
]
# 换迷彩：同一系列的护甲 + 染料 → 那种迷彩（TransmuteRecipe，夜视仪开没开等状态跟着走）
DYE = {"green": "green_dye", "wood": "green_dye", "desert": "yellow_dye", "sand": "yellow_dye", "black": "black_dye", "white": "white_dye", "blue": "blue_dye",
       "multicam": "brown_dye", "emr": "lime_dye", "winteremr": "light_gray_dye", "ucp": "light_gray_dye", "atacsfg": "orange_dye", "mm14": "gray_dye", "standard": "cyan_dye"}
FAMS = {
    "6b47": ["6b47_atacsfg", "6b47_desert", "6b47_emr", "6b47_green", "6b47_winteremr"],
    "opscore": fam("opscore"), "panama": fam("panama"), "pastgt": fam("pastgt"), "6b45": fam("6b45"), "iotv": fam("iotv"), "warmor": fam("warmor"),
    "jpc": ["jpc", "jpc_desert"], "uwin": ["uwin", "uwin_desert"], "nato_helmet": ["nato_wood_helmet", "nato_sand_helmet"],
    "nato_chest": ["nato_wood_chestplate", "nato_sand_chestplate"], "gpngv": ["gpngv_nato_wood", "gpngv_nato_desert"], "ratnik": ["ratnik_10t_wood", "ratnik_10t_desert"],
    "reb": [f"reb_backpack_{v}" for v in ("desert", "emr", "green", "multicam", "white")],
}
transmute = []
for f, members in FAMS.items():
    for m in members:
        camo = next((c for c in sorted(DYE, key=len, reverse=True) if m.endswith("_" + c) or f"_{c}_" in m), None)
        if m in ("jpc", "uwin"):
            camo = "green"
        assert camo, m
        others = [x for x in members if x != m]
        transmute.append([I(*others), DYE[camo], m, "equipment", "camo_" + f])
rules = {"shaped": shaped, "loose": loose, "transmute": transmute}
json.dump(rules, open(ENG + "/sim/data/warborn_rules.json", "w", encoding="utf8"), ensure_ascii=False, separators=(",", ":"))

o = bytearray(struct.pack("<H", len(files)))
for k, v in files.items():
    o += struct.pack("<H", len(k.encode())) + k.encode() + struct.pack("<I", len(v)) + v
open(ENG + "/assets/data/warborn.bin", "wb").write(o)
print("文件", len(files), "字节", len(o), "配方", len(shaped), "+", len(loose), "+", len(transmute))
print("原版就缺图标：", missing)
