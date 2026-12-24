//! 方块状态的旋转和镜像（openspec 变更 mod-item-actions，design.md D8）。
//!
//! 模组方块问它的行为（[`BlockBehaviour::rotate`](crate::behavior::BlockBehaviour::rotate)、`mirror`，照 26.3 默认返回原状态），
//! 原版和老模块的方块照旧走 `world::turn`。

use world::BlockId;

/// 从上往下看的旋转（26.3 `Rotation`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    None,
    Clockwise90,
    Clockwise180,
    Counterclockwise90,
}

impl Rotation {
    /// 顺时针转 `quarter` 个 90°（负数是逆时针）。
    pub fn of_quarters(quarter: i32) -> Self {
        match quarter.rem_euclid(4) {
            0 => Self::None,
            1 => Self::Clockwise90,
            2 => Self::Clockwise180,
            _ => Self::Counterclockwise90,
        }
    }

    /// 顺时针转了几个 90°（0..4）。
    pub fn quarters(self) -> i32 {
        match self {
            Self::None => 0,
            Self::Clockwise90 => 1,
            Self::Clockwise180 => 2,
            Self::Counterclockwise90 => 3,
        }
    }

    /// 方向名转过去是哪个（`Rotation.rotate(Direction)`）；上下不变，不认得的名字当 `north`。
    pub fn rotate(self, dir: &str) -> &'static str {
        const H: [&str; 4] = ["north", "east", "south", "west"];
        match dir {
            "up" => "up",
            "down" => "down",
            _ => H[(H.iter().position(|&h| h == dir).unwrap_or(0) + self.quarters() as usize) % 4],
        }
    }
}

/// 镜像（26.3 `Mirror`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mirror {
    None,
    /// 南北翻。
    LeftRight,
    /// 东西翻。
    FrontBack,
}

impl Mirror {
    /// 朝着 `dir` 的东西镜像以后等于转多少（`Mirror.getRotation`）：和镜像的方向同轴是 180°，否则不转。
    pub fn rotation_of(self, dir: &str) -> Rotation {
        match (self, dir) {
            (Self::LeftRight, "north" | "south") | (Self::FrontBack, "east" | "west") => Rotation::Clockwise180,
            _ => Rotation::None,
        }
    }

    /// 方向名翻过去是哪个（`Mirror.mirror(Direction)`）。
    pub fn mirror(self, dir: &str) -> &'static str {
        self.rotation_of(dir).rotate(dir)
    }
}

/// `BlockState.rotate`：顺时针转 `quarter` 个 90°。
pub fn rotate_state(id: BlockId, quarter: i32) -> BlockId {
    match crate::behavior::of_state(id) {
        Some(b) => b.rotate(id, Rotation::of_quarters(quarter)),
        None => world::turn::rotate_state(id, quarter),
    }
}

/// `BlockState.mirror`：`axis` 0 = X（`FRONT_BACK`）、2 = Z（`LEFT_RIGHT`），1 = Y（上下翻，不是原版的 `Mirror`，都走 `world::turn`）。
pub fn mirror_state(id: BlockId, axis: usize) -> BlockId {
    match (crate::behavior::of_state(id), axis) {
        (Some(b), 0) => b.mirror(id, Mirror::FrontBack),
        (Some(b), 2) => b.mirror(id, Mirror::LeftRight),
        _ => world::turn::mirror_state(id, axis),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 旋转、镜像对方向名的结果照 26.3 `Rotation.rotate`、`Mirror.getRotation`、`Mirror.mirror`。
    #[test]
    fn directions() {
        assert_eq!(Rotation::of_quarters(-1), Rotation::Counterclockwise90);
        assert_eq!(["north", "east", "south", "west", "up"].map(|d| Rotation::Clockwise90.rotate(d)), ["east", "south", "west", "north", "up"]);
        assert_eq!(["north", "east"].map(|d| Rotation::Counterclockwise90.rotate(d)), ["west", "north"]);
        assert_eq!(["north", "east", "south", "west", "down"].map(|d| Mirror::LeftRight.mirror(d)), ["south", "east", "north", "west", "down"]);
        assert_eq!(["north", "east", "south", "west"].map(|d| Mirror::FrontBack.mirror(d)), ["north", "west", "south", "east"]);
        assert_eq!(Mirror::None.mirror("east"), "east");
    }
}
