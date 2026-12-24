# 从本机的 26.3 官方 jar 导出世界生成的对照数据，写到 crates/levelgen/tests/data/。要 JDK 25（不动系统的 JAVA_HOME）。
#   ./导出.sh           重新导出
#   ./导出.sh Probe     量底层取法和完整取法的地表差多少（design.md D7），只打印
# JDK 和游戏目录用环境变量改：RMC_JDK（默认 ../../../jdk/jdk-25.0.5.1+2）、RMC_MC（默认 ~/horizon-tools/minecraft-26.3）
set -euo pipefail
cd "$(dirname "$0")"
JDK=${RMC_JDK:-$(cd ../../.. && pwd)/jdk/jdk-25.0.5.1+2}
MC=${RMC_MC:-$HOME/horizon-tools/minecraft-26.3}
JAR=$MC/versions/26.3/26.3.jar
[ -x "$JDK/bin/java" ] || [ -x "$JDK/bin/java.exe" ] || { echo "找不到 JDK：$JDK" >&2; exit 1; }
[ -f "$JAR" ] || { echo "找不到官方 jar：$JAR" >&2; exit 1; }
CP="$( { echo "$JAR"; find "$MC/libraries" -name '*.jar'; } | cygpath -w -f - | tr '\n' ';')"
MAIN=${1:-Dump}
case $MAIN in Dump|Probe) ;; *) echo "只有 Dump 和 Probe：$MAIN" >&2; exit 1;; esac
BUILD=$(mktemp -d)
trap 'rm -rf "$BUILD"' EXIT
"$JDK/bin/javac" -encoding UTF-8 -nowarn -cp "$CP" -d "$(cygpath -w "$BUILD")" Gen.java "$MAIN.java"
SRC=$(pwd)
OUT=$(cd ../../crates/levelgen/tests/data 2>/dev/null && pwd || echo "")
cd "$BUILD"
# 矿脉规则关掉（本变更不做），用的是原版自己的调试开关
"$JDK/bin/java" -Xmx2g -Djava.util.concurrent.ForkJoinPool.common.parallelism=3 -DMC_DEBUG_ENABLED=true -DMC_DEBUG_DISABLE_ORE_VEINS=true -Dstdout.encoding=UTF-8 \
  -cp "$(cygpath -w "$BUILD");$CP" "$MAIN" "$(cygpath -w "$SRC")" "$( [ -n "$OUT" ] && cygpath -w "$OUT" || echo - )"
