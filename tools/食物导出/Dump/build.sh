# 编译 fooddump.jar（照 MC-1.21.1-底层改写\基准测试mod\build.ps1）
set -e
H="$(cd "$(dirname "$0")" && pwd)"
R="/c/Users/12953/Desktop/MC-1.21.1-底层改写"
JDK="/c/Program Files/Eclipse Adoptium/jdk-21.0.11.10-hotspot/bin"
rm -rf "$H/build"; mkdir -p "$H/build/classes"
CP="$(cygpath -w "$R/mc-rewrite/projects/neoforge/build/classes/java/main")"
while IFS= read -r j; do CP="$CP;$(cygpath -w "$j")"; done < <(find "$R/测试服/libraries" -name '*.jar')
printf '%s\n' -encoding UTF-8 --release 21 -nowarn -d "$(cygpath -w "$H/build/classes")" -cp "\"${CP//\\//}\"" > "$H/build/javac.args"
find "$H/src" -name '*.java' | while read f; do echo "\"$(cygpath -m "$f")\""; done >> "$H/build/javac.args"
"$JDK/javac.exe" "@$(cygpath -w "$H/build/javac.args")"
cp -r "$H/resources/." "$H/build/classes/"
"$JDK/jar.exe" --create --file "$(cygpath -w "$H/build/fooddump.jar")" -C "$(cygpath -w "$H/build/classes")" .
echo built
