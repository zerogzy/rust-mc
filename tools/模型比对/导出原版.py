"""原版取证：用 1.21.1 原版客户端（只装 Create + 航空学 + Sable + 取证 mod）跑一个导出任务，结果写到 research\\参考数据\\<任务>\\。

用法（任何目录都行）：
    python -I tools\\模型比对\\导出原版.py winch            # 先编译取证 mod 再跑
    python -I tools\\模型比对\\导出原版.py winch --no-build

会弹出原版游戏窗口（标题画面出来后自己最小化），建一个超平坦世界 model_ref，导出完自己退出，世界随后删掉。
游戏启动参数照抄 MC-1.21.1-底层改写\\客户端\\launch.args，只换游戏目录、内存、加两个 -D。
"""
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parent.parent                       # 桌面\rust-mc
DESKTOP = PROJECT.parent
SRC_CLIENT = next(p for p in DESKTOP.iterdir() if (p / "客户端" / "launch.args").exists()) / "客户端"
GAME = HERE / "原版客户端" / "游戏目录"
JAVA = Path(r"C:\Program Files\Eclipse Adoptium\jdk-21.0.11.10-hotspot\bin\java.exe")


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        sys.exit(2)
    task = sys.argv[1]
    out = PROJECT / "research" / "参考数据" / task

    if "--no-build" not in sys.argv:
        r = subprocess.run(["pwsh", "-NoProfile", "-File", str(HERE / "build.ps1")])
        if r.returncode:
            sys.exit("编译取证 mod 失败")

    # 游戏目录：只放要用的 mod
    (GAME / "mods").mkdir(parents=True, exist_ok=True)
    shutil.copy2(HERE / "build" / "modelref.jar", GAME / "mods" / "modelref.jar")
    opts = GAME / "options.txt"
    if not opts.exists():
        lines = (SRC_CLIENT / "游戏目录" / "options.txt").read_text(encoding="utf-8").splitlines()
        fix = {"pauseOnLostFocus": "false", "renderDistance": "4", "simulationDistance": "5", "fullscreen": "false", "soundCategory_master": "0.0"}
        lines = [f"{l.split(':', 1)[0]}:{fix[l.split(':', 1)[0]]}" if l.split(":", 1)[0] in fix else l for l in lines]
        opts.write_text("\n".join(lines) + "\n", encoding="utf-8")
    world = GAME / "saves" / "model_ref"
    shutil.rmtree(world, ignore_errors=True)

    # 只跑一部分（MODELREF_ONLY）时保留其余的结果，只换这次跑的那几个文件
    if out.exists() and not os.environ.get("MODELREF_ONLY"):
        shutil.rmtree(out)
    out.mkdir(parents=True, exist_ok=True)
    (out / "_status.txt").unlink(missing_ok=True)

    # 启动参数（原文件是 GBK）
    args = (SRC_CLIENT / "launch.args").read_text(encoding="gbk")
    src_game = str(SRC_CLIENT / "游戏目录").replace("\\", "\\\\")
    if src_game not in args:
        sys.exit("launch.args 里找不到原游戏目录，格式变了？")
    args = args.replace(src_game, str(GAME).replace("\\", "\\\\"))
    args = args.replace('"-Xmx8G"', '"-Xmx4G"').replace('"-Xms8G"', '"-Xms2G"')
    extra = f'"-Dmodelref.run={task}" "-Dmodelref.out={str(out)}" '.replace("\\", "\\\\")
    # 任务参数：环境变量 MODELREF_ONLY（ber 任务只跑这几个方块实体类型，逗号分隔）
    if os.environ.get("MODELREF_ONLY"): extra += f'"-Dmodelref.only={os.environ["MODELREF_ONLY"]}" ' 
    # 场景录制：场景文件 tools\模型比对\场景\<MODELREF_SCENARIOS 或 create>.json
    if task == "scenario":
        sf = HERE / "场景" / ((os.environ.get("MODELREF_SCENARIOS") or "create") + ".json")
        extra += f'"-Dmodelref.scenarios={str(sf)}" '.replace("\\", "\\\\")
    args = extra + args
    argfile = HERE / "原版客户端" / "launch-modelref.args"
    argfile.write_text(args, encoding="gbk")

    t0 = time.time()
    log = HERE / "原版客户端" / "last-run.log"
    with open(log, "w", encoding="utf-8", errors="replace") as f:
        r = subprocess.run([str(JAVA), f"@{argfile}"], cwd=GAME, stdout=f, stderr=subprocess.STDOUT, timeout=1800)
    status = (out / "_status.txt").read_text().strip() if (out / "_status.txt").exists() else "没有结果"
    shutil.rmtree(world, ignore_errors=True)
    print(f"{task}: {status}，用时 {time.time() - t0:.0f} 秒，退出码 {r.returncode}，日志 {log}")
    if status != "ok":
        sys.exit(1)
    size = sum(p.stat().st_size for p in out.rglob("*") if p.is_file())
    print(f"输出 {out}（{len(list(out.rglob('*.json')))} 个 JSON，{size / 1e6:.1f} MB）")


if __name__ == "__main__":
    main()
