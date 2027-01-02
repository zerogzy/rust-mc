"""新世界的存档自测（openspec 变更 mod-registry 任务 13.1，design.md D13）。

用 release 客户端 `--world rmc-test-windows-<进程号>` 开一个新世界，`--ui-test windows` 摆一排窗户，截图后退出（退出时存档），
然后检查 `run/saves/<世界>/`：
1. `world.json` 和主世界的 `dimensions/minecraft/overworld/level.json` 的 `version` 是 4；
2. 主世界的每个区域文件（`dimensions/minecraft/overworld/region/r.X.Z.bin`）头里的版本是 4，方块名表里每个名字都带 `:`（完整 id，design.md D5），而且有窗户模组的名字；
跑完删掉这个世界（只删自己建的 rmc-test- 目录）。

用法：python -I tools\\模组接口\\新世界存档检查.py <输出目录>
截图和客户端输出留在输出目录里。全部通过时退出码 0，否则 1。
"""
import json
import os
import shutil
import struct
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = os.path.join(ROOT, "target", "release", "client.exe")
SAVES = os.path.join(ROOT, "run", "saves")


def names_in_region(path):
    """区域文件（crates/server/src/world/save.rs 的 encode）：MCSV、版本 u32、名表个数 u32、每个名字 u16 长度 + UTF-8。"""
    b = open(path, "rb").read()
    if b[:4] != b"MCSV":
        raise ValueError("不是存档文件")
    version, n = struct.unpack_from("<II", b, 4)
    at, names = 12, []
    for _ in range(n):
        (l,) = struct.unpack_from("<H", b, at)
        names.append(b[at + 2:at + 2 + l].decode("utf-8"))
        at += 2 + l
    return version, names


def main():
    out = os.path.abspath(sys.argv[1])
    os.makedirs(out, exist_ok=True)
    name = f"rmc-test-windows-{os.getpid()}"
    world = os.path.join(SAVES, name)
    if os.path.exists(world):
        print("测试世界已经存在，不覆盖：", world)
        sys.exit(1)
    print("client.exe 修改时间：", time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(os.path.getmtime(EXE))))
    bad = []
    try:
        png = os.path.join(out, "new-world.png")
        log = os.path.join(out, "new-world.log")
        cmd = [EXE, "--mods", "mcwwindows", "--offscreen", "--world", name, "--ui-test", "windows", "--no-minimap", "--time", "6000",
               "--start", "0.5", "64", "6.5", "180", "8", "--preset", "上次", "--out", png]
        with open(log, "w", encoding="utf-8") as f:
            p = subprocess.Popen(cmd, cwd=ROOT, stdout=f, stderr=subprocess.STDOUT)
            try:
                p.wait(timeout=180)
            except subprocess.TimeoutExpired:
                p.kill()  # 只结束自己启动的这个进程
                p.wait()
                bad.append("客户端超时")
        print("客户端退出码：", p.returncode)
        overworld = os.path.join(world, "dimensions", "minecraft", "overworld")
        for p in (os.path.join(world, "world.json"), os.path.join(overworld, "level.json")):
            n = os.path.basename(p)
            if not os.path.exists(p):
                bad.append(f"没有写出 {n}")
                continue
            with open(p, encoding="utf-8") as f:
                v = json.load(f).get("version")
            print(f"{n} 的 version：", v)
            if v != 4:
                bad.append(f"{n} 的 version 是 {v}，应是 4")
        rdir = os.path.join(overworld, "region")
        files = sorted(f for f in os.listdir(rdir) if f.endswith(".bin")) if os.path.isdir(rdir) else []
        if not files:
            bad.append("没有区域文件（摆的窗户没存下来）")
        all_names = set()
        for f in files:
            v, names = names_in_region(os.path.join(rdir, f))
            all_names.update(names)
            short = [n for n in names if ":" not in n]
            print(f"{f}：版本 {v}，名表 {len(names)} 个")
            if v != 4:
                bad.append(f"{f} 的版本是 {v}，应是 4")
            if short:
                bad.append(f"{f} 的名表里有不带 : 的名字：{short}")
        mod = sorted(n for n in all_names if n.startswith("mcwwindows:"))
        print("名表里窗户模组的名字：", len(mod), mod[:5])
        if files and not mod:
            bad.append("名表里没有窗户模组的名字")
    finally:
        if os.path.basename(world).startswith("rmc-test-") and os.path.isdir(world):
            shutil.rmtree(world)
            print("已删除测试世界：", world)
    for l in bad:
        print("不通过：", l)
    print("结果：", "通过" if not bad else "不通过")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
