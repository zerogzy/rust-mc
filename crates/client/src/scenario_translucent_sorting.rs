//! 场景测试：半透明面的排序和重排时机（openspec 变更 terrain-flight-frames，specs/translucent-sorting/spec.md）。
//!
//! 约定：
//! - 每个测试自己建一个 [`Glass`]，放区段、换相机位置，只看 `collect` 的输出（面的次序、区段的先后、版本号）；
//! - 面的次序从输出的面编号数组里读，一个区段的范围由它的 `start`、`count` 给出；
//! - "远近反过来""近处""同一行""没有跨区段"这些前提，先在测试里按规格的定义算出来断言，再断言输出；
//! - 不读环境变量、文件、时间。

use crate::glass::Glass;
use glam::{IVec3, Mat4, Vec3};
use std::sync::Arc;

// ---------------- 辅助 ----------------

/// `collect` 的输出：(面, 区段, 版本号)。
type Out = (Arc<Vec<u64>>, Vec<gfx::GlassSection>, u64);

const ASPECT: f32 = 16.0 / 9.0;

/// 相机：在 `block` 这一格、格子内 `frac`，朝 `look` 看。
fn camera(block: [i32; 3], frac: f32, look: Vec3) -> gfx::Camera {
    gfx::Camera { block: IVec3::from(block), frac: Vec3::splat(frac), view: Mat4::look_to_rh(Vec3::ZERO, look.normalize(), Vec3::Y), fov_y: 70f32.to_radians() }
}

/// 眼睛的世界坐标。
fn eye(cam: &gfx::Camera) -> Vec3 {
    cam.block.as_vec3() + cam.frac
}

/// 相机所在的区段坐标。
fn cam_section(cam: &gfx::Camera) -> IVec3 {
    cam.block.div_euclid(IVec3::splat(16))
}

/// 区段中心的世界坐标。
fn section_center(section: [i32; 3]) -> Vec3 {
    (IVec3::from(section) * 16 + 8).as_vec3()
}

/// 从眼睛看向这个区段中心的方向。
fn toward(block: [i32; 3], frac: f32, section: [i32; 3]) -> Vec3 {
    section_center(section) - (IVec3::from(block).as_vec3() + Vec3::splat(frac))
}

/// 面的中心（区段内坐标）到眼睛的距离的平方。
fn dist2(cam: &gfx::Camera, section: [i32; 3], center: [f32; 3]) -> f32 {
    ((IVec3::from(section) * 16).as_vec3() + Vec3::from(center) - eye(cam)).length_squared()
}

/// 规格里的"近处"：相机所在区段的中心，每个轴都严格落在（区段下界 − 32, 区段上界 + 32）里面。
fn is_close(cam: &gfx::Camera, section: [i32; 3]) -> bool {
    let c = cam_section(cam) * 16 + 8;
    let lo = IVec3::from(section) * 16;
    (0..3).all(|i| c[i] > lo[i] - 32 && c[i] < lo[i] + 16 + 32)
}

/// 相机和这个区段有几个轴的区段坐标相同。
fn same_axes(cam: &gfx::Camera, section: [i32; 3]) -> usize {
    let c = cam_section(cam);
    (0..3).filter(|&i| c[i] == section[i]).count()
}

/// 按这时的眼睛位置，这些面从远到近的编号。
fn far_to_near(cam: &gfx::Camera, section: [i32; 3], faces: &[(u64, [f32; 3])]) -> Vec<u64> {
    let mut v: Vec<(f32, u64)> = faces.iter().map(|(id, c)| (dist2(cam, section, *c), *id)).collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v.into_iter().map(|(_, id)| id).collect()
}

/// 输出里这个区段的面（按交给显卡的次序）。这个区段不在输出里、或者出现不止一次就失败。
fn faces_of(out: &Out, section: [i32; 3]) -> Vec<u64> {
    let origin = (IVec3::from(section) * 16).to_array();
    let hit: Vec<&gfx::GlassSection> = out.1.iter().filter(|s| s.origin == origin).collect();
    assert_eq!(hit.len(), 1, "区段 {section:?} 应在输出里正好出现一次");
    let (start, count) = (hit[0].start as usize, hit[0].count as usize);
    assert!(start + count <= out.0.len(), "区段 {section:?} 的范围应落在面的数组里");
    out.0[start..start + count].to_vec()
}

// 近处区段的那一组（场景「近处的区段每换一格就重排」「重排了就重传」）：
// 区段 (0,0,0)；相机在 (20,20,26) 这一格（区段 (1,1,1)，三个轴都和区段不同行），
// 离区段的 +z 面 10 格，挪到 (21,20,26)，没有跨区段。
const NEAR_SECTION: [i32; 3] = [0, 0, 0];
const NEAR_CAM_1: [i32; 3] = [20, 20, 26];
const NEAR_CAM_2: [i32; 3] = [21, 20, 26];
/// 眼睛在 (20.5,20.5,26.5) 时距离平方 400+25+144=569；在 (21.5,…) 时 441+25+144=610。
const NEAR_A: (u64, [f32; 3]) = (1, [0.5, 15.5, 14.5]);
/// 眼睛在 (20.5,20.5,26.5) 时距离平方 25+25+529=579；在 (21.5,…) 时 36+25+529=590。
const NEAR_B: (u64, [f32; 3]) = (2, [15.5, 15.5, 3.5]);

/// 建好近处那一组，返回 (Glass, 挪之前的相机, 挪之后的相机)，并断言这一组的前提。
fn near_rig() -> (Glass, gfx::Camera, gfx::Camera) {
    let look = toward(NEAR_CAM_1, 0.5, NEAR_SECTION);
    let (c1, c2) = (camera(NEAR_CAM_1, 0.5, look), camera(NEAR_CAM_2, 0.5, look));
    assert_eq!(cam_section(&c1), cam_section(&c2), "前提：挪这一格没有跨区段");
    assert_ne!(c1.block, c2.block, "前提：相机换了格子");
    for c in [&c1, &c2] {
        assert!(is_close(c, NEAR_SECTION), "前提：这个区段在近处");
        assert_eq!(same_axes(c, NEAR_SECTION), 0, "前提：相机和区段不同行（只靠「近处」这一条重排）");
    }
    assert_eq!(c1.block.z - 16, 10, "前提：相机在区段旁边 10 格");
    assert!(dist2(&c1, NEAR_SECTION, NEAR_A.1) < dist2(&c1, NEAR_SECTION, NEAR_B.1), "前提：挪之前 A 比 B 近");
    assert!(dist2(&c2, NEAR_SECTION, NEAR_A.1) > dist2(&c2, NEAR_SECTION, NEAR_B.1), "前提：挪之后 A 比 B 远");
    let mut g = Glass::default();
    g.set(NEAR_SECTION, vec![NEAR_A, NEAR_B]);
    (g, c1, c2)
}

// 不同行的远处区段的那一组（场景「不同行的远处区段换格时不重排」「相机到了另一侧就重排」「远处区段没重排时不重传」）：
// 区段 (0,0,0)；相机在 (106,24,40) 这一格（区段 (6,1,2)），离区段中心约 105 格，挪到 (106,24,41)，没有跨区段。
const FAR_SECTION: [i32; 3] = [0, 0, 0];
const FAR_CAM_1: [i32; 3] = [106, 24, 40];
const FAR_CAM_2: [i32; 3] = [106, 24, 41];
/// 眼睛在 (106.5,24.5,40.5) 时距离平方 9216+256+1600=11072；z 到 41.5 时 9216+256+1681=11153。
const FAR_A: (u64, [f32; 3]) = (1, [10.5, 8.5, 0.5]);
/// 眼睛在 (106.5,24.5,40.5) 时距离平方 10201+256+625=11082；z 到 41.5 时 10201+256+676=11133。
const FAR_B: (u64, [f32; 3]) = (2, [5.5, 8.5, 15.5]);

/// 建好远处那一组，返回 (Glass, 朝向, 挪之前的相机, 挪之后的相机)，并断言这一组的前提。
fn far_rig() -> (Glass, Vec3, gfx::Camera, gfx::Camera) {
    let look = toward(FAR_CAM_1, 0.5, FAR_SECTION);
    let (c1, c2) = (camera(FAR_CAM_1, 0.5, look), camera(FAR_CAM_2, 0.5, look));
    assert_eq!(cam_section(&c1), cam_section(&c2), "前提：挪这一格没有跨区段");
    assert_ne!(c1.block, c2.block, "前提：相机换了格子");
    for c in [&c1, &c2] {
        assert!(!is_close(c, FAR_SECTION), "前提：这个区段不在近处");
        assert_eq!(same_axes(c, FAR_SECTION), 0, "前提：三个轴上的区段坐标都和相机不同");
        assert!((section_center(FAR_SECTION) - eye(c)).length() >= 100.0, "前提：区段离相机 100 格以上");
    }
    assert!(dist2(&c1, FAR_SECTION, FAR_A.1) < dist2(&c1, FAR_SECTION, FAR_B.1), "前提：挪之前 A 比 B 近");
    assert!(dist2(&c2, FAR_SECTION, FAR_A.1) > dist2(&c2, FAR_SECTION, FAR_B.1), "前提：挪之后 A 比 B 远");
    let mut g = Glass::default();
    g.set(FAR_SECTION, vec![FAR_A, FAR_B]);
    (g, look, c1, c2)
}

// ---------------- 需求：半透明面按到眼睛的距离从远到近画 ----------------

// 场景：新来的区段按当时的位置排好
#[test]
fn new_section_is_sorted_for_the_current_eye() {
    // 眼睛在 (8.5, 8.5, 18.5)，朝 −Z 看；区段 (0,0,0) 在正前方。
    let section = [0, 0, 0];
    let cam = camera([8, 8, 18], 0.5, Vec3::NEG_Z);
    // 三个面的中心离眼睛 3、9、6 格（放进去的次序不是从远到近）。
    let faces = vec![(1u64, [8.5, 8.5, 15.5]), (2, [8.5, 8.5, 9.5]), (3, [8.5, 8.5, 12.5])];
    let d: Vec<f32> = faces.iter().map(|(_, c)| dist2(&cam, section, *c).sqrt()).collect();
    assert_eq!(d, [3.0, 9.0, 6.0], "前提：三个面离眼睛 3、9、6 格");

    let mut g = Glass::default();
    g.set(section, faces);
    let out = g.collect(&cam, ASPECT);

    assert_eq!(out.1.len(), 1, "前提：视野里就这一个区段");
    assert_eq!(faces_of(&out, section), [2, 3, 1], "次序应是 9、6、3 格的那三个面");
    assert_eq!(*out.0, [2, 3, 1], "面的数组里只有这三个面");
}

// 场景：远的区段排在前面
#[test]
fn farther_section_comes_first() {
    // 眼睛正好在 (8, 8, 28)，朝 −Z 看。
    let cam = camera([8, 8, 28], 0.0, Vec3::NEG_Z);
    // 区段 (0,0,0) 的中心 (8,8,8) 离眼睛 20 格；区段 (3,0,−1) 的中心 (56,8,−8) 离眼睛 √(48²+36²)=60 格。
    let (near, far) = ([0, 0, 0], [3, 0, -1]);
    assert_eq!((section_center(near) - eye(&cam)).length(), 20.0, "前提：一个区段离眼睛 20 格");
    assert_eq!((section_center(far) - eye(&cam)).length(), 60.0, "前提：一个区段离眼睛 60 格");

    let mut g = Glass::default();
    g.set(near, vec![(11, [8.5, 8.5, 4.5]), (12, [8.5, 8.5, 12.5])]);
    g.set(far, vec![(21, [4.5, 8.5, 8.5]), (22, [12.5, 8.5, 8.5])]);
    let out = g.collect(&cam, ASPECT);

    assert_eq!(out.1.len(), 2, "前提：两个区段都在视野里");
    assert_eq!(out.1[0].origin, [48, 0, -16], "60 格的区段排在前面");
    assert_eq!(out.1[1].origin, [0, 0, 0], "20 格的区段排在后面");
    assert!(out.1[0].start + out.1[0].count <= out.1[1].start, "60 格那个区段的面整段在 20 格的前面");
    let (mut f, mut n) = (faces_of(&out, far), faces_of(&out, near));
    f.sort();
    n.sort();
    assert_eq!(f, [21, 22], "60 格那个区段的范围里是它自己的面");
    assert_eq!(n, [11, 12], "20 格那个区段的范围里是它自己的面");
    assert_eq!(out.0.len(), 4, "面的数组里只有这四个面");
}

// ---------------- 需求：重排的时机照原版 ----------------

// 场景：近处的区段每换一格就重排
#[test]
fn close_section_resorts_on_every_block_change() {
    let (mut g, c1, c2) = near_rig();

    let before = g.collect(&c1, ASPECT);
    assert_eq!(faces_of(&before, NEAR_SECTION), [NEAR_B.0, NEAR_A.0], "挪之前：B 远、A 近");

    let after = g.collect(&c2, ASPECT);
    assert_eq!(faces_of(&after, NEAR_SECTION), [NEAR_A.0, NEAR_B.0], "挪之后两个面的次序跟着反过来");
}

// 场景：同一行的远处区段每换一格也重排
#[test]
fn far_section_in_same_row_resorts_on_every_block_change() {
    // 区段 (0,0,0)；相机在 (106,24,8) 这一格（区段 (6,1,0)，只有 z 区段坐标和区段相同），
    // 离区段中心约 100 格，沿 z 挪到 (106,24,9)，没有跨区段。
    let section = [0, 0, 0];
    let (b1, b2) = ([106, 24, 8], [106, 24, 9]);
    let look = toward(b1, 0.5, section);
    let (c1, c2) = (camera(b1, 0.5, look), camera(b2, 0.5, look));
    // 两个面只差 z：眼睛 z=8.5 时 A 差 6、B 差 7；z=9.5 时 A 差 7、B 差 6。
    let (a, b) = ((1u64, [8.5, 8.5, 2.5]), (2u64, [8.5, 8.5, 15.5]));

    assert_eq!(cam_section(&c1), cam_section(&c2), "前提：挪这一格没有跨区段");
    assert_ne!(c1.block, c2.block, "前提：相机换了格子");
    for c in [&c1, &c2] {
        assert!(!is_close(c, section), "前提：这个区段不在近处");
        assert_eq!(cam_section(c).z, section[2], "前提：相机和区段的 z 区段坐标相同");
        assert_eq!(same_axes(c, section), 1, "前提：只有 z 这一个轴相同");
    }
    let d = (section_center(section) - eye(&c1)).length();
    assert!((d - 100.0).abs() < 1.0, "前提：区段离相机 100 格（实际 {d}）");
    assert!(dist2(&c1, section, a.1) < dist2(&c1, section, b.1), "前提：挪之前 A 比 B 近");
    assert!(dist2(&c2, section, a.1) > dist2(&c2, section, b.1), "前提：挪之后 A 比 B 远");

    let mut g = Glass::default();
    g.set(section, vec![a, b]);
    let before = g.collect(&c1, ASPECT);
    assert_eq!(faces_of(&before, section), [b.0, a.0], "挪之前：B 远、A 近");

    let after = g.collect(&c2, ASPECT);
    assert_eq!(faces_of(&after, section), [a.0, b.0], "挪之后两个面的次序跟着反过来");
}

// 场景：不同行的远处区段换格时不重排
#[test]
fn far_section_off_row_keeps_order_on_block_change() {
    let (mut g, _, c1, c2) = far_rig();

    let before = g.collect(&c1, ASPECT);
    assert_eq!(faces_of(&before, FAR_SECTION), [FAR_B.0, FAR_A.0], "挪之前：B 远、A 近");

    let after = g.collect(&c2, ASPECT);
    assert_eq!(far_to_near(&c2, FAR_SECTION, &[FAR_A, FAR_B]), [FAR_A.0, FAR_B.0], "前提：按挪之后的位置该是 A 远、B 近");
    assert_eq!(faces_of(&after, FAR_SECTION), [FAR_B.0, FAR_A.0], "两个面的次序还是挪之前的");
}

// 场景：相机到了另一侧就重排
#[test]
fn far_section_resorts_when_camera_changes_side() {
    let (mut g, look, c1, c2) = far_rig();
    // 接着上一个场景：收集过挪之前、挪之后两次，次序还是挪之前的。
    g.collect(&c1, ASPECT);
    let stale = g.collect(&c2, ASPECT);
    assert_eq!(faces_of(&stale, FAR_SECTION), [FAR_B.0, FAR_A.0], "前提：上一个场景结束时次序还是挪之前的");

    // 相机继续往下挪，一格一格收集：y 从 24 到 16 都还在 y 区段 1 里。
    let mut last = stale;
    for y in (16..FAR_CAM_2[1]).rev() {
        let c = camera([FAR_CAM_2[0], y, FAR_CAM_2[2]], 0.5, look);
        assert_eq!(same_axes(&c, FAR_SECTION), 0, "前提：还没跨过区段边界");
        last = g.collect(&c, ASPECT);
    }
    assert_eq!(faces_of(&last, FAR_SECTION), [FAR_B.0, FAR_A.0], "前提：跨界之前次序一直是挪之前的");

    // 再挪一格到 y=15，跨进 y 区段 0，和那个区段的 y 区段坐标相同了。
    let c = camera([FAR_CAM_2[0], 15, FAR_CAM_2[2]], 0.5, look);
    assert_eq!(cam_section(&c).y, FAR_SECTION[1], "前提：y 轴上的区段坐标变得和那个区段相同");
    assert_eq!(same_axes(&c, FAR_SECTION), 1, "前提：只有 y 这一个轴相同");
    // 眼睛在 (106.5,15.5,41.5)：A 是 9216+49+1681=10946，B 是 10201+49+676=10926，A 远、B 近，和旧次序相反。
    let want = far_to_near(&c, FAR_SECTION, &[FAR_A, FAR_B]);
    assert_eq!(want, [FAR_A.0, FAR_B.0], "前提：按这时的眼睛位置是 A 远、B 近，和旧次序不同");

    let out = g.collect(&c, ASPECT);
    assert_eq!(faces_of(&out, FAR_SECTION), want, "那个区段的面按这时的眼睛位置重排");
}

// 场景：相机离开同一行的那一步也重排
#[test]
fn far_section_resorts_when_camera_leaves_its_row() {
    // 区段 (0,0,0)；相机的 x、y 固定在格 (48, 24)（x 区段 3、y 区段 1），朝区段中心看。
    // P0 = z 格 15（z 区段 0，和区段同一行）；P1 = z 格 16（跨进 z 区段 1）；P2 = z 格 17（还在 z 区段 1）。
    let section = [0, 0, 0];
    let look = toward([48, 24, 15], 0.5, section);
    let [c0, c1, c2] = [15, 16, 17].map(|z| camera([48, 24, z], 0.5, look));
    // 眼睛 (48.5, 24.5, z+0.5)，四个面的 y 都是 8.5（y 项都是 256）。距离平方：
    //                         P0     P1     P2
    // A(1) (10.5, 8.5,  0.5)  1925   1956   1989
    // B(2) ( 7.5, 8.5, 15.5)  1937   1938   1941
    // C(3) ( 5.5, 8.5,  0.5)  2330   2361   2394
    // D(4) ( 2.5, 8.5, 15.5)  2372   2373   2376
    // P0→P1 时 A、B 的远近反过来；P1→P2 时 C、D 的远近反过来。
    let faces = [(1u64, [10.5, 8.5, 0.5]), (2, [7.5, 8.5, 15.5]), (3, [5.5, 8.5, 0.5]), (4, [2.5, 8.5, 15.5])];
    let (a, b, c, d) = (faces[0].1, faces[1].1, faces[2].1, faces[3].1);

    for cam in [&c0, &c1, &c2] {
        assert!(!is_close(cam, section), "前提：三个位置上这个区段都不在近处");
        assert_ne!(cam_section(cam).x, section[0], "前提：x 区段坐标始终和相机不同");
        assert_ne!(cam_section(cam).y, section[1], "前提：y 区段坐标始终和相机不同");
    }
    assert_eq!(cam_section(&c0).z, section[2], "前提：P0 时相机和区段的 z 区段坐标相同");
    assert_eq!(same_axes(&c0, section), 1, "前提：P0 时只有 z 这一个轴相同");
    assert_eq!(same_axes(&c1, section), 0, "前提：P1 时三个轴都不同了");
    assert_eq!(same_axes(&c2, section), 0, "前提：P2 时三个轴也都不同");
    assert_ne!(cam_section(&c0), cam_section(&c1), "前提：P0→P1 跨出了这个 z 区段");
    assert_eq!(cam_section(&c1), cam_section(&c2), "前提：P1→P2 没有跨区段");
    assert_ne!(c1.block, c2.block, "前提：P1→P2 相机换了格子");
    assert!(dist2(&c0, section, a) < dist2(&c0, section, b), "前提：P0 时 A 比 B 近");
    assert!(dist2(&c1, section, a) > dist2(&c1, section, b), "前提：P1 时 A 比 B 远（和 P0 相反）");
    assert!(dist2(&c1, section, c) < dist2(&c1, section, d), "前提：P1 时 C 比 D 近");
    assert!(dist2(&c2, section, c) > dist2(&c2, section, d), "前提：P2 时 C 比 D 远（和 P1 相反）");
    let (want0, want1, want2) = (far_to_near(&c0, section, &faces), far_to_near(&c1, section, &faces), far_to_near(&c2, section, &faces));
    assert_eq!(want0, [4, 3, 2, 1], "前提：按 P0 的眼睛位置从远到近");
    assert_eq!(want1, [4, 3, 1, 2], "前提：按 P1 的眼睛位置从远到近，和 P0 不同");
    assert_eq!(want2, [3, 4, 1, 2], "前提：按 P2 的眼睛位置从远到近，和 P1 不同");

    let mut g = Glass::default();
    g.set(section, faces.to_vec());
    let at0 = g.collect(&c0, ASPECT);
    assert_eq!(faces_of(&at0, section), want0, "P0：按当时的眼睛位置排");

    let at1 = g.collect(&c1, ASPECT);
    assert_eq!(faces_of(&at1, section), want1, "P1：相机离开了同一行（哪一侧变了），按挪完以后的眼睛位置排");

    let at2 = g.collect(&c2, ASPECT);
    assert_eq!(faces_of(&at2, section), want1, "P2：不同行、不在近处、哪一侧没变，次序还是 P1 的");
}

// ---------------- 需求：没变就不重拼 ----------------

// 场景：原地不动不重传
#[test]
fn standing_still_keeps_version() {
    let section = [0, 0, 0];
    let cam = camera([8, 8, 18], 0.5, Vec3::NEG_Z);
    let mut g = Glass::default();
    g.set(section, vec![(1, [8.5, 8.5, 15.5]), (2, [8.5, 8.5, 9.5]), (3, [8.5, 8.5, 12.5])]);

    let first = g.collect(&cam, ASPECT);
    assert_eq!(first.1.len(), 1, "前提：区段在视野里");
    let second = g.collect(&cam, ASPECT);

    assert_eq!(second.2, first.2, "相机不动，两次的版本号相同");
    assert_eq!(*second.0, *first.0, "面也是同一份");
}

// 场景：远处区段没重排时不重传
#[test]
fn far_section_without_resort_keeps_version() {
    let (mut g, _, c1, c2) = far_rig();

    let before = g.collect(&c1, ASPECT);
    assert_eq!(before.1.len(), 1, "前提：挪之前视野里只有这一个区段");
    assert_eq!(before.1[0].origin, [0, 0, 0], "前提：就是那个远处区段");

    let after = g.collect(&c2, ASPECT);
    assert_eq!(after.1.len(), 1, "前提：挪之后视野里还是只有这一个区段（先后没变）");
    assert_eq!(after.1[0].origin, [0, 0, 0], "前提：还是那个远处区段");
    assert_eq!(after.2, before.2, "版本号不变");
    assert_eq!(*after.0, *before.0, "面也是同一份");
}

// 场景：重排了就重传
#[test]
fn resort_bumps_version() {
    let (mut g, c1, c2) = near_rig();

    let before = g.collect(&c1, ASPECT);
    assert_eq!(before.1.len(), 1, "前提：近处的区段在视野里");

    let after = g.collect(&c2, ASPECT);
    assert_eq!(after.1.len(), 1, "前提：挪之后它还在视野里");
    assert_eq!(after.2, before.2 + 1, "相机挪了一格、近处的区段重排了，版本号加一");
}
