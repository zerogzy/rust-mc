//! 调试：`debug`、`perf`、`jfr`，照抄原版 26.3 `DebugCommand`、`PerfCommand`、`JfrCommand` 和 `MinecraftServer` 里的
//! `startTimeProfiler`、`startRecordingMetrics`（openspec 变更 commands-chat，design.md D6）。
//! 改动：没有 JVM，飞行记录开不起来，报原版那时的错；`perf` 的报告里是每刻的间隔，没有逐项的采样。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::exec::{Ctx, Exec};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{Commands, Host, err};
use crate::gamerules::Rule;
use crate::hooks::command::PermissionLevel;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::time::Instant;

pub fn nodes(dedicated: bool) -> Vec<Node> {
    let mut all = vec![
        lit("debug")
            .level(PermissionLevel::Admins)
            .then(lit("start").run(start))
            .then(lit("stop").run(stop))
            .then(lit("function").level(PermissionLevel::Admins).then(arg("name", Ty::Function).exec(Exec::Trace))),
        lit("jfr")
            .level(PermissionLevel::Owners)
            .then(lit("start").run(|_, _, _| Err(err("commands.jfr.start.failed", &[]))))
            .then(lit("stop").run(|_, _, _| Err(err("commands.jfr.dump.failed", &["Not currently profiling"])))),
    ];
    if dedicated {
        all.push(lit("perf").level(PermissionLevel::Owners).then(lit("start").run(perf_start)).then(lit("stop").run(perf_stop)));
    }
    all
}

/// 正在进行的计时（`TimeProfiler`、`ActiveMetricsRecorder`）。
#[derive(Default)]
pub(in crate::commands) struct Profiling {
    /// 走过几刻（`MinecraftServer.tickCount`）。
    ticks: u64,
    /// `debug start` 以后，等下一刻开头才真的开始（`debugCommandProfilerDelayStart`）。
    timer_waits: bool,
    timer: Option<(Instant, u64)>,
    /// 同上（`willStartRecordingMetrics`）。
    perf_waits: bool,
    perf: Option<Perf>,
}

#[derive(Default)]
struct Perf {
    /// 每刻开头的时刻。
    at: Vec<Instant>,
    stop: bool,
}

/// `ActiveMetricsRecorder.PROFILING_MAX_DURATION_SECONDS` 是 10 秒，按刻数算。
const PERF_TICKS: usize = 200;

fn start(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let p = &mut c.cmds.profiling;
    if p.timer_waits || p.timer.is_some() {
        return Err(err("commands.debug.alreadyRunning", &[]));
    }
    p.timer_waits = true;
    c.success(s, "commands.debug.started", &[]);
    Ok(0)
}

fn stop(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    let p = &mut c.cmds.profiling;
    if !p.timer_waits && p.timer.is_none() {
        return Err(err("commands.debug.notRunning", &[]));
    }
    // 还没走到下一刻就停：原版得到空的结果（0 除以 0），也没有取消，下一刻照样开始
    let (seconds, ticks) = p.timer.take().map_or((0.0, 0), |(t, n)| (t.elapsed().as_secs_f64(), p.ticks - n));
    let tps = ticks as f64 / seconds;
    c.success(s, "commands.debug.stopped", &[&format!("{seconds:.2}"), &ticks.to_string(), &format!("{tps:.2}")]);
    Ok(tps as i32)
}

fn perf_start(c: &mut Ctx, s: &Source, _: &Args) -> Res<i32> {
    if c.cmds.profiling.perf.is_some() {
        return Err(err("commands.perf.alreadyRunning", &[]));
    }
    c.cmds.profiling.perf_waits = true;
    c.success(s, "commands.perf.started", &[]);
    Ok(0)
}

fn perf_stop(c: &mut Ctx, _: &Source, _: &Args) -> Res<i32> {
    match &mut c.cmds.profiling.perf {
        Some(p) => p.stop = true,
        None => return Err(err("commands.perf.notRunning", &[])),
    }
    Ok(0)
}

impl Commands {
    /// 每刻开头一次：计时开始，录够了就写报告。
    pub(in crate::commands) fn profile_tick(&mut self, host: &mut dyn Host) {
        let p = &mut self.profiling;
        if std::mem::take(&mut p.timer_waits) {
            p.timer = Some((Instant::now(), p.ticks));
        }
        if std::mem::take(&mut p.perf_waits) {
            p.perf = Some(Perf::default());
        }
        p.ticks += 1;
        let Some(perf) = &mut p.perf else { return };
        perf.at.push(Instant::now());
        if !perf.stop && perf.at.len() <= PERF_TICKS {
            return;
        }
        let at = p.perf.take().map(|p| p.at).unwrap_or_default();
        let ticks = at.len().saturating_sub(1);
        let seconds = at.first().zip(at.last()).map_or(0.0, |(a, b)| (*b - *a).as_secs_f64());
        let tps = ticks as f64 / seconds;
        let mut lines = vec![("commands.perf.stopped", vec![format!("{seconds:.2}"), ticks.to_string(), format!("{tps:.2}")])];
        let saved = host.debug_dir().ok_or_else(|| "没有放报告的目录".to_string()).and_then(|d| report(&d.join("profiling"), &file_time(host), &host.world_name(), &at));
        lines.push(match saved {
            Ok(name) => ("commands.perf.reportSaved", vec![name]),
            Err(e) => {
                world::log::warn(format!("perf 的报告没有写成：{e}"));
                ("commands.perf.reportFailed", Vec::new())
            }
        });
        if host.level().game_rules.on(Rule::SEND_COMMAND_FEEDBACK) {
            for (key, args) in lines {
                let line = host.translate(key, &args);
                host.message(line, None);
            }
        }
    }
}

/// `Util.getFilenameFormattedDateTime`：`yyyy-MM-dd_HH.mm.ss`。
pub(in crate::commands) fn file_time(host: &dyn Host) -> String {
    let [y, mo, d, h, mi, s] = host.local_time();
    format!("{y:04}-{mo:02}-{d:02}_{h:02}.{mi:02}.{s:02}")
}

/// 写 `<日期>-<世界名>-26.3.zip`，得到文件名；重名的加 `_1`、`_2`（`FileUtil.findAvailableName`）。
fn report(dir: &Path, time: &str, world: &str, at: &[Instant]) -> Result<String, String> {
    // 文件名里不能有的字换成下划线（`FileUtil.sanitizeName`）
    let world: String = world.chars().map(|c| if c.is_control() || r#"/\?*<>|":."#.contains(c) { '_' } else { c }).collect();
    let text = |e: &dyn std::fmt::Display| e.to_string();
    std::fs::create_dir_all(dir).map_err(|e| text(&e))?;
    let base = format!("{time}-{world}-26.3");
    let names = std::iter::once(format!("{base}.zip")).chain((1..1000).map(|n| format!("{base}_{n}.zip")));
    let (name, file) = names
        .map(|n| std::fs::File::create_new(dir.join(&n)).map(|f| (n, f)))
        .find(|r| r.as_ref().err().is_none_or(|e| e.kind() != std::io::ErrorKind::AlreadyExists))
        .ok_or("重名的太多")?
        .map_err(|e| text(&e))?;
    let mut csv = String::from("@tick,ticktime\n");
    for (i, w) in at.windows(2).enumerate() {
        let _ = writeln!(csv, "{i},{}", (w[1] - w[0]).as_nanos());
    }
    let system = format!("Minecraft Version: 26.3\nOperating System: {} ({})\nCPUs: {}\n", std::env::consts::OS, std::env::consts::ARCH, std::thread::available_parallelism().map_or(0, |n| n.get()));
    let mut zip = zip::ZipWriter::new(file);
    for (n, body) in [("system.txt", system), ("server/metrics/ticking.csv", csv)] {
        zip.start_file(n, zip::write::SimpleFileOptions::default()).map_err(|e| text(&e))?;
        zip.write_all(body.as_bytes()).map_err(|e| text(&e))?;
    }
    zip.finish().map_err(|e| text(&e))?;
    Ok(name)
}
