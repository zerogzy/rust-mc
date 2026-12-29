//! 世界列表里的图标：第一次进世界时自动截一张，存成世界目录里的 `icon.png`。
//! 照 26.3 `GameRenderer.tryTakeScreenshotIfNeeded`、`takeAutoScreenshot` 和 `FaviconTexture`。

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FILE: &str = "icon.png";
/// 图标边长，`FaviconTexture` 只收这么大的。
const SIDE: u32 = 64;
/// 多久试一次。
const EVERY: Duration = Duration::from_millis(1000);
/// 画着的区段要比这多。
const SECTIONS: u32 = 10;

pub fn path(world: &Path) -> PathBuf {
    world.join(FILE)
}

/// 这个世界的图标；没有、不是 64×64 的都是 None，列表里画默认的。
pub fn read(world: &Path) -> Option<Vec<u8>> {
    let p = path(world);
    if !p.is_file() {
        return None;
    }
    let bytes = std::fs::read(&p).ok()?;
    match assets::decode_png(&bytes) {
        Ok(i) if (i.width, i.height) == (SIDE, SIDE) => Some(bytes),
        _ => {
            world::log::warn(format!("世界的图标用不了：{}", p.display()));
            None
        }
    }
}

/// 截中间的正方形，缩成 64×64，每格取平均。
fn shrink(s: &gfx::Shot) -> Vec<u8> {
    let n = s.width.min(s.height);
    let (x0, y0) = ((s.width - n) / 2, (s.height - n) / 2);
    let mut out = Vec::with_capacity((SIDE * SIDE * 3) as usize);
    // 每格至少一个像素
    let span = |i: u32| (i * n / SIDE, ((i + 1) * n / SIDE).max(i * n / SIDE + 1));
    for y in 0..SIDE {
        for x in 0..SIDE {
            let ((xa, xb), (ya, yb)) = (span(x), span(y));
            let mut sum = [0u32; 3];
            for py in ya..yb {
                for px in xa..xb {
                    let at = (((y0 + py) * s.width + x0 + px) * 3) as usize;
                    for (a, b) in sum.iter_mut().zip(&s.rgb[at..at + 3]) {
                        *a += *b as u32;
                    }
                }
            }
            let count = (xb - xa) * (yb - ya);
            out.extend(sum.map(|v| ((v + count / 2) / count) as u8));
        }
    }
    out
}

/// 把截图存成这个世界的图标。
pub fn write(world: &Path, s: &gfx::Shot) -> io::Result<()> {
    if s.width == 0 || s.height == 0 {
        return Err(io::Error::other("截图是空的"));
    }
    let mut bytes = Vec::new();
    let mut e = png::Encoder::new(&mut bytes, SIDE, SIDE);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().and_then(|mut w| w.write_image_data(&shrink(s))).map_err(io::Error::other)?;
    // 先写临时文件再改名，列表不会读到半张
    let tmp = world.join("icon.png.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path(world))
}

/// 这个世界的图标截了没有。换世界时重来。
#[derive(Default)]
pub struct Auto {
    has: bool,
    tried: Option<Instant>,
    /// 要了截图，等着存到这个世界。
    waiting: Option<PathBuf>,
}

impl Auto {
    /// 每帧问一次：该不该要一张截图。`complete` = 看得见的都画出来了，`sections` = 画着多少个区段。
    pub fn wants(&mut self, world: Option<&Path>, complete: bool, sections: u32, now: Instant) -> bool {
        let Some(world) = world else { return false };
        if self.has || self.waiting.is_some() || self.tried.is_some_and(|t| now.duration_since(t) < EVERY) {
            return false;
        }
        self.tried = Some(now);
        if path(world).is_file() {
            self.has = true;
            return false;
        }
        if !complete || sections <= SECTIONS {
            return false;
        }
        self.waiting = Some(world.to_path_buf());
        true
    }

    /// 截图来了：存到哪个世界。中途换了世界的不要。
    pub fn arrived(&mut self) -> Option<PathBuf> {
        self.has |= self.waiting.is_some();
        self.waiting.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new(tag: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("rmc-test-{}-icon-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 左右两条各 `edge` 宽的红边，中间左半绿右半蓝。
    fn wide(edge: u32, n: u32) -> gfx::Shot {
        let width = n + edge * 2;
        let color = |x: u32| match x {
            x if x < edge || x >= edge + n => [255, 0, 0],
            x if x < edge + n / 2 => [0, 255, 0],
            _ => [0, 0, 255],
        };
        gfx::Shot { width, height: n, rgb: (0..n).flat_map(|_| (0..width).flat_map(color)).collect() }
    }

    // world-icon / 自动截图 / 截中间的正方形
    #[test]
    fn crops_the_middle() {
        let dir = Dir::new("crop");
        for n in [128, 200, 720, 40] {
            write(&dir.0, &wide(37, n)).unwrap();
            let img = assets::decode_png(&read(&dir.0).expect("存好的读得回来")).unwrap();
            assert_eq!((img.width, img.height), (64, 64));
            for y in [0, 31, 63] {
                let at = |x: usize| img.pixels[(y * 64 + x) * 4..][..3].to_vec();
                assert_eq!((at(0), at(31), at(32), at(63)), (vec![0, 255, 0], vec![0, 255, 0], vec![0, 0, 255], vec![0, 0, 255]), "{n}：红边不该进来");
            }
        }
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "临时文件改了名");
    }

    // world-icon / 列表里的图标 / 用不了的
    #[test]
    fn refuses_other_sizes() {
        let dir = Dir::new("size");
        assert!(read(&dir.0).is_none(), "没有");
        std::fs::write(path(&dir.0), b"no").unwrap();
        assert!(read(&dir.0).is_none(), "不是图");
        let mut bytes = Vec::new();
        let mut e = png::Encoder::new(&mut bytes, 32, 32);
        e.set_color(png::ColorType::Rgb);
        e.write_header().unwrap().write_image_data(&[0; 32 * 32 * 3]).unwrap();
        std::fs::write(path(&dir.0), bytes).unwrap();
        assert!(read(&dir.0).is_none(), "不是 64×64");
    }

    // world-icon / 自动截图 / 什么时候截
    #[test]
    fn when_to_take() {
        let dir = Dir::new("when");
        let w = Some(dir.0.as_path());
        let t = Instant::now();
        let ms = Duration::from_millis;
        assert!(!Auto::default().wants(None, true, 100, t), "不存档的世界、别人的服务器不截");

        let mut a = Auto::default();
        assert!(!a.wants(w, false, 100, t), "还没画全");
        assert!(!a.wants(w, true, 100, t + ms(999)), "一秒才试一次");
        assert!(!a.wants(w, true, 10, t + ms(1000)), "区段太少");
        assert!(a.wants(w, true, 11, t + ms(2000)));
        assert!(!a.wants(w, true, 11, t + ms(9000)), "已经要了一张");
        assert_eq!(a.arrived(), Some(dir.0.clone()));
        assert!(!a.wants(w, true, 11, t + ms(20_000)), "这次进来不再截");
        assert_eq!(a.arrived(), None);

        std::fs::write(path(&dir.0), b"x").unwrap();
        assert!(!Auto::default().wants(w, true, 11, t), "已经有图标的不动它");
    }
}
