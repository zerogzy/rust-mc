"""AppleSkin 的截图自测（openspec 变更 mod-client-ui 任务 10.6，design.md D12）。

跑两次 release 客户端（--offscreen，不读写存档和设置）：
- `--ui-test appleskin:hud`：生存、饥饿 14、饱和度 5、消耗度 2、血量 10、主手面包；
- `--ui-test appleskin:tooltip`：开着物品栏，鼠标指着快捷栏里的面包。
检查：
1. 两张截图里都没有缺失贴图的品红色；
2. hud：画面底部 20%、右半边（饥饿条那一带）有 AppleSkin 饱和度外框的颜色（从 jar 里的 icons.png 取，
   第 0 行 36×9 那块里不透明的颜色）的像素，至少 50 个；
3. tooltip：底部 15% 以上（不算后面被物品栏压暗的 HUD）有同样颜色的像素至少 50 个（提示框里的饱和度图标用的是同几种颜色）；
4. 客户端输出里没有"找不到模组要画的贴图"。
拿不准的（jar 不在、图标图读不出颜色、截图大小不对）一律不通过。

用法：python -I tools\\模组接口\\appleskin截图检查.py <输出目录>
截图和客户端输出留在输出目录里，供人看。全部通过时退出码 0，否则 1。
"""
import io
import os
import subprocess
import sys
import time
import zipfile

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = os.path.join(ROOT, "target", "release", "client.exe")
JAR = os.path.join(ROOT, "run", "mods", "appleskin-neoforge-mc26.3-3.0.10.jar")
W, H = 1600, 900


def shoot(mode, png, log):
    cmd = [EXE, "--mods", "appleskin", "--offscreen", "--ui-test", mode, "--size", f"{W}x{H}", "--preset", "上次", "--out", png]
    with open(log, "w", encoding="utf-8") as f:
        p = subprocess.Popen(cmd, cwd=ROOT, stdout=f, stderr=subprocess.STDOUT)
        try:
            p.wait(timeout=180)
        except subprocess.TimeoutExpired:
            p.kill()  # 只结束自己启动的这个进程
            p.wait()
            return "超时"
    return None if os.path.exists(png) else "没截到图"


def pixels(im):
    """所有像素；Pillow 14 去掉 getdata，新版用 get_flattened_data。"""
    return list(getattr(im, "get_flattened_data", im.getdata)())


def magenta(px):
    r, g, b = px
    return r > 80 and b > 80 and g * 4 < min(r, b) and abs(r - b) * 4 < max(r, b)


def outline_colors():
    """icons.png 第 0 行（饱和度外框，u 0～36、v 0～9）里不透明的颜色。"""
    with zipfile.ZipFile(JAR) as z:
        im = Image.open(io.BytesIO(z.read("assets/appleskin/textures/icons.png"))).convert("RGBA")
    return {p[:3] for p in pixels(im.crop((0, 0, 36, 9))) if p[3] == 255}


def count_in(im, colors, box):
    return sum(1 for px in pixels(im.crop(box)) if px in colors)


def main():
    if len(sys.argv) != 2:
        print("用法：appleskin截图检查.py <输出目录>")
        sys.exit(1)
    out = os.path.abspath(sys.argv[1])
    os.makedirs(out, exist_ok=True)
    bad = []
    if not os.path.exists(EXE):
        print("不通过：没有", EXE)
        sys.exit(1)
    print("client.exe 修改时间：", time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(os.path.getmtime(EXE))))
    if not os.path.exists(JAR):
        print("不通过：run/mods/ 里没有 AppleSkin 的 jar", JAR)
        sys.exit(1)
    colors = outline_colors()
    print("外框颜色：", sorted(colors))
    if len(colors) < 2:
        print("不通过：icons.png 里读出的外框颜色不到 2 种，拿不准")
        sys.exit(1)
    for mode, box, what in [
        ("hud", (W // 2, H * 4 // 5, W, H), "底部右半边（饥饿条）"),
        ("tooltip", (0, 0, W, H * 85 // 100), "提示框"),
    ]:
        png = os.path.join(out, f"appleskin-{mode}.png")
        log = os.path.join(out, f"appleskin-{mode}.log")
        if os.path.exists(png):
            os.remove(png)
        err = shoot(f"appleskin:{mode}", png, log)
        if err:
            bad.append(f"{mode}：{err}（输出见 {log}）")
            continue
        im = Image.open(png).convert("RGB")
        if im.size != (W, H):
            bad.append(f"{mode}：截图大小是 {im.size}，不是 {(W, H)}")
            continue
        m = sum(1 for px in pixels(im) if magenta(px))
        n = count_in(im, colors, box)
        print(f"{mode}：品红色像素 {m}，{what}里外框颜色的像素 {n}")
        if m:
            bad.append(f"{mode}：截图里有 {m} 个缺失贴图的品红色像素")
        if n < 50:
            bad.append(f"{mode}：{what}里外框颜色的像素只有 {n} 个，AppleSkin 的图标可能没画出来")
        missing = [l.strip() for l in open(log, encoding="utf-8", errors="replace") if "找不到模组要画的贴图" in l]
        bad += [f"{mode}：{l}" for l in missing]
    for l in bad:
        print("不通过：", l)
    print("结果：", "通过" if not bad else "不通过")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
