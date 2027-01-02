# 用本机的 26.3 官方 jar 按固定种子掷全部战利品表、给怪物的初始装备附魔，写到 crates/sim/tests/data/ 的 loot_rolls.tsv、spawn_enchants.tsv。要 JDK 25（不动系统的 JAVA_HOME）。
#   ./战利品.sh         重新导出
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
"$JDK/bin/javac" -encoding UTF-8 -nowarn -cp "$CP" -d "$(cygpath -w "$BUILD")" LootDump.java
OUT=$(cd ../../crates/sim/tests/data && pwd)
cd "$BUILD"
"$JDK/bin/java" -Xmx2g -Dstdout.encoding=UTF-8 -cp "$(cygpath -w "$BUILD");$CP" LootDump "$(cygpath -w "$OUT")\loot_rolls.tsv" "$(cygpath -w "$OUT")\spawn_enchants.tsv"
