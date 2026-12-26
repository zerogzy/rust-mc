"""把 `client --mods trees,real_earth,diorama --map-world 目录` 画的 64×64 块拼成金字塔（整个世界一块 … 64×64 块），压成 mods/real_earth/data/map/world.bin。

用法：python 打包.py <目录> [质量]
文件格式：每块的起点（u32，多一个结尾），后面是一张张 webp。顺序：第 0 级、第 1 级……每级一行行来。
"""
import io, struct, sys
from pathlib import Path
from PIL import Image

src = Path(sys.argv[1])
q = int(sys.argv[2]) if len(sys.argv) > 2 else 82
out = Path(__file__).resolve().parents[2] / "mods/real_earth/data/map/world.bin"
N, S = 64, 256
level = {(x, y): Image.open(src / f"{x}_{y}.png").convert("RGB") for y in range(N) for x in range(N)}
levels = []
n = N
while True:
    levels.insert(0, (n, level))
    if n == 1:
        break
    n //= 2
    up = {}
    for y in range(n):
        for x in range(n):
            im = Image.new("RGB", (S * 2, S * 2))
            for j in range(2):
                for i in range(2):
                    im.paste(level[x * 2 + i, y * 2 + j], (i * S, j * S))
            up[x, y] = im.resize((S, S), Image.BOX)
    level = up
blobs = []
for n, level in levels:
    for y in range(n):
        for x in range(n):
            b = io.BytesIO()
            level[x, y].save(b, "WEBP", quality=q, method=6)
            blobs.append(b.getvalue())
at = [(len(blobs) + 1) * 4]
for b in blobs:
    at.append(at[-1] + len(b))
out.write_bytes(struct.pack(f"<{len(at)}I", *at) + b"".join(blobs))
print(len(blobs), "块", at[-1] / 1e6, "MB")
