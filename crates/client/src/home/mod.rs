//! 还写在引擎里的老模组的界面：机器面板（panel.rs，沉浸工程的在 ie.rs、通用机械的在 mek.rs），整页的（page.rs）。

pub mod cc;
pub mod circuit;
pub mod derrick;
pub mod draw;
pub mod ie;
pub mod iecfg;
pub mod mek;
pub mod mif;
pub mod page;
pub mod panel;
pub mod refining;
pub mod text;

pub use game::ui::Do;

pub fn inside(r: [f32; 4], at: [f32; 2]) -> bool {
    at[0] >= r[0] && at[0] < r[0] + r[2] && at[1] >= r[1] && at[1] < r[1] + r[3]
}
