"""把 engine 的 --ui-test blocks 网格（每种方块的默认状态，40 列，隔一格）分块截图，并在图上标出每格的方块名。

用法：python -I 工具\\模型比对\\方块网格截图.py <names.txt> <输出目录> [起始块号] [结束块号]
只跑 engine\\target\\release\\client.exe（--offscreen，不读写存档），不改 engine。
"""
import math
import os
import subprocess
import sys

from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = os.path.join(ROOT, "engine", "target", "release", "client.exe")
W, H, FOV = 1600, 900, 50.0
COLS, ROWS = 20, 4          # 每张图：20 列 × 4 行
PITCH, DIST = 50.0, 24.0

names_file, out = sys.argv[1], os.path.abspath(sys.argv[2])
os.makedirs(out, exist_ok=True)
blocks = [l.split(" ", 1)[1].strip() for l in open(names_file, encoding="utf-8") if l.startswith("b ")]
grid = [n for n in blocks if n != "air"]   # engine：base != AIR 的才放
per_row = 40
rows = math.ceil(len(grid) / per_row)
shots = [(r0, c0) for r0 in range(0, rows, ROWS) for c0 in (0, COLS)]
a = int(sys.argv[3]) if len(sys.argv) > 3 else 0
b = int(sys.argv[4]) if len(sys.argv) > 4 else len(shots)
font = ImageFont.truetype("C:/Windows/Fonts/msyh.ttc", 13)


def project(p, eye):
    """MC 相机：yaw 180 朝北（-z），pitch 向下为正。"""
    yaw, pitch = math.radians(180.0), math.radians(PITCH)
    f = (-math.sin(yaw) * math.cos(pitch), -math.sin(pitch), math.cos(yaw) * math.cos(pitch))
    r = (math.cos(yaw), 0.0, math.sin(yaw))   # 朝北时右手边是 +x
    r = (-r[0], 0.0, -r[2]) if r[0] < 0 else r
    u = (f[1] * r[2] - f[2] * r[1], f[2] * r[0] - f[0] * r[2], f[0] * r[1] - f[1] * r[0])
    u = tuple(-x for x in u) if u[1] < 0 else u
    d = tuple(p[i] - eye[i] for i in range(3))
    z = sum(d[i] * f[i] for i in range(3))
    k = 1.0 / math.tan(math.radians(FOV) / 2) / z
    x = sum(d[i] * r[i] for i in range(3)) * k
    y = sum(d[i] * u[i] for i in range(3)) * k
    return W / 2 + x * H / 2, H / 2 - y * H / 2


for s in range(a, min(b, len(shots))):
    r0, c0 = shots[s]
    xc = c0 * 2 + (COLS - 1)          # 这块的中心
    zc = r0 * 2 + (ROWS - 1)
    eye = (xc + 0.5, 64.5 + DIST * math.sin(math.radians(PITCH)), zc + 0.5 + DIST * math.cos(math.radians(PITCH)))
    png = os.path.join(out, f"grid_{s:02d}.png")
    cmd = [EXE, "--offscreen", "--ui-test", "blocks", "--no-minimap", "--fov", str(FOV), "--time", "6000",
           "--size", f"{W}x{H}", "--start", f"{eye[0]}", f"{eye[1] - 1.62}", f"{eye[2]}", "180", f"{PITCH}", "--out", png]
    subprocess.run(cmd, cwd=os.path.join(ROOT, "engine"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
    if not os.path.exists(png):
        print(s, "没截到")
        continue
    im = Image.open(png).convert("RGB")
    dr = ImageDraw.Draw(im)
    for rr in range(r0, r0 + ROWS):
        for cc in range(c0, c0 + COLS):
            i = rr * per_row + cc
            if i >= len(grid):
                continue
            x, y = project((cc * 2 + 0.5, 64.0, rr * 2 + 1.25), eye)
            t = f"{i}:{grid[i][:16]}"
            w = dr.textlength(t, font=font)
            dr.rectangle([x - w / 2 - 1, y, x + w / 2 + 1, y + 15], fill=(0, 0, 0))
            dr.text((x - w / 2, y), t, fill=(255, 255, 0), font=font)
    im.save(png)
    print(s, png, grid[r0 * per_row + c0], flush=True)
