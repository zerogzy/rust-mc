# 护甲表.json → mods/warbornrenewed/src/table.rs 里的 PIECES（只换那一段）。
import json, re
from pathlib import Path
tools = Path(__file__).resolve().parent
T = json.loads((tools / "护甲表.json").read_text(encoding="utf8"))
SLOT = {"helmet": 3, "chestplate": 2, "leggings": 1, "boots": 0}
MAT = {"LEATHER": 0, "KEVLAR": 1, "CERAMIC": 2, "AR500_STEEL": 3, "UHMWPE": 4, "COMPOSITE": 5}
RAR = {"COMMON": 0, "UNCOMMON": 1, "RARE": 2, "EPIC": 3}
VIS = {None: 0, "gpngv": 1, "pnv10t": 2, "fc-b2200": 3}
ATTR = {"bullet_resistance": "Bullet", "protectionClass": "Class", "blastResistance": "Blast", "movementSpeed": "Speed"}
def f(x):
    s = repr(float(x))
    return s
rows = []
for p in T:
    n = p["name"].replace("-", "_")
    attrs = ", ".join(f"({ATTR[a]}, {f(v)})" for a, v in p["attrs"])
    anim = f'Some("{p["anim"]}")' if p["anim"] else "None"
    rows.append(f'    Piece {{ name: "{n}", slot: {SLOT[p["kind"]]}, mat: {MAT[p["mat"]]}, geo: "{p["model"]}", tex: "{p["tex"]}", anim: {anim}, vision: {VIS[p["shader"]]}, rarity: {RAR[p["rarity"]]}, attrs: &[{attrs}] }},')
body = "pub const PIECES: &[Piece] = &[\n" + "\n".join(rows) + "\n];"
p = tools.parent / "src/table.rs"
s = open(p, encoding="utf8").read()
s = re.sub(r"pub const PIECES: &\[Piece\] = &\[\n(?:.*?\n)?\];", lambda m: body, s, flags=re.S)
open(p, "w", encoding="utf8").write(s)
print(len(rows))
