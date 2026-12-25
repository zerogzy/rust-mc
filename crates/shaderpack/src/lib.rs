//! 光影包（OptiFine/Iris 格式）的读取，和着色器到 SPIR-V 的翻译。不碰渲染，不依赖引擎别的 crate。
//!
//! 用法：[`Source::open`] 读文件，[`Pack::load`] 解析，[`translate`] 翻译（[`translate_cached`] 带磁盘缓存）。
//! 规则照 Vulkan 版 Iris（26.4 分支，commit 82c5f0ad），有意不同的地方见 openspec 里 shaderpack-core 的 design.md。

pub mod cache;
pub mod directives;
pub mod env;
pub mod expr;
pub mod glsl;
pub mod idmap;
pub mod include;
pub mod lang;
pub mod menu;
pub mod options;
pub mod pack;
pub mod pp;
pub mod programs;
pub mod props;
pub mod shader_props;
pub mod shaderc;
pub mod pixels;
pub mod plan;
pub mod source;
pub mod translate;
pub mod uniforms;
pub mod values;

pub use cache::{CacheStatus, translate_cached};
pub use directives::{BufferDirectives, Directives, PackDirectives, ShadowDirectives, Target};
pub use env::{Env, Os};
pub use expr::{CustomUniforms, Value, ValueType};
pub use idmap::{BlockState, IdMaps, RenderLayer};
pub use lang::Languages;
pub use options::{OptionKind, OptionSet, OptionValue, ScreenElement};
pub use pack::Pack;
pub use programs::{Program, ProgramSet, Stage};
pub use shader_props::*;
pub use shaderc::Shaderc;
pub use source::Source;
pub use translate::{Manifest, Outcome, Translated, TranslatedProgram, translate, translate_with};

/// 一条错误，给人看的一句话；和源码有关的带「文件:行」。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn err<T>(s: impl Into<String>) -> Result<T> {
    Err(Error(s.into()))
}
