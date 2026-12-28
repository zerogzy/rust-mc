//! 模组做成单独的 dll（openspec 变更 mod-dll）：`mods/<id>/dll` 里写一句 [`export_mod!`](crate::export_mod)，
//! 游戏启动时由 `modload` 从模组目录里装。

use crate::ModDef;

/// 模组自带的资源：（jar 里的路径，内容）。
pub type Files = &'static [(&'static str, &'static [u8])];

/// 一个模组交出来的东西。
#[derive(Clone, Copy)]
pub struct Plugin {
    pub def: &'static ModDef,
    pub resources: Files,
}

/// 引擎的编号，见 `build.rs`。
pub const ENGINE: &str = env!("RMC_ENGINE_BUILD");

/// 说明书（[`stamp`]）的开头，在 dll 文件里按它找。
pub const MAGIC: &str = "rmc-mod-stamp-1\n";

/// 说明书占多少字节，后面用 0 补齐。
pub const STAMP: usize = 512;

/// 写在 dll 里的说明书：id、依赖、是给哪个引擎编的、自己的编号、连着哪些模组 dll。装之前直接从文件里读，不用先装进来。
/// 每行 `<名字>=<值>`，几个值用逗号隔开。写不下时编译不过。
pub const fn stamp(def: &ModDef, build: &str, links: &str) -> [u8; STAMP] {
    const fn put(out: &mut [u8; STAMP], mut at: usize, s: &str) -> usize {
        let s = s.as_bytes();
        let mut i = 0;
        while i < s.len() {
            out[at] = s[i];
            at += 1;
            i += 1;
        }
        at
    }
    let mut out = [0; STAMP];
    let mut at = put(&mut out, 0, MAGIC);
    at = put(&mut out, at, "id=");
    at = put(&mut out, at, def.id);
    at = put(&mut out, at, "\ndeps=");
    let mut i = 0;
    while i < def.deps.len() {
        if i > 0 {
            at = put(&mut out, at, ",");
        }
        at = put(&mut out, at, def.deps[i]);
        i += 1;
    }
    at = put(&mut out, at, "\nengine=");
    at = put(&mut out, at, ENGINE);
    at = put(&mut out, at, "\nbuild=");
    at = put(&mut out, at, build);
    at = put(&mut out, at, "\nlinks=");
    at = put(&mut out, at, links);
    at = put(&mut out, at, "\n");
    // 最后留一个 0，读的人才知道到哪里为止
    assert!(at < STAMP);
    out
}

/// 只看它的地址：模组和游戏用的是不是同一份引擎。不是（可执行程序忘了写 `use engine as _;`，把引擎静态连了进去）时，
/// 模组登记的东西游戏看不到。
pub static ANCHOR: u8 = 1;

/// 入口函数交出来的。
pub struct Handed {
    pub plugin: Plugin,
    pub anchor: &'static u8,
}

/// 入口函数的类型。用的是 Rust 的调用约定，[`ENGINE`] 对得上才能调。
pub type Entry = fn() -> Handed;

/// 入口函数在 dll 里的名字。
pub const ENTRY: &str = "rmc_mod";

/// 导出本模组的入口和说明书：`export_mod!(MOD)`，自带资源的写 `export_mod!(MOD, RESOURCES)`。
#[macro_export]
macro_rules! export_mod {
    ($def:expr) => {
        $crate::export_mod!($def, &[]);
    };
    ($def:expr, $files:expr) => {
        #[unsafe(no_mangle)]
        pub static RMC_MOD_STAMP: [u8; $crate::plugin::STAMP] = $crate::plugin::stamp(&$def, env!("RMC_MOD_BUILD"), env!("RMC_MOD_LINKS"));

        #[unsafe(no_mangle)]
        pub fn rmc_mod() -> $crate::plugin::Handed {
            $crate::plugin::Handed { plugin: $crate::plugin::Plugin { def: &$def, resources: $files }, anchor: &$crate::plugin::ANCHOR }
        }
    };
}
