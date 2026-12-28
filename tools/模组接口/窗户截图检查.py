"""窗户模组的截图自测（openspec 变更 mod-registry 任务 13.1，design.md D13）。

跑两次 release 客户端（--offscreen，不读写存档和设置）：`--ui-test windows` 在超平坦世界里摆一排窗户，`--ui-test shot`
是同一个相机位置、不摆窗户的对照。检查：
1. 窗户那张截图里没有缺失贴图的品红色（模组贴图找不到时画的 0xF800F8 黑紫格，见 assets 的 missing_image）；
2. 两张截图在窗户那一带确实不一样（窗户真画出来了，不是空场景）；
3. 客户端没有报"窗户测试视图：没有方块"（窗户模组没装上）。

用法：python -I tools\\模组接口\\窗户截图检查.py <输出目录>
截图和客户端输出留在输出目录里，供人看。全部通过时退出码 0，否则 1。
"""
import os
import subprocess
import sys
import time

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = os.path.join(ROOT, "target", "release", "client.exe")
W, H = 1600, 900
# 相机：站在 (0.5, 64, 6.5)，朝北（yaw 180）略往下看；窗户摆在 z=0 的 x=-6..6、y=64..65
START = ["0.5", "64", "6.5", "180", "8"]


def shoot(mode, png, log):
    cmd = [EXE, "--mods", "mcwwindows", "--offscreen", "--ui-test", mode, "--no-minimap", "--time", "6000", "--size", f"{W}x{H}", "--fov", "70",
           "--start", *START, "--preset", "上次", "--out", png]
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
    """所有像素 (r, g, b)；Pillow 14 去掉 getdata，新版用 get_flattened_data。"""
    return list(getattr(im, "get_flattened_data", im.getdata)())


def magenta(px):
    r, g, b = px
    return r > 80 and b > 80 and g * 4 < min(r, b) and abs(r - b) * 4 < max(r, b)


def main():
    out = os.path.abspath(sys.argv[1])
    os.makedirs(out, exist_ok=True)
    print("client.exe 修改时间：", time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(os.path.getmtime(EXE))))
    shots = {}
    bad = []
    for mode in ["windows", "shot"]:
        png = os.path.join(out, f"windows-{mode}.png")
        log = os.path.join(out, f"windows-{mode}.log")
        if os.path.exists(png):
            os.remove(png)
        err = shoot(mode, png, log)
        if err:
            bad.append(f"{mode}：{err}（输出见 {log}）")
            continue
        shots[mode] = Image.open(png).convert("RGB")
    log = os.path.join(out, "windows-windows.log")
    if os.path.exists(log):
        missing = [l.strip() for l in open(log, encoding="utf-8", errors="replace") if "窗户测试视图：没有方块" in l]
        bad += missing
    if "windows" in shots:
        im = shots["windows"]
        n = sum(1 for px in pixels(im) if magenta(px))
        print(f"品红色像素：{n}")
        if n:
            bad.append(f"截图里有 {n} 个缺失贴图的品红色像素")
    if len(shots) == 2:
        a, b = shots["windows"], shots["shot"]
        # 窗户那一带：画面中间偏下的一条
        box = (0, H // 4, W, H * 3 // 4)
        pa, pb = pixels(a.crop(box)), pixels(b.crop(box))
        diff = sum(1 for x, y in zip(pa, pb) if sum(abs(x[i] - y[i]) for i in range(3)) > 30) / len(pa)
        print(f"窗户那一带和对照不一样的像素：{diff:.1%}")
        if diff < 0.02:
            bad.append(f"窗户那一带和对照图只差 {diff:.1%}，窗户可能没画出来")
    for l in bad:
        print("不通过：", l)
    print("结果：", "通过" if not bad else "不通过")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
