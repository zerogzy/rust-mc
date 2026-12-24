// 照抄原版 26.3 net/minecraft/world/level/levelgen/densityfunction/DensityVolume.java

/// 一批采样点：每个方向从 `min` 起、隔 `step` 取 `size` 个。下标 `y + (x + z*size_x)*size_y`。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DensityVolume {
    pub size: [i32; 3],
    pub min: [i32; 3],
    pub step: [i32; 3],
}

impl DensityVolume {
    pub fn new(size: [i32; 3], min: [i32; 3], step: [i32; 3]) -> Self {
        assert!(size.iter().chain(&step).all(|&v| v > 0), "尺寸和步长要大于 0：{size:?} {step:?}");
        Self { size, min, step }
    }

    /// 逐方块的体积。
    pub fn blocks(size_x: i32, size_y: i32, size_z: i32, min_x: i32, min_y: i32, min_z: i32) -> Self {
        Self::new([size_x, size_y, size_z], [min_x, min_y, min_z], [1; 3])
    }

    pub fn size(&self) -> usize {
        self.size.iter().map(|&v| v as usize).product()
    }

    #[inline]
    pub fn index(&self, x: i32, y: i32, z: i32) -> usize {
        (y + (x + z * self.size[0]) * self.size[1]) as usize
    }

    /// 第 `i` 个点在 `axis`（0 x、1 y、2 z）方向的方块坐标。
    #[inline]
    pub fn block(&self, axis: usize, i: i32) -> i32 {
        self.min[axis] + i * self.step[axis]
    }

    pub fn max_block(&self, axis: usize) -> i32 {
        self.min[axis] + self.size[axis] * self.step[axis] - 1
    }

    pub fn index_of_block(&self, block: [i32; 3]) -> Option<usize> {
        let mut at = [0; 3];
        for i in 0..3 {
            let relative = block[i] - self.min[i];
            if relative < 0 || relative >= self.size[i] * self.step[i] || relative % self.step[i] != 0 {
                return None;
            }
            at[i] = relative / self.step[i];
        }
        Some(self.index(at[0], at[1], at[2]))
    }
}
