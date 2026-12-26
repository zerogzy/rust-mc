//! `debug function` 的跟踪文件，照抄原版 26.3 `DebugCommand.Tracer`（openspec 变更 commands-chat，design.md D6）。

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

pub(crate) struct Tracer {
    out: BufWriter<File>,
    last: usize,
    /// 刚写了一条命令，还没换行，等它的返回值。
    waiting: bool,
}

/// 写不进去就算了（`PrintWriter` 也不报错）。
macro_rules! put {
    ($t:expr, $($a:tt)*) => { let _ = write!($t.out, $($a)*); };
}

impl Tracer {
    pub fn create(file: &Path) -> std::io::Result<Self> {
        Ok(Self { out: BufWriter::new(File::create(file)?), last: 0, waiting: false })
    }

    /// 顶上的函数名，不缩进。
    pub fn title(&mut self, id: &str) {
        put!(self, "{id}\n");
    }

    fn indent(&mut self, n: usize) {
        put!(self, "{:1$}", "", (n + 1) * 4);
    }

    fn indent_save(&mut self, n: usize) {
        self.indent(n);
        self.last = n;
    }

    fn line(&mut self) {
        if std::mem::take(&mut self.waiting) {
            put!(self, "\n");
        }
    }

    pub fn command(&mut self, depth: usize, line: &str) {
        self.line();
        self.indent_save(depth);
        put!(self, "[C] {line}");
        self.waiting = true;
    }

    pub fn ret(&mut self, depth: usize, line: &str, v: i32) {
        if std::mem::take(&mut self.waiting) {
            put!(self, " -> {v}\n");
        } else {
            self.indent_save(depth);
            put!(self, "[R = {v}] {line}\n");
        }
    }

    pub fn call(&mut self, depth: usize, id: &str, size: usize) {
        self.line();
        self.indent_save(depth);
        put!(self, "[F] {id} size={size}\n");
    }

    /// 原版这里不换行。
    pub fn error(&mut self, message: &str) {
        self.line();
        self.indent_save(self.last + 1);
        put!(self, "[E] {message}");
    }

    pub fn message(&mut self, text: &str) {
        self.line();
        self.indent(self.last + 1);
        put!(self, "[M] {text}\n");
    }
}
