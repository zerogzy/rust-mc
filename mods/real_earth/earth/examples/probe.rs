//! 看一片地方长什么样：probe 纬度 经度 每像素几格 输出.ppm
use earth::*;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = |i: usize| a[i].parse::<f64>().unwrap();
    let e = Earth::new(Params { lat: f(1), lon: f(2), scale: 5.0 });
    let (step, n) = (f(3) as i32, 768usize);
    let o = -(n as i32) / 2 * step;
    let t = std::time::Instant::now();
    let mut cells = vec![None; 48 * 48];
    while cells.iter().any(|c| c.is_none()) {
        for (i, c) in cells.iter_mut().enumerate() {
            if c.is_none() {
                *c = e.cells(o + (i % 48) as i32 * 16 * step, o + (i / 48) as i32 * 16 * step, step, 16);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        eprint!("\r等 {} 个文件   ", net::pending());
    }
    eprintln!("\n{:?}", t.elapsed());
    let t = std::time::Instant::now();
    for i in 0..480 {
        std::hint::black_box(e.cells(o + (i % 48) * 16 * step, o + (i / 48) * 16 * step, step, 16));
    }
    eprintln!("每列 {:?}", t.elapsed() / 480);
    let at = |x: usize, z: usize| cells[z / 16 * 48 + x / 16].as_ref().unwrap()[z % 16 * 16 + x % 16];
    let mut out = format!("P6 {n} {n} 255\n").into_bytes();
    let (mut lo, mut hi) = (i32::MAX, 0);
    for z in 0..n {
        for x in 0..n {
            let c = at(x, z);
            (lo, hi) = (lo.min(c.top), hi.max(c.top));
            let q = at(x.saturating_sub(1), z.saturating_sub(1));
            let k = 1.0 + (c.top - q.top) as f32 / step as f32 * 0.5;
            let p = if c.wet() { let k = (c.water - c.top).min(20); [40, 130 - k * 4, 200 - k * 4] } else { match c.surface { Surface::Dirt => [130, 95, 65], Surface::Clay => [160, 165, 180], Surface::Mud => [60, 55, 60], Surface::Grass => [100, 150, 70], Surface::Sand => [220, 205, 150], Surface::Gravel => [140, 135, 130], Surface::Stone => [110, 110, 110], Surface::Snow => [235, 240, 245] } };
            out.extend(p.map(|v| (v as f32 * k.clamp(0.4, 1.4)).min(255.0) as u8));
        }
    }
    eprintln!("最低 {lo} 最高 {hi} 出生点 {:?}", at(n / 2, n / 2));
    // 水墙检查：旁边的地或者水低于水面
    let (mut walls, mut steps, mut wet) = (0, 0, 0);
    for z in 1..n - 1 {
        for x in 1..n - 1 {
            let c = at(x, z);
            if !c.wet() { continue; }
            wet += 1;
            for q in [at(x + 1, z), at(x - 1, z), at(x, z + 1), at(x, z - 1)] {
                if q.wet() { steps += (q.water < c.water) as i32 } else { walls += (q.top < c.water) as i32 }
            }
        }
    }
    eprintln!("水 {wet} 格，漏水 {walls}，水面台阶 {steps}");
    std::fs::write(&a[4], out).unwrap();
}
