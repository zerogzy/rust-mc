//! 轻松建造和游戏外壳之间：按键（EffortlessClientManager.onKeyInput）、轮盘上点的、聊天 / 快捷栏上的字、声音。

use super::wheel::{Do, View, Wheel};
use super::{Line, Nudge, Out, Transform, pattern::Axis};
use crate::options::{Act, Bind, SND_BLOCK};
use crate::{WorldEdit, guns};
use world::blocks::reg;

impl crate::App {
    /// 轮盘上要显示的现状。
    pub(crate) fn eff_view(&self) -> View {
        let e = &self.camera.eff;
        let cfg = &self.options.effortless;
        View {
            mode: e.mode,
            features: cfg.features(e.mode),
            strategy: e.strategy,
            quick: e.quick,
            clip: e.clip,
            pattern: e.pattern.enabled,
            passive: cfg.passive,
            transformers: e.pattern.transformers.clone(),
        }
    }

    /// 轻松建造的键。返回 false = 不是它的。
    pub(crate) fn eff_act(&mut self, a: Act) -> bool {
        let click = |app: &mut Self| app.fx.sounds.click();
        match a {
            Act::EffRadial => {
                let key = match self.options.bind(Act::EffRadial) {
                    Bind::Key(k) => k,
                    _ => return true,
                };
                let view = self.eff_view();
                self.open_page(guns::ui::Page::Wheel(Box::new(Wheel::new(key, view))));
                // 轮盘不抓鼠标指针在中间
            }
            Act::EffUndo | Act::EffRedo => {
                click(self);
                self.camera.eff_history(a == Act::EffRedo, &mut WorldEdit(&mut self.streamer, &self.lod));
            }
            Act::EffToggleClip => {
                click(self);
                self.camera.eff.toggle_clip();
            }
            Act::EffTogglePattern => {
                click(self);
                self.camera.eff.toggle_pattern();
            }
            Act::EffToggleReplace => {
                click(self);
                self.camera.eff.toggle_replace();
            }
            Act::EffSettings | Act::EffEditClip | Act::EffEditPattern => {
                click(self);
                self.eff_screen(a);
            }
            Act::EffMoveLeft | Act::EffMoveRight | Act::EffMoveForward | Act::EffMoveBackward | Act::EffMoveUp | Act::EffMoveDown => {
                click(self);
                let n = match a {
                    Act::EffMoveLeft => Nudge::Left,
                    Act::EffMoveRight => Nudge::Right,
                    Act::EffMoveForward => Nudge::Forward,
                    Act::EffMoveBackward => Nudge::Backward,
                    Act::EffMoveUp => Nudge::Up,
                    _ => Nudge::Down,
                };
                self.camera.eff.nudge(n, &self.camera.player);
            }
            Act::EffRotateX | Act::EffRotateY | Act::EffRotateZ | Act::EffMirrorX | Act::EffMirrorY | Act::EffMirrorZ => {
                click(self);
                let t = match a {
                    Act::EffRotateX => Transform::Rotate(Axis::X),
                    Act::EffRotateY => Transform::Rotate(Axis::Y),
                    Act::EffRotateZ => Transform::Rotate(Axis::Z),
                    Act::EffMirrorX => Transform::Mirror(Axis::X),
                    Act::EffMirrorY => Transform::Mirror(Axis::Y),
                    _ => Transform::Mirror(Axis::Z),
                };
                self.camera.eff.transform(t);
            }
            _ => return false,
        }
        true
    }

    /// 设置、图案、剪贴板界面。
    pub(crate) fn eff_screen(&mut self, a: Act) {
        use super::screens::Screen;
        let (e, cfg, at) = (&self.camera.eff, &self.options.effortless, self.camera.player.pos);
        let screen = match a {
            Act::EffEditPattern => Screen::pattern(&e.pattern, cfg, at),
            Act::EffEditClip => Screen::clipboard(e.clip, &e.snapshot, cfg, at),
            _ => Screen::settings(cfg, at),
        };
        self.open_page(guns::ui::Page::Build(Box::new(screen)));
    }

    /// 轮盘 / 界面上点了什么。
    pub(crate) fn eff_do(&mut self, d: Do) {
        self.fx.sounds.click();
        let e = &mut self.camera.eff;
        match d {
            Do::Mode(m) => e.set_mode(m),
            Do::Scroll(back) => {
                let m = if back { e.mode.previous() } else { e.mode.next() };
                e.set_mode(m);
            }
            Do::Feature(f, v) => {
                let i = e.mode.index();
                let cfg = &mut self.options.effortless;
                if cfg.features.len() < super::MODES.len() {
                    cfg.features.resize(super::MODES.len(), Default::default());
                }
                cfg.features[i].set(f, v);
                e.reset();
                self.camera.apply_options(&self.options);
                self.save_options();
            }
            Do::NextStrategy => {
                e.strategy = e.strategy.next();
                e.reset();
            }
            Do::ToggleQuick => {
                e.quick = !e.quick;
                e.reset();
            }
            Do::ToggleClip => e.set_clip(!e.clip),
            Do::TogglePattern => {
                e.pattern.enabled = !e.pattern.enabled;
                e.reset();
            }
            Do::Undo | Do::Redo => self.camera.eff_history(d == Do::Redo, &mut WorldEdit(&mut self.streamer, &self.lod)),
            Do::EditClip | Do::EditPattern | Do::Settings => {
                self.close_page();
                self.eff_screen(match d {
                    Do::EditClip => Act::EffEditClip,
                    Do::EditPattern => Act::EffEditPattern,
                    _ => Act::EffSettings,
                });
            }
        }
        let view = self.eff_view();
        if let Some(guns::ui::Page::Wheel(w)) = self.gui.as_mut().and_then(|g| g.page.as_mut()) {
            w.view = view;
        }
    }

    /// 设置界面改了东西。
    pub(crate) fn eff_apply(&mut self, a: super::screens::Apply) {
        use super::screens::Apply;
        match a {
            Apply::Config(c) => {
                self.options.effortless = *c;
                self.camera.apply_options(&self.options);
                self.save_options();
            }
            Apply::Pattern(p) => {
                let e = &mut self.camera.eff;
                e.pattern = p;
                e.reset();
            }
            Apply::Clip(on, mut s) => {
                s.load();
                let e = &mut self.camera.eff;
                if e.clip != on {
                    e.set_clip(on);
                }
                e.snapshot = s;
                e.reset();
            }
        }
    }

    /// 轻松建造这一刻要说的、要响的。
    pub(crate) fn eff_out(&mut self) {
        let out = std::mem::take(&mut self.camera.eff.out);
        for o in out {
            match o {
                Out::Chat(l) => {
                    let now = self.camera.ticks;
                    if let Some(g) = self.gui.as_mut() {
                        let (text, color) = render(g, &l);
                        g.chat.add(text, color, now);
                    }
                }
                Out::Bar(l) => {
                    if let Some(g) = self.gui.as_mut() {
                        let (text, _) = render(g, &l);
                        // player.sendMessage(_, true)：一直显示到下一次换（空 = 清掉）
                        g.message = (text.clone(), if text.is_empty() { 0 } else { 60 });
                    }
                }
                Out::Sounds(list, at) => {
                    // playDelayed(sound, i)：第 i 声晚 i 刻（这里同一刻放，音量照原版）
                    for (kind, id, n) in list {
                        let b = reg().block(id);
                        let (name, volume, pitch) = match kind {
                            0 => (b.sounds[0], (b.volume + 1.0) / 2.0, b.pitch * 0.8),
                            2 => (b.sounds[2], (b.volume + 1.0) / 2.0, b.pitch * 0.8),
                            3 => (b.sounds[3], (b.volume + 1.0) / 2.0, b.pitch * 0.8),
                            _ => (b.sounds[3], (b.volume + 1.0) / 3.0, b.pitch * 0.5),
                        };
                        for _ in 0..n {
                            self.fx.sounds.play(SND_BLOCK, name, Some(at.as_vec3()), volume, pitch);
                        }
                    }
                }
                Out::Tick(at) => {
                    let b = reg().block(world::AIR);
                    self.fx.sounds.play(SND_BLOCK, b.sounds[3], Some(at.as_vec3()), (b.volume + 1.0) / 2.0 * 0.1, b.pitch * 0.2);
                }
                Out::Swing => self.camera.hands.swing.start(),
                Out::ToolBroke => {
                    let r = self.fx.sounds.rand();
                    self.fx.sounds.play(crate::options::SND_PLAYER, "entity.item.break", None, 0.8, 0.8 + r * 0.4);
                }
                Out::History(s) => {
                    let h = &mut self.options.effortless.history;
                    h.insert(0, s);
                    h.truncate(super::CLIP_HISTORY);
                    self.save_options();
                    let cfg = &self.options.effortless;
                    if let Some(guns::ui::Page::Build(b)) = self.gui.as_mut().and_then(|g| g.page.as_mut()) {
                        b.set_history(cfg);
                    }
                }
            }
        }
    }
}

/// 一行字翻译出来：(文字, 主色)。片段以 \0 开头的是原文；参数以 effortless. 开头的也翻译。
pub fn render(g: &crate::gui::Gui, l: &Line) -> (String, u32) {
    let mut s = String::new();
    let mut color = 0xFFFFFF;
    for (k, c, args) in &l.0 {
        match k.strip_prefix('\u{0}') {
            Some(raw) => s.push_str(raw),
            None => {
                let args: Vec<String> = args.iter().map(|a| if a.starts_with("effortless.") || a.starts_with("key.") { g.tr(a) } else { a.clone() }).collect();
                let refs: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
                s.push_str(&g.fill(k, &refs));
                color = *c;
            }
        }
    }
    (s, 0xFF00_0000 | color)
}
