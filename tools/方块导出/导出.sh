# 重新导出 crates/world/data/blocks.bin（要 JDK 25 和 26.3 客户端 jar + libraries）
set -e
cd "$(dirname "$0")"
T=/c/Users/12953/horizon-tools
JAR=$T/minecraft-26.3/versions/26.3/26.3.jar
CP="$(cygpath -w $JAR)"
for j in $(find $T/minecraft-26.3/libraries -name '*.jar'); do CP="$CP;$(cygpath -w $j)"; done
OUT=../../crates/world/data
mkdir -p $OUT ../../crates/sim/data build
$T/jdk-25/bin/javac -encoding UTF-8 -nowarn -cp "$CP" -d build Dump.java
$T/jdk-25/bin/java -Dstdout.encoding=UTF-8 -cp "build;$CP" Dump "$(cygpath -w $JAR)" $OUT/blocks.bin build/items.txt
$T/jdk-25/bin/javac -encoding UTF-8 -nowarn -cp "$CP" -d build MapColors.java
$T/jdk-25/bin/java -cp "build;$CP" MapColors $OUT/mapcolor.txt
python vanilla_tags.py "$(cygpath -w $JAR)" $OUT/vanilla_tags.json
python rules.py "$(cygpath -w $JAR)" $OUT/blocks.bin build/items.txt ../../crates/sim/data/rules.json
rm -rf build logs
