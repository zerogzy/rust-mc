# Point Blank 2.2.0 的素材 → 引擎用的文件。用法：python -I 导出.py <资源库\pointblank>
# - assets/data/guns.bin：模型、动作、贴图、声音、物品图标（叠在 jar 上的文件，格式同 extra.bin）
# - game/data/guns/{guns,recipes}.json、client/data/guns/{zh,en}.json：枪、配件、弹药的数据，打印机配方，文字
# - world/src/guns.rs：物品表
# 作者 vic4games，保留所有权利：只自己用，发布前必须拿到授权或换掉。
# 没有现成图标的配件、弹药先用 geo 的 example 画好放在 图标\ 里（缺了会打印出命令）。
import json, os, re, struct, sys, glob
from PIL import Image
import io
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.abspath(__file__)))
ENG = "../../crates"
A = SRC + "/资源/assets/pointblank"
D = SRC + "/资源/data/pointblank"
J = SRC + "/反编译源码"
files = {}
def text(p): return open(p, encoding="utf8").read()
def data(p): return open(p, "rb").read()
def mini(v): return json.dumps(v, separators=(",", ":"), ensure_ascii=False).encode()
def src(n):
    for r, _, fs in os.walk(J):
        if n + ".java" in fs: return text(os.path.join(r, n + ".java"))

# ---- 枪 ----
guns = [json.loads(text(f)) for f in sorted(glob.glob(D + "/items/*.json"))]
order = re.findall(r'"(\w+)"', re.search(r"GUN_ITEM_NAMES\s*=\s*(.*?);", src("GunRegistry"), re.S)[1])
rank = {n: i for i, n in enumerate(order)}
guns.sort(key=lambda g: (rank.get(g["name"], 999), g["name"]))

# ---- 配件（AttachmentRegistry）----
SIGHT = "sights_group ar_sightsandscopes m16_sightsandscopes deagle_sights snipers_sights sl8_sights sub_sight"
SOP = "sights_group ar_sightsandscopes sopmod_group m16_sightsandscopes deagle_sights snipers_sights sl8_sights sub_sight"
LONG = "sights_group ar_sightsandscopes sopmod_group m16_sightsandscopes deagle_sights snipers_sights sl8_sights"
BIGS = "ar_sightsandscopes sopmod_group m16_sightsandscopes snipers_sights sl8_sights"
SNIP = "snipers_sights m16_sightsandscopes sl8_sights"
att = []
def add(name, cat, groups="", *features, **k): att.append(dict(name=name, category=cat, groups=groups.split(), features=list(features), **k))
def aim(z, bob=1.0, **k): return dict(type="AIMING", zoom=z, viewBobbing=bob, **k)
def dot(off, tex="textures/item/reticledot_new.png"): return dict(type="RETICLE", texture=tex, parallax=True, maxAngularOffset=off)
def pip(tex, z, mask=None):
    d = dict(type="PIP", overlayTexture=f"textures/gui/{tex}.png", parallax=True, zoom=z)
    if mask: d["maskTexture"] = f"textures/gui/{mask}.png"
    return d
def recoil(x, **k): return dict(type="RECOIL", recoilModifier=x, **k)
def accuracy(x): return dict(type="ACCURACY", accuracyModifier=x)
def flash(effect, default=True, phase="FIRING"): return dict(type="MUZZLEFLASH", condition={"isUsingDefaultMuzzle": default}, effects=[dict(phase=phase, name=effect)])
def mode(m): return {"selectedFireMode": m}
add("moa", "scope", SOP, dot(2.5), aim(.3))
add("delta", "scope", SOP, dot(5), aim(.3))
add("moa_hg", "scope", "hg_sights", dot(2.5), aim(.3))
add("operatorreflex", "scope", SIGHT, dot(5), aim(.3))
for n in ("holographic", "holographic_em", "holographic558"): add(n, "scope", SIGHT, dot(5, "textures/item/reticle4.png"), aim(.3))
add("aimpoint", "scope", SOP, dot(5), aim(.3))
for n in ("aimpoint_t2", "srs", "rspec"): add(n, "scope", SIGHT, dot(5), aim(.3))
add("acog", "scope", LONG, pip("acog_pip", .8), aim(.45), compatibleAttachmentGroups=["sub_sight"])
add("specter", "scope", LONG, pip("starscope_pip", .8), aim(.45), compatibleAttachmentGroups=["sub_sight"])
add("hamr", "scope", LONG, pip("starscope_pip", .8), aim(.45, .5), dict(type="PARTVISIBILITY", parts=[dict(name="shroud", visible=True, condition={"hasAttachment": "delta"})]), compatibleAttachmentGroups=["sub_sight"], defaultAttachments=["delta"])
add("hi_red", "scope", LONG, pip("hi_redscope_pip", .6, "hi_red_mask"), aim(.6), compatibleAttachments=["hi_red_zoom"])
add("hi_red_zoom", "scope", "", pip("hi_redscope2_pip", .8, "hi_red_mask"), aim(.65))
add("eaglescope", "scope", BIGS, pip("starscope_pip", .85), aim(.57, .4), compatibleAttachmentGroups=["sights_group"])
add("spear", "scope", BIGS, pip("starscope_pip", .8), aim(.5))
add("spearblack", "scope", BIGS, pip("starscope_pip", .8), aim(.5))
add("hawk_scope", "scope", SNIP, pip("l96scope_pip", .83), aim(.6), compatibleAttachmentGroups=["sights_group"])
add("wolf_scope", "scope", SNIP, pip("scope_pip", .84), aim(.6))
add("drake_scope", "scope", SNIP, pip("scope_pip", .84), aim(.6))
add("precision_scope", "scope", SNIP, pip("scope_pip", .81), aim(.6), compatibleAttachmentGroups=["sights_group"])
add("cantedrail", "rail", "sopmod_group m16_sightsandscopes", compatibleAttachmentGroups=["sights_group"])
add("ar_muzzlebrake", "muzzle", "ar_muzzle xm7_muzzle ak_muzzle", recoil(.8))
add("smg_muzzlebrake", "muzzle", "smg_muzzle", recoil(.8))
add("p30l_compensator", "muzzle", "", recoil(.8))
QUIET = "description.pointblank.supressesWeapon"
for n, g in (("ar_suppressor", "ar_muzzle ar_suppressors"), ("ar_suppressor_tan", "ar_muzzle ar_suppressors"), ("xm7_suppressor", "xm7_muzzle"), ("ak_suppressor", "ak_muzzle"), ("smg_suppressor", "smg_muzzle smg_suppressors")):
    add(n, "muzzle", g, flash("muzzle_flash_small"), recoil(1.2), description=QUIET)
for n, g in (("rf_suppressor", "rf_muzzle rf_suppressors"), ("hp_suppressor", ""), ("sg_suppressor", "")):
    add(n, "muzzle", g, flash("muzzle_flash"), recoil(1.2), description=QUIET)
for n, g, x in (("foregrip", "underbarrel underbarrel_extra", .6), ("foregrip_tan", "underbarrel underbarrel_extra", .6), ("shortgrip", "underbarrel underbarrel_extra", .75), ("stubbygriptan", "underbarrel underbarrel_extra", .75),
                ("stubbygrip", "underbarrel underbarrel_extra", .75), ("heragrip", "underbarrel_2 underbarrel_extra", .6), ("ak_romgrip", "", .75)): add(n, "underbarrel", g, recoil(x))
for n in ("m9_stock", "glockstock"): add(n, "stock", "", recoil(.5), accuracy(3.0))
add("m16a3kit", "scope", "", aim(.25, condition={"doesNotHaveAttachmentInCategory": "scope"}), dict(type="PARTVISIBILITY", parts=[dict(name="carryhandle", visible=False, condition={"hasAttachmentGroup": "m16_sightsandscopes"})]),
    description="description.pointblank.allowsSightsetc", compatibleAttachmentGroups=["m16_sightsandscopes", "underbarrel", "underbarrel_2"], compatibleAttachments=["m203launcher", "ulg99cannon", "m870modshotgun"])
add("star15mod3receiver", "receiver", "", dict(type="FIREMODE", fireModes=[dict(name="automatic", type="AUTOMATIC", displayName="label.pointblank.fireMode.automatic")]))
add("scarl_iss", "muzzle", "ar_suppressors", flash("muzzle_flash_small"), recoil(1.2), description=QUIET)
SHAKE = dict(shakeRecoilDuration=350, shakeRecoilAmplitude=2.0, shakeRecoilSpeed=2.0)
def under(m, part, *f): return [*f, dict(type="PARTVISIBILITY", parts=[dict(name=part, visible=True, condition={"isGunInHands": False})]), dict(type="ACTIVEMUZZLE", condition=mode(m))]
for n, g in (("m203launcher", "underbarrel_extra"), ("gp25", ""), ("fn40", "")):
    add(n, "underbarrel", g, dict(type="FIREMODE", fireModes=[dict(name="grenade_launcher", type="SINGLE", displayName="label.pointblank.fireMode.grenade", ammo="grenade40mm", maxAmmoCapacity=1, rpm=127, damage=0.0, isUsingDefaultMuzzle=False, fireAnimations=[dict(name="animation.model.firegrenade")], **SHAKE)]),
        dict(type="SOUND", condition=mode("grenade_launcher"), fireSound="mgl_shoot", fireSoundVolume=6), flash("launcher_muzzle", False), recoil(1.1, condition=mode("grenade_launcher")), *under("grenade_launcher", "launchermain"))
MUTED = "//m870modshotgun/sg_suppressor"
add("m870modshotgun", "underbarrel", "underbarrel_extra", dict(type="FIREMODE", fireModes=[dict(name="shotgun", type="SINGLE", displayName="label.pointblank.fireMode.shotgun", ammo="ammo12gauge", maxAmmoCapacity=8, rpm=300, damage=.8, pelletSpread=.1, pelletCount=30, isUsingDefaultMuzzle=False, fireAnimations=[dict(name="animation.model.fireshotgun")], **SHAKE)]),
    dict(type="SOUND", fireSounds=[dict(sound="m870", volume=6, condition={"allOf": [mode("shotgun"), {"not": {"hasAttachmentAtPathPrefix": MUTED}}]}), dict(sound="spas12_silenced", volume=1, condition={"allOf": [mode("shotgun"), {"hasAttachmentAtPathPrefix": MUTED}]})]),
    flash("muzzle_flash", False), *under("shotgun", "shotgunmain"), compatibleAttachments=["sg_suppressor"])
add("ulg99cannon", "underbarrel", "underbarrel_extra", dict(type="FIREMODE", fireModes=[dict(name="laser_cannon", type="SINGLE", displayName="label.pointblank.fireMode.laser", ammo="ammolasercharge", maxAmmoCapacity=10, rpm=80, damage=25.0, isUsingDefaultMuzzle=False, fireAnimations=[dict(name="animation.model.firelaser")], prepareFireAnimations=[dict(name="animation.model.preparefire", duration=570)], **SHAKE)]),
    dict(type="SOUND", condition=mode("laser_cannon"), fireSound="laser", fireSoundVolume=6), flash("laser", False, "HIT_SCAN_ACQUIRED"), *under("laser_cannon", "lasermain"))
for n, g, t in (("m4sopmodii_bartender", "m4sopmodii_skins", "skin_sopmod_bartender"), ("m4a1_asiimov", "m4a1_skins", "skin_m4a1_asiimov"), ("l96a1_hyperbeast", "l96a1_skins", "skin_l96a1_hyperbeast")):
    add(n, "skin", g, dict(type="SKIN", texture=f"textures/item/{t}.png"))

# ---- 弹药（AmmoRegistry）----
ammo = [dict(name=n) for n in "ammocreative ammo9mm ammo45acp ammo57 ammo357 ammo50ae ammo46 ammo545 ammo556 ammo68 ammo762 ammo762x51 ammo338lapua ammo50bmg ammo12gauge ammolasercharge".split()]
def shot(name, gravity, power, volume, trails, boom="explosion", speed=50.0, **k): ammo.append(dict(name=name, projectile=dict(speed=speed, gravity=gravity, trails=trails, explosion=dict(power=power, volume=volume, effects=[boom, "debris"]), **k)))
shot("grenade20mm", .05, 2, 6, ["grenade_trail"])
shot("grenade40mm", .08, 3, 8, ["grenade_trail"])
shot("smaw_rocket", .005, 4, 8, ["chem_trail", "rocket_exhaust_plume"])
shot("at4_rocket", .005, 4, 8, ["chem_trail", "rocket_exhaust_plume"])
shot("javelin_rocket", .002, 7, 10, ["javelin_trail", "rocket_exhaust_plume"], "explosion_big", topDown=True)
shot("grenade", .03, 4, 4, [], speed=25.0, life=5000, ricochet=True)
MISC = ["processor", "guninternals", "motor", "gunmetal_mesh", "gunmetal_ingot", "gunmetal_nugget"]
BLOCKS = ["workstation", "printer"]

# ---- 模型、动作、贴图、声音 ----
def display(name):
    j = json.loads(text(f"{A}/models/item/{name}.json")); j = j.get("base", j)
    out = {}
    for k in ("thirdperson_righthand", "thirdperson_lefthand", "firstperson_righthand", "firstperson_lefthand", "ground", "fixed"):
        d = j.get("display", {}).get(k)
        if d: out[k] = [d.get("rotation", [0, 0, 0]), d.get("translation", [0, 0, 0]), d.get("scale", [1, 1, 1])]
    return out
def tex(p, quiet=False):
    p = p.removeprefix("pointblank:")
    f = f"{A}/{p}"
    if os.path.exists(f): files["guns/" + p] = data(f)
    elif not quiet: print("没有贴图", p)
models = [g["name"] for g in guns] + [a["name"] for a in att] + [a["name"] for a in ammo] + MISC[:3]
shown = {}
for n in models:
    f = f"{A}/geo/item/{n}.geo.json"
    if not os.path.exists(f): continue
    files[f"guns/geo/{n}.json"] = mini(json.loads(text(f)))
    tex(f"textures/item/{n}.png")
    shown[n] = display(n)
for n in ("left_arm", "right_arm"): files[f"guns/geo/{n}.json"] = mini(json.loads(text(f"{A}/geo/item/{n}.geo.json")))
for n in BLOCKS:
    files[f"guns/geo/{n}.json"] = mini(json.loads(text(f"{A}/geo/block/{n}.geo.json")))
    tex(f"textures/block/{n}.png"); shown[n] = display(n)
files["guns/anim/printer.json"] = mini(json.loads(text(A + "/animations/block/printer.animation.json")))
for f in glob.glob(A + "/animations/item/*.json"):
    n = os.path.basename(f).split(".")[0]
    files[f"guns/anim/{n}.json"] = mini(json.loads(text(f)))
for f in glob.glob(A + "/animations/player/*.json"): files["guns/player/" + os.path.basename(f).split(".")[0] + ".json"] = mini(json.loads(text(f)))
for f in glob.glob(A + "/geo/entity/shell_casing/*.json"): files["guns/geo/" + os.path.basename(f).split(".")[0] + ".json"] = mini(json.loads(text(f)))
refs = set()
def walk(o):
    if isinstance(o, dict): [walk(v) for v in o.values()]
    elif isinstance(o, list): [walk(v) for v in o]
    elif isinstance(o, str) and o.startswith("textures/"): refs.add(o)
walk(guns); walk(att)
refs |= {f"textures/gui/{n}.png" for n in ("ammo", "attachments4", "buttons", "craftnew", "blueprint-background-2", "crosshair", "pip_mask_square", "pip_mask", "pip_mask_round", "lockon", "glow_outline")}
refs |= {"textures/item/reticle.png", "textures/item/reticle4.png"}
refs |= {f"textures/effect/{n}.png" for n in ("flashes", "tracers2", "laser", "laser_muzzle", "launcher_muzzle", "explosion_new", "dirt3x3", "chem_trail", "blood", "blood2")}
for r in sorted(refs): tex(r)
sounds = json.loads(text(A + "/sounds.json"))
ev = {}
for k, v in sounds.items():
    f = v["sounds"][0]["name"].split(":")[-1]
    files[f"sounds/guns/{f}.ogg"] = data(f"{A}/sounds/{f}.ogg")
    ev["guns." + k] = {"sounds": ["guns/" + f]}
files["gun_sounds.json"] = mini(ev)

# ---- 图标 ----
missing = []
items = [(g["name"], "gun") for g in guns] + [(a["name"], "attachment") for a in att] + [(a["name"], "ammo") for a in ammo] + [(n, "misc") for n in MISC] + [(n, "block") for n in BLOCKS]
def flat(n):
    files[f"items/{n}.json"] = mini({"model": {"type": "model", "model": f"item/{n}"}})
    files[f"models/item/{n}.json"] = mini({"parent": "item/generated", "textures": {"layer0": f"item/{n}"}})
for n, kind in items:
    flat(n)
    for p in (f"{A}/textures/item/{n}.icon.png", f"图标/{n}.png", f"{A}/textures/item/{n}.png"):
        if os.path.exists(p) and (".icon" in p or "图标" in p or Image.open(p).size == (16, 16)):
            files[f"textures/item/{n}.png"] = data(p); break
    else: missing.append(("block/" if kind == "block" else "item/") + n)
if missing: print(f'先画图标：cargo run --release -p geo --example icon -- "{A}" "{os.path.abspath("图标")}" ' + " ".join(missing))
for n in BLOCKS:
    files[f"blockstates/{n}.json"] = mini({"variants": {"": {"model": f"block/{n}"}}})
    files[f"models/block/{n}.json"] = mini({"textures": {"particle": "block/iron_block"}, "elements": []})

# ---- 文字 ----
zh, en = (json.loads(text(f"{A}/lang/{c}.json")) for c in ("zh_cn", "en_us"))
OWN = {"ammo50ae": ".50 AE", "grenade": "手榴弹", "workstation": "军火商工作台", "printer": "武器打印机", "spearblack": "长矛瞄准镜（黑）", "star15mod3receiver": "STAR-15 MOD3 全自动机匣"}
def name(n, l):
    for k in ("item", "block"):
        if f"{k}.pointblank.{n}" in l: return l[f"{k}.pointblank.{n}"]
rows = []
for n, kind in items:
    e = name(n, en) or n
    z = OWN.get(n) or name(n, zh) or e
    size = {"gun": 1, "attachment": 1, "ammo": 64, "misc": 64, "block": 64}[kind]
    if kind != "block": rows.append((n, size, z, e))
    else: files.setdefault("", b"") if False else None
MORE = {"key.pointblack.interact": "使用可交互物", "message.pointblank.reload_requires_free_offhand": "腾出副手才能给这把武器换弹"}
for l, f in ((zh, "zh"), (en, "en")):
    t = {k: v for k, v in en.items() if k.startswith(("label.", "message.", "description.", "key."))}
    if f == "zh": t |= {k: v for k, v in zh.items() if k in t} | MORE
    t["itemGroup.guns"] = {"zh": "枪械", "en": "Guns"}[f]
    open(f"{ENG}/client/data/guns/{f}.json", "wb").write(json.dumps(t, ensure_ascii=False, indent=0).encode()) if os.path.isdir(f"{ENG}/client/data/guns") else None
s = ["//! 枪械模组（Point Blank）的物品表：tools\\枪械导出\\导出.py 生成，别手改。", "", "/// (名字, 一格最多几个, 中文名, 英文名)", "#[rustfmt::skip]", "pub const ITEMS: &[(&str, u8, &str, &str)] = &["]
s += [f"    ({json.dumps(n)}, {c}, {json.dumps(z, ensure_ascii=False)}, {json.dumps(e, ensure_ascii=False)})," for n, c, z, e in rows] + ["];", ""]
open(ENG + "/world/src/guns.rs", "w", encoding="utf8", newline="\n").write("\n".join(s))

# ---- 打印机配方 ----
made, plain = {}, {}
for f in sorted(glob.glob(D + "/recipe/*.json")):
    r = json.loads(text(f)); n = os.path.basename(f)[:-5]
    if r["type"] == "pointblank:default":
        def what(i): return ("#" + i["tag"] if "tag" in i else i.get("item") or i["id"]).replace("minecraft:", "").replace("pointblank:", "")
        made[what(r["result"])] = dict(count=r["result"].get("count", 1), need=[[what(i), i.get("count", 1)] for i in r["ingredients"]])
    else: plain[n] = r
print("没有打印配方的：", [n for n, k in items if n not in made and k != "misc"])
print("普通配方：", json.dumps(plain))
os.makedirs(ENG + "/game/data/guns", exist_ok=True)
open(ENG + "/game/data/guns/guns.json", "wb").write(mini(dict(guns=guns, attachments=att, ammo=ammo, display=shown)))
open(ENG + "/game/data/guns/recipes.json", "wb").write(mini(made))
o = bytearray(struct.pack("<H", len(files)))
for k, v in files.items(): o += struct.pack("<H", len(k.encode())) + k.encode() + struct.pack("<I", len(v)) + v
open(ENG + "/assets/data/guns.bin", "wb").write(o)
print("枪", len(guns), "配件", len(att), "弹药", len(ammo), "文件", len(files), "字节", len(o))
