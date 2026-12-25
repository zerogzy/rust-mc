# 从本机的 26.3 官方 jar 导出方块表（crates/levelgen/src/feature/blocks.txt）和地物的对照数据（crates/levelgen/tests/data/features/）。
# 要 JDK 25（不动系统的 JAVA_HOME）。用法：./导出.sh [输出的方块表 输出的目录]，不给就写到上面两处。
#   ./导出.sh spawn [文件]   只导出出生区块和世界出生点（crates/game/tests/data/vanilla_spawn.txt）
# JDK 和游戏目录用环境变量改：RMC_JDK（默认 ../../../jdk/jdk-25.0.5.1+2）、RMC_MC（默认 ~/horizon-tools/minecraft-26.3）
# 和 tools/地形导出 共用 Gen.java。
set -euo pipefail
cd "$(dirname "$0")"
JDK=${RMC_JDK:-$(cd ../../.. && pwd)/jdk/jdk-25.0.5.1+2}
MC=${RMC_MC:-$HOME/horizon-tools/minecraft-26.3}
JAR=$MC/versions/26.3/26.3.jar
[ -x "$JDK/bin/java" ] || [ -x "$JDK/bin/java.exe" ] || { echo "找不到 JDK：$JDK" >&2; exit 1; }
[ -f "$JAR" ] || { echo "找不到官方 jar：$JAR" >&2; exit 1; }
MAIN=Dump
if [ "${1:-}" = spawn ]; then MAIN=Spawn; shift; [ $# -le 1 ] || { echo "用法：$0 spawn [文件]" >&2; exit 1; }
else [ $# -eq 0 ] || [ $# -eq 2 ] || { echo "用法：$0 [方块表 目录]，或 $0 spawn [文件]" >&2; exit 1; }; fi
CRATE=$(cd ../../crates/levelgen && pwd)
SPAWN=$(cygpath -aw "${1:-$CRATE/../game/tests/data/vanilla_spawn.txt}")
TABLE=$(cygpath -aw "${1:-$CRATE/src/feature/blocks.txt}")
OUT=$(cygpath -aw "${2:-$CRATE/tests/data/features}")
CP="$( { echo "$JAR"; find "$MC/libraries" -name '*.jar'; } | cygpath -w -f - | tr '\n' ';')"
BUILD=$(mktemp -d)
trap 'rm -rf "$BUILD"' EXIT
"$JDK/bin/javac" -encoding UTF-8 -nowarn -cp "$CP" -d "$(cygpath -w "$BUILD")" ../地形导出/Gen.java Region.java Dump.java Spawn.java
cd "$BUILD"
[ $MAIN = Dump ] && ARGS=("$TABLE" "$OUT") || ARGS=("$SPAWN")
"$JDK/bin/java" -Xmx4g -Djava.util.concurrent.ForkJoinPool.common.parallelism=3 -DMC_DEBUG_ENABLED=true -DMC_DEBUG_DISABLE_ORE_VEINS=true -Dstdout.encoding=UTF-8 -Dstderr.encoding=UTF-8 \
  --sun-misc-unsafe-memory-access=allow -cp "$(cygpath -w "$BUILD");$CP" $MAIN "${ARGS[@]}"
