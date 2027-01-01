# 用本机的 26.3 官方 jar 算互相引用的标签，写到 crates/world/tests/data/tag_order.jsonl。要 JDK 25（不动系统的 JAVA_HOME）。
#   ./标签.sh         重新导出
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
mkdir "$BUILD/classes" "$BUILD/packs"
"$JDK/bin/javac" -encoding UTF-8 -nowarn -cp "$CP" -d "$(cygpath -w "$BUILD/classes")" TagDump.java
OUT=$(cd ../../crates/world/tests/data && pwd)
cd "$BUILD"
"$JDK/bin/java" -Xmx512m -Dstdout.encoding=UTF-8 -cp "$(cygpath -w "$BUILD/classes");$CP" TagDump "$(cygpath -w "$OUT")\tag_order.jsonl" "$(cygpath -w "$BUILD/packs")"
