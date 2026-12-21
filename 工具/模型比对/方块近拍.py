"""在 --ui-test blocks 的网格里近拍指定方块（每个名字一张，周围几格也标名）。

用法：python -I 工具\\模型比对\\方块近拍.py <names.txt> <输出目录> 名字1 名字2 ...   （或 @文件，每行一个名字）
只跑 engine\\target\\release\\client.exe（--offscreen，不读写存档）。
"""
import math
import os
import subprocess
import sys

from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = os.path.join(ROOT, "engine", "target", "release", "client.exe")
W, H, FOV, PITCH, DIST = 1200, 800, 50.0, 35.0, 5.5

names_file, out = sys.argv[1], os.path.abspath(sys.argv[2])
want = []
for a in sys.argv[3:]:
    want += [l.strip() for l in open(a[1:], encoding="utf-8") if l.strip()] if a.startswith("@") else [a]
os.makedirs(out, exist_ok=True)
grid = [l.split(" ", 1)[1].strip() for l in open(names_file, encoding="utf-8") if l.startswith("b ") and l.strip() != "b air"]
font = ImageFont.truetype("C:/Windows/Fonts/msyh.ttc", 15)


def basis():
    p = math.radians(PITCH)
    f = (0.0, -math.sin(p), -math.cos(p))     # 朝北、向下
    r = (1.0, 0.0, 0.0)
    u = (r[1] * f[2] - r[2] * f[1], r[2] * f[0] - r[0] * f[2], r[0] * f[1] - r[1] * f[0])
    return f, r, u


def project(p, eye):
    f, r, u = basis()
    d = [p[i] - eye[i] for i in range(3)]
    z = sum(d[i] * f[i] for i in range(3))
    if z <= 0.1:
        return None
    k = 1.0 / math.tan(math.radians(FOV) / 2) / z
    return W / 2 + sum(d[i] * r[i] for i in range(3)) * k * H / 2, H / 2 - sum(d[i] * u[i] for i in range(3)) * k * H / 2


for n in want:
    if n not in grid:
        print(n, "不在网格里")
        continue
    i = grid.index(n)
    cx, cz = (i % 40) * 2 + 0.5, (i // 40) * 2 + 0.5
    eye = (cx, 64.5 + DIST * math.sin(math.radians(PITCH)), cz + DIST * math.cos(math.radians(PITCH)))
    png = os.path.join(out, f"{i:04d}_{n}.png")
    cmd = [EXE, "--offscreen", "--ui-test", "blocks", "--no-minimap", "--fov", str(FOV), "--time", "6000",
           "--size", f"{W}x{H}", "--start", str(eye[0]), str(eye[1] - 1.62), str(eye[2]), "180", str(PITCH), "--out", png]
    subprocess.run(cmd, cwd=os.path.join(ROOT, "engine"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
    if not os.path.exists(png):
        print(n, "没截到")
        continue
    im = Image.open(png).convert("RGB")
    dr = ImageDraw.Draw(im)
    for dz in (-1, 0, 1):
        for dx in (-2, -1, 0, 1, 2):
            j = i + dz * 40 + dx
            if not (0 <= j < len(grid)) or (j % 40) != (i % 40) + dx:
                continue
            q = project(((j % 40) * 2 + 0.5, 64.0, (j // 40) * 2 + 1.1), eye)
            if q is None or not (0 <= q[0] < W and 0 <= q[1] < H):
                continue
            t = f"{j}:{grid[j]}"
            w = dr.textlength(t, font=font)
            dr.rectangle([q[0] - w / 2 - 2, q[1], q[0] + w / 2 + 2, q[1] + 18], fill=(255, 255, 0) if j == i else (0, 0, 0))
            dr.text((q[0] - w / 2, q[1]), t, fill=(0, 0, 0) if j == i else (255, 255, 0), font=font)
    im.crop((0, 0, W, int(H * 0.78))).save(png)
    print(n, png, flush=True)
