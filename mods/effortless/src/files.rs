//! 随模组带的资源（Effortless Building 的图标和文字，来源见 `LICENSE-Effortless-LGPL-3.0.txt`）。

macro_rules! files {
    ($($n:literal)*) => {
        /// (包里的路径, 内容)。
        pub static RESOURCES: &[(&str, &[u8])] = &[$((concat!("assets/effortless/", $n), include_bytes!(concat!("../assets/effortless/", $n)).as_slice())),*];
    };
}
files! {
    "lang/zh_cn.json" "lang/en_us.json"
    "textures/mode/circle.png" "textures/mode/cone.png" "textures/mode/cuboid.png"
    "textures/mode/cylinder.png" "textures/mode/diagonal_line.png" "textures/mode/diagonal_wall.png"
    "textures/mode/disabled.png" "textures/mode/floor.png" "textures/mode/line.png"
    "textures/mode/pyramid.png" "textures/mode/single.png" "textures/mode/slope_floor.png"
    "textures/mode/sphere.png" "textures/mode/wall.png"
    "textures/option/circle_start_center.png" "textures/option/circle_start_corner.png" "textures/option/clipboard_disabled.png"
    "textures/option/clipboard_enabled.png" "textures/option/cube_filled.png" "textures/option/cube_hollow.png"
    "textures/option/cube_skeleton.png" "textures/option/face_both.png" "textures/option/face_horizontal.png"
    "textures/option/face_vertical.png" "textures/option/go_back.png" "textures/option/line_direction_all.png"
    "textures/option/line_direction_axis_x.png" "textures/option/line_direction_axis_y.png" "textures/option/line_direction_axis_z.png"
    "textures/option/line_direction_floor.png" "textures/option/mode_settings.png" "textures/option/modifier.png"
    "textures/option/open_player_settings.png" "textures/option/passive_mode_disabled.png" "textures/option/passive_mode_enabled.png"
    "textures/option/pattern_disabled.png" "textures/option/pattern_enabled.png" "textures/option/plane_filled.png"
    "textures/option/plane_hollow.png" "textures/option/plane_length_equal.png" "textures/option/plane_length_variable.png"
    "textures/option/raise_long_edge.png" "textures/option/raise_short_edge.png" "textures/option/redo.png"
    "textures/option/replace.png" "textures/option/replace_blocks_and_air.png" "textures/option/replace_blocks_only.png"
    "textures/option/replace_custom.png" "textures/option/replace_disabled.png" "textures/option/replace_mode_normal.png"
    "textures/option/replace_mode_quick.png" "textures/option/replace_offhand_only.png" "textures/option/replace_settings.png"
    "textures/option/settings.png" "textures/option/speed_fast.png" "textures/option/speed_normal.png"
    "textures/option/thickness_1.png" "textures/option/thickness_3.png" "textures/option/thickness_5.png"
    "textures/option/undo.png"
}
