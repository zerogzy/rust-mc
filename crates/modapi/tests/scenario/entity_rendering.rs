//! 规格 entity-rendering 的「模型层定义」场景（openspec 变更 mod-entities，第 6 组；design.md D9、D14）。
//!
//! 纯逻辑：只用 `modapi::client::model` 定义层、烘焙、检查零件树和面，不碰显卡。
//! 面的字节格式（`BakedLayer::faces`）：一个面 96 字节，4 个顶点各 24 字节——
//! 坐标 3×f32 小端（像素）、UV 2×f32 小端（像素）、法线 3×i8、骨头号 u8（零件的深度优先序号，根是 0）。

use modapi::client::model::*;

/// 浮点比较的容差（UV、位置）。
const EPS: f32 = 1e-4;
/// 姿势还原的容差。
const EPS_POSE: f32 = 1e-6;

/// 一个顶点。
#[derive(Clone, Copy, Debug)]
struct Vertex {
    pos: [f32; 3],
    uv: [f32; 2],
    normal: [i8; 3],
    bone: u8,
}

/// 一个面：4 个顶点。
#[derive(Clone, Copy, Debug)]
struct Face {
    v: [Vertex; 4],
}

/// 面朝哪个轴的哪一边。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dir {
    NegX,
    PosX,
    NegY,
    PosY,
    NegZ,
    PosZ,
}

const ALL_DIRS: [Dir; 6] = [Dir::NegX, Dir::PosX, Dir::NegY, Dir::PosY, Dir::NegZ, Dir::PosZ];

fn f32_at(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// 把 `faces` 字节拆成面；长度必须是 96 的整数倍。
fn parse_faces(bytes: &[u8]) -> Vec<Face> {
    assert_eq!(bytes.len() % 96, 0, "面的字节数 {} 不是 96 的整数倍", bytes.len());
    bytes
        .chunks_exact(96)
        .map(|f| {
            let mut v = [Vertex { pos: [0.0; 3], uv: [0.0; 2], normal: [0; 3], bone: 0 }; 4];
            for (i, vert) in v.iter_mut().enumerate() {
                let o = i * 24;
                vert.pos = [f32_at(f, o), f32_at(f, o + 4), f32_at(f, o + 8)];
                vert.uv = [f32_at(f, o + 12), f32_at(f, o + 16)];
                vert.normal = [f[o + 20] as i8, f[o + 21] as i8, f[o + 22] as i8];
                vert.bone = f[o + 23];
            }
            Face { v }
        })
        .collect()
}

/// 由法线判断面朝向：法线必须只在一个轴上非 0，且 4 个顶点的法线一样。
fn face_dir(face: &Face) -> Dir {
    let n = face.v[0].normal;
    for vert in &face.v {
        assert_eq!(vert.normal, n, "一个面 4 个顶点的法线不一样：{face:?}");
    }
    let nonzero: Vec<usize> = (0..3).filter(|&i| n[i] != 0).collect();
    assert_eq!(nonzero.len(), 1, "面的法线 {n:?} 不是沿某一个轴的");
    let axis = nonzero[0];
    let pos = n[axis] > 0;
    match (axis, pos) {
        (0, false) => Dir::NegX,
        (0, true) => Dir::PosX,
        (1, false) => Dir::NegY,
        (1, true) => Dir::PosY,
        (2, false) => Dir::NegZ,
        _ => Dir::PosZ,
    }
}

/// 面的 4 个顶点 UV 的范围：((u_min, u_max), (v_min, v_max))。
fn uv_range(face: &Face) -> ((f32, f32), (f32, f32)) {
    let us = face.v.iter().map(|x| x.uv[0]);
    let vs = face.v.iter().map(|x| x.uv[1]);
    let (u0, u1) = us.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    let (v0, v1) = vs.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    ((u0, u1), (v0, v1))
}

/// 断言面的 UV 范围是 u∈[u0,u1]、v∈[v0,v1]。
fn assert_uv(face: &Face, what: &str, u0: f32, v0: f32, u1: f32, v1: f32) {
    let ((fu0, fu1), (fv0, fv1)) = uv_range(face);
    let ok = (fu0 - u0).abs() < EPS && (fu1 - u1).abs() < EPS && (fv0 - v0).abs() < EPS && (fv1 - v1).abs() < EPS;
    assert!(ok, "{what} 的 UV 范围应是 u∈[{u0},{u1}]、v∈[{v0},{v1}]，实际 u∈[{fu0},{fu1}]、v∈[{fv0},{fv1}]");
}

/// 按法线把面分到 6 个方向上，每个方向必须正好一面，返回按 `ALL_DIRS` 顺序排的面。
fn faces_by_dir(faces: &[Face]) -> [Face; 6] {
    assert_eq!(faces.len(), 6, "一个方块应有 6 个面，实际 {}", faces.len());
    let mut out: [Option<Face>; 6] = [None; 6];
    for f in faces {
        let d = face_dir(f);
        let i = ALL_DIRS.iter().position(|x| *x == d).unwrap();
        assert!(out[i].is_none(), "法线方向 {d:?} 出现了不止一面");
        out[i] = Some(*f);
    }
    out.map(|f| f.expect("每个法线方向都应正好一面"))
}

fn dir_face(faces: &[Face; 6], d: Dir) -> Face {
    faces[ALL_DIRS.iter().position(|x| *x == d).unwrap()]
}

/// 断言面的 4 个顶点在某个轴上都落在给定值（面在方块的那一边）。
fn assert_on_plane(face: &Face, axis: usize, value: f32, what: &str) {
    for vert in &face.v {
        assert!((vert.pos[axis] - value).abs() < EPS, "{what} 的顶点 {:?} 第 {axis} 轴应是 {value}", vert.pos);
    }
}

/// entity-rendering / 模型层定义 / 一个方块的 6 个面
#[test]
fn one_cube_six_faces() {
    let mut mesh = MeshDefinition::new();
    mesh.get_root().add_or_replace_child("head", CubeListBuilder::create().tex_offs(0, 0).add_box(-2.0, -4.0, -2.0, 4.0, 4.0, 5.0), PartPose::ZERO);
    let layer = LayerDefinition::create(mesh, 32, 32);
    let baked = layer.bake();

    // 零件树：根加 head，head 有 1 个方块
    assert_eq!(baked.parts, 2, "零件数（含根）应是 2");
    let head = baked.root.get_child("head").expect("应有 head");
    assert_eq!(head.cubes.len(), 1);

    let faces = parse_faces(&baked.faces);
    // 先确认形态：6 个面、每个法线方向正好一面
    let by_dir = faces_by_dir(&faces);

    // 6 个面都属于 head（深度优先序号：根 0、head 1）
    for f in &faces {
        for vert in &f.v {
            assert_eq!(vert.bone, 1, "head 的面的骨头号应是 1，实际 {}", vert.bone);
        }
    }

    // 法线和面所在的那一边对得上（head 姿势是 ZERO，坐标就是方块坐标：x∈[-2,2]、y∈[-4,0]、z∈[-2,3]）
    assert_on_plane(&dir_face(&by_dir, Dir::NegX), 0, -2.0, "x 最小的面");
    assert_on_plane(&dir_face(&by_dir, Dir::PosX), 0, 2.0, "x 最大的面");
    assert_on_plane(&dir_face(&by_dir, Dir::NegY), 1, -4.0, "y 最小的面");
    assert_on_plane(&dir_face(&by_dir, Dir::PosY), 1, 0.0, "y 最大的面");
    assert_on_plane(&dir_face(&by_dir, Dir::NegZ), 2, -2.0, "z 最小的面");
    assert_on_plane(&dir_face(&by_dir, Dir::PosZ), 2, 3.0, "z 最大的面");

    // UV（像素）照规格
    assert_uv(&dir_face(&by_dir, Dir::NegY), "y 最小的面", 5.0, 0.0, 9.0, 5.0);
    // 规格写 (9,5)-(13,0)：v 方向反着，范围是 u∈[9,13]、v∈[0,5]
    assert_uv(&dir_face(&by_dir, Dir::PosY), "y 最大的面", 9.0, 0.0, 13.0, 5.0);
    assert_uv(&dir_face(&by_dir, Dir::NegX), "x 最小的面", 0.0, 5.0, 5.0, 9.0);
    assert_uv(&dir_face(&by_dir, Dir::NegZ), "z 最小的面", 5.0, 5.0, 9.0, 9.0);
    assert_uv(&dir_face(&by_dir, Dir::PosX), "x 最大的面", 9.0, 5.0, 14.0, 9.0);
    assert_uv(&dir_face(&by_dir, Dir::PosZ), "z 最大的面", 14.0, 5.0, 18.0, 9.0);
}

/// 烘焙 `texOffs(20, 10)[.mirror()].addBox(0, 0, -1, 1, 7, 3)`，返回按方向分好的面。
fn bake_arm(mirror: bool) -> [Face; 6] {
    let mut mesh = MeshDefinition::new();
    mesh.get_root().add_or_replace_child("arm", CubeListBuilder::create().tex_offs(20, 10).mirror_if(mirror).add_box(0.0, 0.0, -1.0, 1.0, 7.0, 3.0), PartPose::ZERO);
    let baked = LayerDefinition::create(mesh, 64, 64).bake();
    let arm = baked.root.get_child("arm").expect("应有 arm");
    assert_eq!(arm.cubes.len(), 1);
    assert_eq!(arm.cubes[0].mirror, mirror, "方块的 mirror 标记应是 {mirror}");
    let faces = parse_faces(&baked.faces);
    let by_dir = faces_by_dir(&faces);
    // 法线和面所在的那一边对得上（x∈[0,1]）
    assert_on_plane(&dir_face(&by_dir, Dir::NegX), 0, 0.0, "x 最小的面");
    assert_on_plane(&dir_face(&by_dir, Dir::PosX), 0, 1.0, "x 最大的面");
    by_dir
}

/// entity-rendering / 模型层定义 / 镜像的方块
#[test]
fn mirrored_cube() {
    // mirror()：x 最大的面 (20,13)-(23,20)，x 最小的面 (24,13)-(27,20)
    let m = bake_arm(true);
    assert_uv(&dir_face(&m, Dir::PosX), "mirror 时 x 最大的面", 20.0, 13.0, 23.0, 20.0);
    assert_uv(&dir_face(&m, Dir::NegX), "mirror 时 x 最小的面", 24.0, 13.0, 27.0, 20.0);

    // 不写 mirror()：这两面对调
    let n = bake_arm(false);
    assert_uv(&dir_face(&n, Dir::PosX), "不 mirror 时 x 最大的面", 24.0, 13.0, 27.0, 20.0);
    assert_uv(&dir_face(&n, Dir::NegX), "不 mirror 时 x 最小的面", 20.0, 13.0, 23.0, 20.0);
}

/// 断言零件当前姿势是规格里的初始姿势。
fn assert_initial_pose(p: &ModelPart, when: &str) {
    let got = [p.x, p.y, p.z, p.x_rot, p.y_rot, p.z_rot, p.x_scale, p.y_scale, p.z_scale];
    let want = [2.5, 12.0, 0.0, 0.0, 0.0, -0.08726646, 1.0, 1.0, 1.0];
    let names = ["x", "y", "z", "x_rot", "y_rot", "z_rot", "x_scale", "y_scale", "z_scale"];
    for i in 0..9 {
        assert!((got[i] - want[i]).abs() < EPS_POSE, "{when}：{} 应是 {}，实际 {}", names[i], want[i], got[i]);
    }
}

/// entity-rendering / 模型层定义 / 初始姿势和还原
#[test]
fn initial_pose_and_reset() {
    let mut mesh = MeshDefinition::new();
    mesh.get_root().add_or_replace_child("tail", CubeListBuilder::create().add_box(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), PartPose::offset_and_rotation(2.5, 12.0, 0.0, 0.0, 0.0, -0.08726646));
    let mut root = LayerDefinition::create(mesh, 32, 32).bake_root();

    assert_initial_pose(root.get_child("tail").unwrap(), "烘焙出来时");

    // 改 y、zRot，再用 reset_pose 还原
    {
        let tail = root.get_child_mut("tail").unwrap();
        tail.y = 20.0;
        tail.z_rot = 1.0;
        assert_eq!(tail.y, 20.0);
        assert_eq!(tail.z_rot, 1.0);
        tail.reset_pose();
    }
    assert_initial_pose(root.get_child("tail").unwrap(), "reset_pose 以后");

    // 再改一次，从根上用 reset_all 还原
    {
        let tail = root.get_child_mut("tail").unwrap();
        tail.y = 20.0;
        tail.z_rot = 1.0;
    }
    root.reset_all();
    assert_initial_pose(root.get_child("tail").unwrap(), "reset_all 以后");
}

fn assert_pose(p: PartPose, pos: [f32; 3], scale: [f32; 3], what: &str) {
    let got_pos = [p.x, p.y, p.z];
    let got_scale = [p.x_scale, p.y_scale, p.z_scale];
    for i in 0..3 {
        assert!((got_pos[i] - pos[i]).abs() < EPS, "{what} 的位置应是 {pos:?}，实际 {got_pos:?}");
        assert!((got_scale[i] - scale[i]).abs() < EPS, "{what} 的缩放应是 {scale:?}，实际 {got_scale:?}");
    }
}

/// entity-rendering / 模型层定义 / 幼体变换
#[test]
fn baby_model_transform() {
    let mut mesh = MeshDefinition::new();
    mesh.get_root().add_or_replace_child("head", CubeListBuilder::create().tex_offs(0, 0).add_box(-2.0, -4.0, -2.0, 4.0, 4.0, 4.0), PartPose::offset(0.0, 12.0, 0.0));
    mesh.get_root().add_or_replace_child("body", CubeListBuilder::create().tex_offs(0, 8).add_box(-3.0, -3.0, -2.0, 6.0, 6.0, 4.0), PartPose::offset(0.0, 12.0, 1.0));
    let head_cubes_before = mesh.root().get_child("head").unwrap().cubes.clone();
    let body_cubes_before = mesh.root().get_child("body").unwrap().cubes.clone();
    assert_eq!(head_cubes_before.len(), 1);
    assert_eq!(body_cubes_before.len(), 1);

    let layer = LayerDefinition::create(mesh, 32, 32).apply(&BabyModelTransform::new(&["head"]));
    // 贴图尺寸不变
    assert_eq!((layer.tex_width, layer.tex_height), (32, 32));

    // 定义上的姿势
    let def_head = layer.mesh.root().get_child("head").expect("变换后应有 head");
    let def_body = layer.mesh.root().get_child("body").expect("变换后应有 body");
    assert_pose(def_head.pose, [0.0, 17.0, 2.0], [1.0, 1.0, 1.0], "head（定义）");
    assert_pose(def_body.pose, [0.0, 18.0, 0.5], [0.5, 0.5, 0.5], "body（定义）");
    // 方块不变
    assert_eq!(def_head.cubes, head_cubes_before, "head 的方块变了");
    assert_eq!(def_body.cubes, body_cubes_before, "body 的方块变了");

    // 烘焙出来的零件
    let root = layer.bake_root();
    let head = root.get_child("head").unwrap();
    let body = root.get_child("body").unwrap();
    assert_pose(head.store_pose(), [0.0, 17.0, 2.0], [1.0, 1.0, 1.0], "head（烘焙）");
    assert_pose(body.store_pose(), [0.0, 18.0, 0.5], [0.5, 0.5, 0.5], "body（烘焙）");
    assert_eq!(head.cubes, head_cubes_before, "烘焙后 head 的方块变了");
    assert_eq!(body.cubes, body_cubes_before, "烘焙后 body 的方块变了");
}

/// entity-rendering / 模型层定义 / 同名零件后加的替换先加的
#[test]
fn same_name_child_replaces() {
    let mut mesh = MeshDefinition::new();
    mesh.get_root().add_or_replace_child("body", CubeListBuilder::create().add_box(0.0, 0.0, 0.0, 4.0, 4.0, 4.0), PartPose::ZERO);
    mesh.get_root().add_or_replace_child("body", CubeListBuilder::create().add_box(0.0, 0.0, 0.0, 2.0, 2.0, 2.0), PartPose::ZERO);
    let baked = LayerDefinition::create(mesh, 32, 32).bake();

    let children = baked.root.children();
    assert_eq!(children.len(), 1, "根下应只有一个子零件，实际 {}", children.len());
    assert_eq!(children[0].0, "body");
    let body = baked.root.get_child("body").unwrap();
    assert_eq!(body.cubes.len(), 1, "body 应只有 1 个方块");
    assert_eq!(body.cubes[0].size, [2.0, 2.0, 2.0], "body 的方块应是 2×2×2 的那个");
    // 只有一个方块，面也只有 6 个
    assert_eq!(baked.parts, 2, "零件数（含根）应是 2");
    assert_eq!(baked.faces.len(), 6 * 96, "应只有 6 个面");
}

/// entity-rendering / 模型层定义 / 取不存在的子零件
#[test]
fn missing_child_is_error() {
    let mut mesh = MeshDefinition::new();
    mesh.get_root().add_or_replace_child("body", CubeListBuilder::create().add_box(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), PartPose::ZERO);
    let root = LayerDefinition::create(mesh, 32, 32).bake_root();
    let err = root.get_child("nope").expect_err("取不存在的子零件应报错");
    assert!(err.contains("nope"), "报错里应有零件名 nope，实际：{err}");
}
