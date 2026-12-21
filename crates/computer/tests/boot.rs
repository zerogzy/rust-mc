//! 开机、跑 startup.lua，看屏幕上的字。

use computer::{Host, Kind, Val};
use std::time::Duration;

fn screen(h: &Host, id: u32) -> Vec<String> {
    let o = h.get(id).expect("没有这台电脑");
    o.term.text.chunks(o.term.w).map(|r| String::from_utf8_lossy(r).trim_end().to_string()).collect()
}

fn run(h: &Host, ticks: i64) {
    for t in 0..ticks {
        h.tick(1000 + t, t);
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("cc_test_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn boots_to_shell() {
    let d = dir("boot");
    let h = Host::new();
    h.set_dir(d.clone());
    h.turn_on(0, Kind::Computer, None);
    run(&h, 20);
    let s = screen(&h, 0);
    println!("{}", s.join("\n"));
    assert!(s[0].starts_with("CraftOS 1.9"), "{s:?}");
    assert!(s.iter().any(|l| l.starts_with('>')));
    // 敲 ls 回车
    for c in ["l", "s"] {
        h.queue(0, "char", vec![Val::s(c)]);
    }
    h.queue(0, "key", vec![Val::n(257), Val::Bool(false)]);
    run(&h, 10);
    let s = screen(&h, 0);
    println!("{}", s.join("\n"));
    assert!(s.iter().any(|l| l.contains("rom")), "{s:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn startup_script() {
    let d = dir("script");
    std::fs::create_dir_all(d.join("computer/3")).unwrap();
    std::fs::write(
        d.join("computer/3/startup.lua"),
        r#"
local out = {}
local function p(...) local t = table.pack(...) for i = 1, t.n do t[i] = tostring(t[i]) end out[#out + 1] = table.concat(t, " ") end
p("id", os.getComputerID(), os.getComputerLabel())
os.setComputerLabel("hello")
p("label", os.getComputerLabel())
local f = fs.open("a/b.txt", "w") f.writeLine("line1") f.write(42) f.close()
local f = fs.open("a/b.txt", "r") p("read", f.readLine(), f.readAll()) f.close()
p("open missing", fs.open("nope", "r"))
p("pcall", pcall(fs.open, nil, "r"))
p("size", fs.getSize("a/b.txt"), fs.isDir("a"), fs.exists("rom/apis/colors.lua"), fs.getDrive("rom"), fs.getDrive("a"))
p("list", table.concat(fs.list(""), ","))
p("utf8", utf8.char(20013, 25991), utf8.len("中文"), #utf8.char(0x10FFFF))
p("pack", string.unpack("<I2", string.pack("<I2", 513)))
p("timer")
local t = os.startTimer(0.1)
local ev, id = os.pullEvent("timer")
p("got", ev, id == t)
p("rs", rs.getInput("left"), pcall(rs.getInput, "nope"))
p("textutils", textutils.serialize({1, 2, a = "x"}, {compact = true}))
p("json", textutils.serializeJSON({x = 1}))
p("unicode", #unicode.encode("中a"), unicode.glyphCount())
p("info", systemdevice.info().kind, systemdevice.info().systemAccess)
p("cfs", computerfs.currentId(), computerfs.write(3, "x/y.txt", "abc"), computerfs.read(3, "x/y.txt"))
p("cfs err", pcall(computerfs.read, 3, "../z"))
p("speaker", speaker.playNote("harp", 1, 12), pcall(speaker.playNote, "zz"))
p("modem", systemmodem.isWireless(), pcall(systemmodem.open, 70000))
p("date", os.date("!%Y", 0), os.time({year = 2000, month = 1, day = 1, hour = 0}) ~= nil)
p("getfenv", getfenv() == _G, loadstring("return 1+1")())
local ok, e = pcall(function() local x = nil; return x.y end)
p("err", e)
p("modem2", pcall(systemmodem.transmit, 5, 6, {a = 1}))
p("radar err", pcall(radar.living, 0))
p("pocket", pocket, pocketloc)
p("http", http, turtle)
p("string.format", string.format("%5.2f|%d|%s", 3.14159, 42, "x"))
p("tostring", tostring(1e15), tostring(0.1), 10 / 2, 2^53)
p("textutils.unserialize", textutils.unserialize("{a=1}").a)
p("settings", settings.get("shell.allow_disk_startup"))
p("colors", colors.combine(colors.red, colors.blue), colours.toBlit(colours.red))
p("keys", keys.enter, keys.getName(257))
p("parallel", pcall(parallel.waitForAll, function() sleep(0) end, function() end))
p("window", window.create(term.current(), 1, 1, 5, 5) ~= nil)
p("vector", vector.new(1, 2, 3):length())
p("os.date", os.date("%A %d %B"), os.day("utc") > 19000, os.epoch("utc") > 0, os.time("utc") >= 0)
p("bit32", bit32.band(12, 10), bit.blshift(1, 4))
p("io", io.open ~= nil)
p("require", require("cc.expect").expect ~= nil)
p("strings", require("cc.strings").wrap("hello world", 5)[1])
p("pretty", pcall(function() return require("cc.pretty").render(require("cc.pretty").pretty({1})) end))
p("done")
local f = fs.open("result.txt", "w") f.write(table.concat(out, "\n")) f.close()
"#,
    )
    .unwrap();
    let h = Host::new();
    h.set_dir(d.clone());
    h.turn_on(3, Kind::Computer, None);
    run(&h, 30);
    let s = screen(&h, 3);
    println!("{}", s.join("\n"));
    let r = std::fs::read_to_string(d.join("computer/3/result.txt")).unwrap_or_default();
    println!("---- result\n{r}\n----");
    let (tasks, sounds) = h.take();
    println!("tasks {tasks:?} sounds {sounds:?}");
    assert!(r.contains("got timer true"), "{r}");
    assert!(r.contains("read line1 42"), "{r}");
    assert!(r.contains("done"), "{r}");
    assert_eq!(h.get(3).unwrap().label.as_deref(), Some("hello"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn too_long_without_yielding() {
    let d = dir("loop");
    std::fs::create_dir_all(d.join("computer/1")).unwrap();
    std::fs::write(d.join("computer/1/startup.lua"), "while true do end").unwrap();
    let h = Host::new();
    h.set_dir(d.clone());
    h.turn_on(1, Kind::Computer, None);
    std::thread::sleep(Duration::from_millis(7600));
    run(&h, 5);
    let s = screen(&h, 1);
    println!("{}", s.join("\n"));
    assert!(s.iter().any(|l| l.contains("Too long without yielding")), "{s:?}");
    let _ = std::fs::remove_dir_all(&d);
}
