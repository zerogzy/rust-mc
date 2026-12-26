# 从本机的 26.3 官方 jar 导出随机序列的对照数，写到 crates/sim/tests/data/random_sequences.tsv。要 JDK 25（不动系统的 JAVA_HOME）。
#   ./随机序列.sh         重新导出
# JDK 和游戏目录用环境变量改：RMC_JDK（默认 ../../../jdk/jdk-25.0.5.1+2）、RMC_MC（默认 ~/horizon-tools/minecraft-26.3）
set -euo pipefail
cd "$(dirname "$0")"
[ $# -eq 0 ] || { echo "不收参数：$*" >&2; exit 1; }
JDK=${RMC_JDK:-$(cd ../../.. && pwd)/jdk/jdk-25.0.5.1+2}
MC=${RMC_MC:-$HOME/horizon-tools/minecraft-26.3}
JAR=$MC/versions/26.3/26.3.jar
[ -x "$JDK/bin/java" ] || [ -x "$JDK/bin/java.exe" ] || { echo "找不到 JDK：$JDK" >&2; exit 1; }
[ -f "$JAR" ] || { echo "找不到官方 jar：$JAR" >&2; exit 1; }
CP="$( { echo "$JAR"; find "$MC/libraries" -name '*.jar'; } | cygpath -w -f - | tr '\n' ';')"
BUILD=$(mktemp -d)
trap 'rm -rf "$BUILD"' EXIT
"$JDK/bin/javac" -encoding UTF-8 -nowarn -cp "$CP" -d "$(cygpath -w "$BUILD")" RandomDump.java
OUT=../../crates/sim/tests/data
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
cd "$BUILD"
"$JDK/bin/java" -Xmx512m -Dstdout.encoding=UTF-8 -cp "$(cygpath -w "$BUILD");$CP" RandomDump "$(cygpath -w "$OUT")\random_sequences.tsv"
