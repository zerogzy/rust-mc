//! 挑出要跑 Java 的 jar（design.md D2）。

use modjar::ModJar;

/// jar 要不要桥来跑。
#[derive(Debug, PartialEq, Eq)]
pub enum Pick {
    /// 要跑：带 `@Mod` 的候选类名（点分隔）。常量池里提到这个注解的都算，真正带没带由 Java 那边看。
    Run(Vec<String>),
    /// 带 Mixin 配置，跳过。
    Mixin,
    /// 里面没有 `@Mod` 类，不归桥管。
    NotJava,
}

/// 看一个 jar。
pub fn pick(j: &ModJar) -> Pick {
    let mut entries = Vec::new();
    for name in j.list("") {
        if !name.ends_with(".class") || name.starts_with("META-INF/") || reserved(&name) {
            continue;
        }
        if j.read(&name).is_some_and(|b| mentions_mod(&b)) {
            entries.push(name[..name.len() - ".class".len()].replace('/', "."));
        }
    }
    if entries.is_empty() {
        Pick::NotJava
    } else if has_mixin(j) {
        Pick::Mixin
    } else {
        Pick::Run(entries)
    }
}

/// 模组 jar 里这些包的类不认：桥自己的、JDK 的。
pub fn reserved(path: &str) -> bool {
    ["net/minecraft/", "net/neoforged/", "com/mojang/", "rmc/", "java/", "javax/", "jdk/", "sun/"].iter().any(|p| path.starts_with(p))
}

fn mentions_mod(class: &[u8]) -> bool {
    // 常量池里的字符串原样存在类文件里，直接找字节
    const NEEDLE: &[u8] = b"Lnet/neoforged/fml/common/Mod;";
    class.windows(NEEDLE.len()).any(|w| w == NEEDLE)
}

/// 三种写法：`neoforge.mods.toml` 的 `[[mixins]]`、MANIFEST 的 `MixinConfigs`、jar 根目录的 `*.mixins.json`。
fn has_mixin(j: &ModJar) -> bool {
    let text = |n: &str| j.read(n).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    toml_has_mixins(&text("META-INF/neoforge.mods.toml"))
        || text("META-INF/MANIFEST.MF").lines().any(|l| l.starts_with("MixinConfigs:"))
        || j.list("").iter().any(|n| !n.contains('/') && n.ends_with(".mixins.json"))
}

fn toml_has_mixins(t: &str) -> bool {
    t.lines().any(|l| l.split('#').next().unwrap_or("").split_whitespace().collect::<String>() == "[[mixins]]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixins_table_header() {
        assert!(toml_has_mixins("[[mods]]\nmodId=\"a\"\n[[mixins]] # x\nconfig=\"a.json\"\n"));
        assert!(toml_has_mixins("  [[ mixins ]]\n"));
        assert!(!toml_has_mixins("# [[mixins]]\n[[mods]]\n"));
    }

    #[test]
    fn mod_annotation_in_constant_pool() {
        assert!(mentions_mod(b"\x01\x00\x1eLnet/neoforged/fml/common/Mod;\x01"));
        assert!(!mentions_mod(b"Lnet/neoforged/fml/common/Mod$EventBusSubscriber;"));
    }
}
