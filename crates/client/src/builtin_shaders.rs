//! 内置光影的开关（openspec 变更 builtin-shaders）：默认关，关着就是原版的三个模块，F7 面板打不开。
//! 命令行带 `--preset` 时这次运行当作开着。

use crate::{App, LAST_PRESET, options, paths, save_last_preset};

/// 开着没有。
pub(crate) fn on(preset: Option<&str>, options: &options::Options) -> bool {
    preset.is_some() || options.builtin_shaders
}

/// `presets/<名字>.json` 里存的，没有这个文件或读不懂时是 None。
pub(crate) fn last(preset: Option<&str>) -> Option<serde_json::Value> {
    let file = paths::presets().join(format!("{}.json", preset.unwrap_or(LAST_PRESET)));
    std::fs::read_to_string(file).ok().and_then(|s| serde_json::from_str(&s).ok())
}

impl App {
    pub(crate) fn builtin_shaders(&self) -> bool {
        on(self.args.preset.as_deref(), &self.options)
    }

    /// 视频设置里拨了开关：开 = 读回上次调的，关 = 先存下来再换回原版的三个。
    pub(crate) fn switch_builtin_shaders(&mut self) {
        // 带着 --preset 的这次运行一直是开着的
        if self.args.preset.is_some() {
            return;
        }
        let on = self.options.builtin_shaders;
        if !on {
            self.keep_shaders(true);
            self.panel_open = false;
        }
        let Some(r) = self.renderer.as_mut() else { return };
        let last = if on { last(None) } else { None };
        // 渲染线程停了的话，下一帧会报
        let _ = r.post(move |p| match last {
            Some(v) => {
                p.load_json(&v);
            }
            None if !on => p.reset(),
            None => {}
        });
    }

    /// 把现在的光影存成“上次”。`was_on` = 现在画着的是内置光影；关着的时候画的是原版，存下去会盖掉用户调好的。
    pub(crate) fn keep_shaders(&mut self, was_on: bool) {
        if let Some(r) = self.renderer.as_mut()
            && let Ok(Ok(s)) = r.post(|p| serde_json::to_string_pretty(&p.to_json()))
        {
            save_last_preset(&paths::presets(), self.automated, self.args.preset.as_deref(), was_on, &s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// builtin-shaders / 内置光影的开关 / 默认关
    #[test]
    fn off_by_default() {
        let mut o = options::Options::default();
        assert!(!on(None, &o));
        assert!(!on(None, &serde_json::from_str("{}").expect("旧的设置文件没有这一项")));
        assert!(on(Some("上次"), &o), "带 --preset 的这次运行当作开着");
        o.builtin_shaders = true;
        assert!(on(None, &o));
    }
}
