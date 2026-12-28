# 农夫乐事（Farmer's Delight）、玉米乐事（Corn Delight）的素材 → mods/farmersdelight、mods/corn_delight。
# 用法：python -I 导出.py <资源库>（里面有 farmersdelight/原始文件/*.jar、corn_delight/原始文件/*.jar）
# - assets/、data/：方块状态、模型、贴图、声音、文字、掉落、合成、标签、伤害类型，命名空间照原模组
# - tables/blocks.json：方块表（类、属性、每个状态的外形和光照）和物品表；src/resources.in：上面这些文件的清单
import collections, glob, gzip, io, json, math, os, re, shutil, sys, zipfile
from PIL import Image
LIB = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.abspath(__file__)))
ENG = "../../crates"
IDS = ["farmersdelight", "corn_delight"]
VJAR = zipfile.ZipFile(os.path.expandvars(r"%USERPROFILE%/horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"))
VN = set(VJAR.namelist())
def mini(v): return json.dumps(v, ensure_ascii=False, separators=(",", ":")).encode()
def split(ref): return ref.split(":", 1) if ":" in ref else ("minecraft", ref)
def bare(s): return s.replace("minecraft:", "")
facts = json.load(gzip.open("../食物导出/food_facts.json.gz", "rt", encoding="utf8"))
base = json.load(open(ENG + "/sim/data/rules.json", encoding="utf8"))
have, vtags = set(base["items"]), set(base["tags"])
# rules.json 里没有的（展示框这些）看引擎的名字表
have |= {l.split()[1] for l in open("../食物导出/现有名字.txt", encoding="utf8") if l.strip()}
known = {i["id"] for i in facts["items"] if split(i["id"])[0] in IDS} | {"minecraft:" + n for n in have}
missing = collections.Counter()

# 帆布告示牌：1.21.1 的排法（entity/signs，64×32）→ 26.3 的（block/*_sign.png，32×32）
SIGN_MAP = [((0, 2, 24, 12), (2, 2), ""), ((0, 16, 24, 12), (28, 2), ""), ((0, 0, 24, 2), (2, 0), ""), ((0, 28, 24, 2), (26, 0), "v"), ((24, 2, 2, 12), (26, 2), ""), ((24, 16, 2, 12), (0, 2), ""),
            ((28, 0, 2, 14), (2, 16), ""), ((28, 16, 2, 14), (6, 16), ""), ((30, 0, 2, 14), (4, 16), ""), ((30, 16, 2, 14), (0, 16), ""), ((28, 30, 2, 2), (4, 14), "v")]
HANG_MAP = [((2, 16, 14, 10), (2, 14), ""), ((18, 16, 14, 10), (18, 14), ""), ((16, 16, 2, 10), (16, 14), ""), ((0, 16, 2, 10), (0, 14), ""), ((2, 14, 14, 2), (2, 12), ""), ((2, 26, 14, 2), (16, 12), "v"),
            ((0, 0, 16, 4), (4, 0), ""), ((0, 4, 16, 2), (4, 4), ""), ((0, 7, 16, 2), (24, 4), ""), ((16, 4, 4, 2), (20, 4), ""), ((16, 7, 4, 2), (0, 4), ""), ((0, 9, 16, 4), (20, 0), "hv"),
            ((22, 7, 3, 6), (0, 6), ""), ((28, 8, 3, 4), (6, 7), ""), ((20, 0, 12, 6), (14, 6), "")]
def sign_tex(src, table):
    im = Image.open(io.BytesIO(src)).convert("RGBA")
    k = im.width // 64
    out = Image.new("RGBA", (32 * k, 32 * k), (0, 0, 0, 0))
    for (x, y, w, h), (sx, sy), f in table:
        r = im.crop((sx * k, sy * k, (sx + w) * k, (sy + h) * k))
        if "h" in f: r = r.transpose(Image.FLIP_LEFT_RIGHT)
        if "v" in f: r = r.transpose(Image.FLIP_TOP_BOTTOM)
        out.paste(r, (x * k, y * k))
    b = io.BytesIO(); out.save(b, "PNG"); return b.getvalue()
DYES = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]
SIGN_RE = re.compile(r"^(?:(" + "|".join(DYES) + r")_)?(wall_hanging_canvas_sign|hanging_canvas_sign|canvas_wall_sign|canvas_sign)$")
SIGN_LIKE = {"canvas_sign": "oak_sign", "canvas_wall_sign": "oak_wall_sign", "hanging_canvas_sign": "oak_hanging_sign", "wall_hanging_canvas_sign": "oak_wall_hanging_sign"}

def export(ID):
    MOD, NS = f"../../mods/{ID}", ID + ":"
    JAR = zipfile.ZipFile(glob.glob(f"{LIB}/{ID}/原始文件/*.jar")[0])
    JN = JAR.namelist(); JS = set(JN)
    def js(p): return json.loads(JAR.read(p).decode("utf-8-sig"))
    def short(s): return bare(s.replace(NS, ""))
    blocks = [b for b in facts["blocks"] if b["id"].startswith(NS)]
    items = [i for i in facts["items"] if i["id"].startswith(NS)]
    out = {}
    zh, en = js(f"assets/{ID}/lang/zh_cn.json"), js(f"assets/{ID}/lang/en_us.json")
    out[f"assets/{ID}/lang/en_us.json"], out[f"assets/{ID}/lang/zh_cn.json"] = mini(en), mini(zh)
    print("没译的", [k for k in en if k not in zh])

    # ---- 外观 ----
    done = set()
    MOVED = {"block/chain": "block/iron_chain"}  # 26.3 改了名的贴图
    # 原模组写错的两处：引用的贴图 jar 里没有
    FIX = {"farmersdelight:block/tray_top": "farmersdelight:block/tray", "farmersdelight:block/shepherds_pie_block_leftover": "farmersdelight:block/shepherds_pie_leftovers"}
    def texture(ref):
        """要用的贴图带上；返回写进模型的名字。"""
        ref = FIX.get(ref, ref); ns, t = split(ref)
        if ns == "minecraft": t = MOVED.get(t, t)
        p = f"assets/{ns}/textures/{t}.png"
        if ns == "minecraft":
            if p in VN: return "minecraft:" + t
            # 26.3 没有的旧贴图：模组自己带的那张放到自己名下
            if p not in JS: missing["贴图 " + ref] += 1; return ref
            out[f"assets/{ID}/textures/minecraft/{t}.png"] = JAR.read(p); return f"{ID}:minecraft/{t}"
        if ns != ID: return ref  # 玉米乐事用农夫乐事的（它是前置）
        if p not in JS: missing["贴图 " + ref] += 1; return ref
        out[p] = JAR.read(p)
        if p + ".mcmeta" in JS: out[p + ".mcmeta"] = JAR.read(p + ".mcmeta")
        return ref
    def tidy(j):
        for k in ("credit", "groups", "texture_size", "render_type", "format_version", "overrides"): j.pop(k, None)
        for e in j.get("elements", []):
            for k in ("name", "color", "uuid", "box_uv"): e.pop(k, None)
        if "textures" in j: j["textures"] = {k: v if v[0] == "#" else texture(v) for k, v in j["textures"].items()}
        if "parent" in j: model(j["parent"])
        return j
    def model(ref):
        ns, p = split(ref)
        if ns != ID or p in done: return
        done.add(p); j = js(f"assets/{ID}/models/{p}.json")
        assert "loader" not in j and "transform" not in j, p
        out[f"assets/{ID}/models/{p}.json"] = mini(tidy(j))
    def refs(v):
        if isinstance(v, dict):
            if isinstance(v.get("model"), str): yield v["model"]
            for x in v.values(): yield from refs(x)
        elif isinstance(v, list):
            for x in v: yield from refs(x)
    def canvas_sign(p):
        """帆布告示牌：1.21.1 用方块实体画，26.3 是方块模型。贴图照 26.3 的排法搬，模型、方块状态照橡木的。"""
        m = SIGN_RE.match(p)
        if not m: return None
        color, kind = m.groups(); hanging = "hanging" in kind
        dye = f"_{color}" if color else ""; wood = f"{color}_canvas" if color else "canvas"
        tex = f"block/{'hanging_' if hanging else ''}canvas_sign{dye}"
        if f"assets/{ID}/textures/{tex}.png" not in out:
            src = JAR.read(f"assets/{ID}/textures/entity/signs/{'hanging/' if hanging else ''}canvas{dye}.png")
            out[f"assets/{ID}/textures/{tex}.png"] = sign_tex(src, HANG_MAP if hanging else SIGN_MAP)
            # 编辑界面的背景：吊牌 jar 里有；立牌照 26.3 的 gui/signs（24×26：牌面 + 杆子正面）
            gui = f"assets/{ID}/textures/gui/{'hanging_signs' if hanging else 'signs'}/{wood}.png"
            if hanging: out[gui] = JAR.read(f"assets/{ID}/textures/gui/hanging_signs/canvas{dye}.png")
            else:
                im = Image.open(io.BytesIO(src)).convert("RGBA"); k = im.width // 64
                g = Image.new("RGBA", (24 * k, 26 * k), (0, 0, 0, 0))
                g.paste(im.crop((2 * k, 2 * k, 26 * k, 14 * k)), (0, 0)); g.paste(im.crop((2 * k, 16 * k, 4 * k, 30 * k)), (11 * k, 12 * k))
                bb = io.BytesIO(); g.save(bb, "PNG"); out[gui] = bb.getvalue()
        def walk(v):
            if isinstance(v, list): return [walk(x) for x in v]
            if not isinstance(v, dict): return v
            r = {}
            for k, x in v.items():
                if k == "model" and isinstance(x, str):
                    vm = json.loads(VJAR.read(f"assets/minecraft/models/{split(x)[1]}.json"))
                    mine = f"block/{p}__{x.rsplit('/', 1)[1].replace('oak_', '')}"
                    out[f"assets/{ID}/models/{mine}.json"] = mini({"parent": vm["parent"], "textures": {"all": NS + tex, "particle": "minecraft:block/spruce_planks"}})
                    r[k] = NS + mine
                else: r[k] = walk(x)
            return r
        return walk(json.loads(VJAR.read(f"assets/minecraft/blockstates/{SIGN_LIKE[kind]}.json")))
    for b in blocks:
        n = short(b["id"]); p = f"assets/{ID}/blockstates/{n}.json"
        s = canvas_sign(n)
        if s is None:
            s = js(p)
            for m in refs(s): model(m)
        out[p] = mini(s)
    for i in items:
        n = short(i["id"])
        if f"assets/{ID}/models/item/{n}.json" not in JS: missing["物品模型 " + n] += 1; continue
        model(NS + "item/" + n)
        out[f"assets/{ID}/items/{n}.json"] = mini({"model": {"type": "minecraft:model", "model": NS + "item/" + n}})
    for n in JN:
        if re.match(rf"assets/{ID}/textures/(mob_effect/\w+|particle/\w+|gui/\w+)\.png(\.mcmeta)?$", n) or re.match(rf"assets/{ID}/(particles/\w+\.json|sounds/.+\.ogg)$", n) or re.match(rf"data/{ID}/damage_type/\w+\.json$|data/minecraft/tags/damage_type/\w+\.json$", n): out[n] = JAR.read(n)
    if f"assets/{ID}/sounds.json" in JS: out[f"assets/{ID}/sounds.json"] = mini(js(f"assets/{ID}/sounds.json"))

    # ---- 方块 ----
    shapes = []
    def shape(bs):
        bs = [[round(v, 5) for v in b] for b in bs]
        if bs not in shapes: shapes.append(bs)
        return shapes.index(bs)
    def clss(l): return [n for n in (c.split(".")[-1].split("$")[-1] for c in l) if not n.isdigit()]
    rows, total = [], 0
    for b in blocks:
        props = []
        for p in b["properties"]:
            d = b["default"][p["name"]]; props.append([p["name"], [d] + [x for x in p["values"] if x != d]])
        byprops = {tuple(sorted(x["props"].items())): x for x in b["states"]}
        def each(i, cur):
            if i == len(props): yield dict(cur); return
            for v in props[i][1]: yield from each(i + 1, cur + [(props[i][0], v)])
        states = []
        for st in each(0, []):
            x = byprops[tuple(sorted(st.items()))]
            states.append([shape(x["collision"]), shape(x["outline"]), x["light"], int(x["occludes"])])
        total += len(states)
        if len({tuple(s) for s in states}) == 1: states = states[:1]
        k = next(i for i, c in enumerate(b["classes"]) if c.startswith("net.minecraft.world."))
        rows.append(dict(name=short(b["id"]), classes=clss(b["classes"][:k]), vanilla=clss(b["classes"][k:]), props=props, states=states, hardness=b["destroy_time"],
            resistance=b["explosion_resistance"], sound=bare(b["sound"]), color=b["map_color"], tool=b["requires_tool"], lava=b["ignited_by_lava"], instrument=b["instrument"],
            push=b["push_reaction"], offset=bool(b["offset"]), ticks=any(x["random_ticks"] for x in b["states"])))

    # ---- 物品，按创造栏的次序 ----
    tabs = [t for t in facts["tabs"] if t["id"].startswith(NS)]
    byid = {i["id"]: i for i in items}
    block_ids = {b["id"] for b in blocks}
    def maps(k):
        p = f"data/neoforge/data_maps/item/{k}.json"
        return js(p)["values"] if p in JS else {}
    def item(rid, tab):
        i = byid[rid]; c = i["components"] if isinstance(i["components"], dict) else {}
        r = {"name": short(rid), "classes": clss(k for k in i["classes"] if not k.startswith("net.minecraft.")), "tab": tab}
        if i.get("block") in block_ids: r["block"] = short(i["block"])
        if (m := c.get("minecraft:max_stack_size", 64)) != 64: r["stack"] = m
        if m := c.get("minecraft:max_damage"): r["damage"] = m
        if i.get("remainder"): r["left"] = i["remainder"]
        # 堆肥机会、当燃料烧多久（NeoForge 的 data map）
        if v := maps("compostables").get(rid): r["compost"] = v["chance"]
        if v := maps("furnace_fuels").get(rid) or (r["name"].endswith("_cabinet") and maps("furnace_fuels").get("#farmersdelight:cabinets/wooden")):
            if r["name"] not in ("crimson_cabinet", "warped_cabinet"): r["fuel"] = v["burn_time"]
        f = c.get("minecraft:food")
        if f:
            assert not f.get("using_converts_to"), rid
            if f.get("effects"): r["effects"] = [[bare(e["effect"]["id"]), e["effect"].get("duration", 0), e["effect"].get("amplifier", 0), e.get("probability", 1.0)] for e in f["effects"]]
            r["food"] = [f["nutrition"], f["saturation"], bool(f.get("can_always_eat")), f.get("eat_seconds", 1.6)]
        # 玉米乐事的吃的写在 mmlib 的 ItemFoodBase / ItemFoodSeeds 里：组件上填的是饱和系数和刻数，吃的时候另算；效果也不在组件里
        if r["name"] == "corn_seeds": f = {"nutrition": 1, "saturation": 0.2, "eat_seconds": 32}
        if f and ID == "corn_delight":
            r["food"] = [f["nutrition"], round(f["nutrition"] * f["saturation"] * 2, 4), bool(f.get("can_always_eat")), f["eat_seconds"] / 20]
            if r["name"] in CORN_EFFECTS: r["effects"] = [[e, t, 0, 1.0] for e, t in CORN_EFFECTS[r["name"]]]
        return r
    order, seen = [], set()
    for k, t in enumerate(tabs):
        for i in t["items"]:
            if i["id"] in byid and i["id"] not in seen: seen.add(i["id"]); order.append(item(i["id"], k))
    order += [item(i, None) for i in byid if i not in seen]
    out["tables/blocks.json"] = mini(dict(shapes=shapes, blocks=rows, items=order, tabs=[[short(t["id"]), t["icon"]] for t in tabs]))

    # ---- 标签：引擎里没有的原版名字、别的模组的去掉 ----
    def real(v):
        v = v if isinstance(v, str) else v["id"]
        return v[0] == "#" or v in known
    itags = set()
    for p in JN:
        m = re.match(r"data/(\w+)/tags/(item|block)/(.+)\.json$", p)
        if not m or m[1] not in ("farmersdelight", "corn_delight", "c", "minecraft"): continue
        j = js(p); j["values"] = [v for v in j["values"] if real(v)]
        out[p] = mini(j)  # 空的也要写：别的标签引用着它，缺了那一个整个不加载
        if j["values"]:
            if m[2] == "item": itags.add(f"{m[1]}:{m[3]}")
    itags |= ITAGS
    ITAGS.update(itags)
    if ID == "farmersdelight":
        # 1.21.1 的旧标签名 → 26.3 的；沃土耕地照 canSustainPlant 能种作物
        T = "data/minecraft/tags/block/"
        for old, new in [("mushroom_grow_block", "overrides_mushroom_light_requirement"), ("bamboo_plantable_on", "supports_bamboo")]: out[f"{T}{new}.json"] = out.pop(f"{T}{old}.json")
        for t in ["supports_crops", "supports_vegetation"]: out[f"{T}{t}.json"] = mini({"values": [NS + "rich_soil_farmland"]})

    # ---- 配方 ----
    def vanilla(t):
        p = f"data/minecraft/tags/item/{t}.json"
        if p not in VN: return []
        l = []
        for v in json.loads(VJAR.read(p))["values"]:
            v = v if isinstance(v, str) else v["id"]
            l += vanilla(bare(v[1:])) if v[0] == "#" else [v]
        return l
    SWAP = {"minecraft:chain": "minecraft:iron_chain", "minecraft:quartz": "minecraft:amethyst_shard", "minecraft:glowstone_dust": "minecraft:torch", "minecraft:blaze_powder": "minecraft:torch"}
    # NeoForge 自带的 c: 标签
    NEO = {"ingots/iron": ["iron_ingot"], "ingots/gold": ["gold_ingot"], "ingots/copper": ["copper_ingot"], "nuggets/iron": ["iron_nugget"], "nuggets/gold": ["gold_nugget"], "gems/diamond": ["diamond"], "rods/wooden": ["stick"],
           "dusts/redstone": ["redstone"], "glass_blocks/colorless": ["glass"], "crops/wheat": ["wheat"], "crops/carrot": ["carrot"], "crops/potato": ["potato"], "crops/beetroot": ["beetroot"], "crops/sugar_cane": ["sugar_cane"], "crops/pumpkin": ["pumpkin"], "crops/melon": ["melon"],
           "leathers": ["leather"], "strings": ["string"], "eggs": ["egg"], "bones": ["bone"], "feathers": ["feather"], "slime_balls": ["slime_ball"], "mushrooms": ["brown_mushroom", "red_mushroom"], "drinks/milk": ["milk_bucket"], "buckets/milk": ["milk_bucket"], "buckets/water": ["water_bucket"], "seeds": ["wheat_seeds"],
           "foods/raw_beef": ["beef"], "foods/raw_pork": ["porkchop"], "foods/raw_chicken": ["chicken"], "foods/raw_mutton": ["mutton"], "foods/raw_cod": ["cod"], "foods/raw_salmon": ["salmon"], "foods/bread": ["bread"], "foods/vegetable": ["carrot", "potato", "beetroot"], "foods/berry": ["sweet_berries", "glow_berries"],
           "tools/shear": ["shears"], "stones": ["stone"], "cobblestones": ["cobblestone"]}
    def ing(v):
        if isinstance(v, list): l = [x for x in map(ing, v) if x]; return sum(([x] if isinstance(x, str) else x for x in l), []) or None
        if v.get("type") == "neoforge:compound": return ing(v["children"])
        if v.get("type") == "neoforge:difference": return ing(v["base"])  # 减掉的那部分引擎里没有
        if "tag" in v:
            t = v["tag"]
            if t in itags or bare(t) in vtags: return "#" + t
            if l := [x for x in vanilla(bare(t)) if x in known]: return l
            if t.startswith("c:"):
                if l := NEO.get(t[2:]): return ["minecraft:" + n for n in l]
                if t[2:].startswith("dyes/"): return [f"minecraft:{t[7:]}_dye"]
            missing["标签 " + t] += 1; return None
        n = v["item"]
        if n not in known: n = SWAP.get(n, n)
        if n in known: return n
        missing["原料 " + n] += 1; return None
    ABILITY = {"knife_dig": "#farmersdelight:tools/knives", "axe_strip": "#minecraft:axes", "axe_dig": "#minecraft:axes", "shovel_dig": "#minecraft:shovels", "pickaxe_dig": "#minecraft:pickaxes", "shears_dig": "minecraft:shears", "hoe_dig": "#minecraft:hoes", "sword_dig": "#minecraft:swords"}
    def tool(l):
        r = []
        for t in l if isinstance(l, list) else [l]:
            if t.get("type") == "farmersdelight:item_ability": x = ABILITY[t["action"]]
            else: x = ing(t)
            for y in [x] if isinstance(x, str) else x or []:
                if y not in r: r.append(y)
        return r
    count, lost = collections.Counter(), []
    for p in sorted(JN):
        if not re.match(rf"data/{ID}/recipe/.*\.json$", p): continue
        j = js(p); t = j["type"]
        if "mod_loaded" in str(j.get("neoforge:conditions")): continue
        if not (t.startswith("farmersdelight:") or t.startswith("minecraft:")): continue
        j.pop("neoforge:conditions", None)
        if t in ("farmersdelight:food_serving", "farmersdelight:dough"): count[t] += 1; continue  # 照着写在 recipes.rs 里
        ok = True
        if "key" in j: j["key"] = {a: ing(b) for a, b in j["key"].items()}; ok = None not in j["key"].values()
        for k in ("ingredients",):
            if k in j: j[k] = [ing(x) for x in j[k]]; ok &= None not in j[k]
        for k in ("ingredient", "template", "base", "addition"):
            if k in j: j[k] = ing(j[k]); ok &= j[k] is not None
        if "tool" in j: j["tool"] = tool(j["tool"])
        rs = j["result"] if isinstance(j["result"], list) else [j["result"]]
        for r in rs:
            r = r.get("item", r) if isinstance(r, dict) else {"id": r}
            if r["id"] not in known: missing["产物 " + r["id"]] += 1; ok = False
        if ok: out[p] = mini(j); count[t] += 1
        else: lost.append(p.split("/recipe/")[1])

    # ---- 掉落（换成 26.3 的写法） ----
    def cond(c):
        t = bare(c["condition"])
        if t == "survives_explosion": return {"type": "minecraft:survives_explosion"}
        if t == "block_state_property": return {"type": "minecraft:match_block", "blocks": c["block"], "state": c.get("properties", {})}
        if t == "neoforge:can_item_perform_ability": return {"type": "minecraft:match_tool", "predicate": {"items": "minecraft:shears"}}
        if t == "random_chance": return {"type": "minecraft:table_bonus", "enchantment": "minecraft:fortune", "chances": [c["chance"]]}
        if t == "inverted": return {"type": "minecraft:inverted", "term": cond(c["term"])}
        if t == "any_of": return {"type": "minecraft:any_of", "terms": [x for x in map(cond, c["terms"]) if x]}
        if t == "match_tool": return {"type": "minecraft:match_tool", "predicate": {"items": c["predicate"]["items"]}} if "items" in c["predicate"] else None  # 精准采集：引擎没有附魔
        if t == "location_check": return None  # 双格的只剩这一格时引擎已经先拆了另一格
        raise ValueError(t)
    def lacking(v):
        """掉的是引擎里没有的物品：只去掉这一条，留着的话整张表都不掉。"""
        if not (isinstance(v, dict) and bare(v.get("type", "")) == "item" and v["name"] not in known): return False
        missing["掉落 " + v["name"]] += 1; return True
    def loot(v):
        if isinstance(v, list): return [loot(x) for x in v if not lacking(x)]
        if not isinstance(v, dict): return v
        v = {k: loot(x) if k not in ("conditions", "functions") else x for k, x in v.items() if k not in ("name", "random_sequence") or k == "name" and "type" in v}
        if l := [x for x in map(cond, v.pop("conditions", [])) if x]: v["condition"] = l[0] if len(l) == 1 else {"type": "minecraft:all_of", "terms": l}
        l = [f for f in v.pop("functions", []) if bare(f["function"]) not in ("copy_components", "farmersdelight:copy_skillet")]
        if l: v["modifier"] = [{"type": f["function"]} | {k: x for k, x in f.items() if k != "function"} for f in l]
        return v
    for p in JN:
        if not re.match(rf"data/{ID}/loot_table/blocks/\w+\.json$", p): continue
        j = loot(js(p))
        if p.endswith("/wild_rice.json"): j["pools"] = j["pools"][:1]  # 上下两半各写了一池：只有下半截掉
        out[p] = mini(j)
    for d in ("assets", "data", "tables"): shutil.rmtree(f"{MOD}/{d}", ignore_errors=True)
    os.makedirs(MOD + "/src", exist_ok=True)
    for k, v in out.items():
        os.makedirs(os.path.dirname(f"{MOD}/{k}"), exist_ok=True)
        open(f"{MOD}/{k}", "wb").write(v)
    with open(f"{MOD}/src/resources.in", "w", encoding="utf8", newline="\n") as f:
        f.write("[\n" + "".join(f'    ("{k}", include_bytes!("../{k}")),\n' for k in sorted(out) if not k.startswith("tables/")) + "]\n")
    print(ID, "方块", len(blocks), "状态", total, "外形", len(shapes), "物品", len(order), "文件", len(out), "字节", sum(map(len, out.values())))
    print("配方", dict(count), "原料或产物缺了没导出的", lost)
    print("类", sorted({c for r in rows for c in r["classes"]}), "声音", sorted({r["sound"] for r in rows}))

ITAGS = set()
# corn_delight 的 ItemRegistry
NOURISH = "farmersdelight:nourishment"
CORN_EFFECTS = {"creamed_corn": [(NOURISH, 3600)], "corn_soup": [(NOURISH, 3600)], "creamy_corn_drink": [(NOURISH, 1200), ("regeneration", 1200)], "taco": [("strength", 600)],
                "cornbread_stuffing": [(NOURISH, 6000)], "nachos_bowl": [(NOURISH, 6000)]}
for ID in IDS: export(ID)
print("缺的", dict(missing))
