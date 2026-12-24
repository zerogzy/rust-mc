// 兼容桥里 VoxelShape、Shapes 的自测：和"逐个小格子算"的笨办法比，再加几个手算的形状。
// 不碰引擎，CI 上也能跑。用法见同目录 README.md。全过退出 0，有不对的退出 1。

import java.util.Map;
import java.util.Random;
import net.minecraft.core.Direction;
import net.minecraft.world.phys.shapes.BooleanOp;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;

public final class ShapesTest {
    /** 每条边切 16 格，形状的坐标都落在格线上。 */
    static final int N = 16;

    static int passed;
    static int failed;

    static void check(boolean ok, String what) {
        if (ok) {
            passed++;
        } else {
            failed++;
            System.out.println("不对：" + what);
        }
    }

    /** 形状盖住的小格子；盒子互相重叠、伸出方块外都算错。 */
    static boolean[] cells(VoxelShape shape) {
        boolean[] out = new boolean[N * N * N];
        float[] b = shape.rmcBoxes();
        for (int i = 0; i < b.length; i += 6) {
            for (int x = Math.round(b[i] * N); x < Math.round(b[i + 3] * N); x++) {
                for (int y = Math.round(b[i + 1] * N); y < Math.round(b[i + 4] * N); y++) {
                    for (int z = Math.round(b[i + 2] * N); z < Math.round(b[i + 5] * N); z++) {
                        int at = at(x, y, z);
                        if (out[at]) {
                            throw new IllegalStateException("盒子重叠");
                        }
                        out[at] = true;
                    }
                }
            }
        }
        return out;
    }

    static int at(int x, int y, int z) {
        return (x * N + y) * N + z;
    }

    static VoxelShape box(double x1, double y1, double z1, double x2, double y2, double z2) {
        return Shapes.box(x1 / N, y1 / N, z1 / N, x2 / N, y2 / N, z2 / N);
    }

    /** 一个随机形状和它该盖住的格子，同一批盒子分别算。 */
    record Sample(VoxelShape shape, boolean[] cells) {
        static Sample random(Random r) {
            VoxelShape shape = Shapes.empty();
            boolean[] cells = new boolean[N * N * N];
            for (int n = 1 + r.nextInt(4); n > 0; n--) {
                int[] a = new int[6];
                for (int i = 0; i < 3; i++) {
                    a[i] = r.nextInt(N);
                    a[i + 3] = a[i] + 1 + r.nextInt(N - a[i]);
                }
                shape = Shapes.or(shape, box(a[0], a[1], a[2], a[3], a[4], a[5]));
                for (int x = a[0]; x < a[3]; x++) {
                    for (int y = a[1]; y < a[4]; y++) {
                        for (int z = a[2]; z < a[5]; z++) {
                            cells[at(x, y, z)] = true;
                        }
                    }
                }
            }
            return new Sample(shape, cells);
        }
    }

    static void joins() {
        Map<String, BooleanOp> ops = Map.of(
                "OR", BooleanOp.OR, "AND", BooleanOp.AND, "ONLY_FIRST", BooleanOp.ONLY_FIRST,
                "ONLY_SECOND", BooleanOp.ONLY_SECOND, "NOT_SAME", BooleanOp.NOT_SAME);
        Random r = new Random(1);
        for (int round = 0; round < 200; round++) {
            Sample a = Sample.random(r);
            Sample b = Sample.random(r);
            check(java.util.Arrays.equals(cells(a.shape), a.cells), "合并多个盒子，第 " + round + " 轮");
            for (var op : ops.entrySet()) {
                boolean[] want = new boolean[a.cells.length];
                boolean any = false;
                for (int i = 0; i < want.length; i++) {
                    want[i] = op.getValue().apply(a.cells[i], b.cells[i]);
                    any |= want[i];
                }
                VoxelShape got = Shapes.join(a.shape, b.shape, op.getValue());
                check(java.util.Arrays.equals(cells(got), want), op.getKey() + "，第 " + round + " 轮");
                check(got.isEmpty() == !any, op.getKey() + " 的 isEmpty，第 " + round + " 轮");
                check(Shapes.joinIsNotEmpty(a.shape, b.shape, op.getValue()) == any, op.getKey() + " 的 joinIsNotEmpty，第 " + round + " 轮");
            }
        }
    }

    static void turns() {
        Random r = new Random(2);
        for (int round = 0; round < 100; round++) {
            Sample a = Sample.random(r);
            boolean[] want = a.cells;
            Map<Direction, VoxelShape> turned = Shapes.rotateHorizontal(a.shape);
            for (Direction d : new Direction[] {Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST}) {
                check(java.util.Arrays.equals(cells(turned.get(d)), want), "转到 " + d + "，第 " + round + " 轮");
                boolean[] next = new boolean[want.length];
                for (int x = 0; x < N; x++) {
                    for (int y = 0; y < N; y++) {
                        for (int z = 0; z < N; z++) {
                            next[at(N - 1 - z, y, x)] = want[at(x, y, z)];
                        }
                    }
                }
                want = next;
            }
        }
        // 贴着南边（z 13–16）的门板朝北，朝东时该贴着西边
        float[] east = Shapes.rotateHorizontal(box(0, 0, 13, 16, 16, 16)).get(Direction.EAST).rmcBoxes();
        check(java.util.Arrays.equals(east, new float[] {0, 0, 0, 3 / 16f, 1, 1}), "门板朝东 " + java.util.Arrays.toString(east));
    }

    static void faces() {
        Random r = new Random(3);
        for (int round = 0; round < 100; round++) {
            Sample a = Sample.random(r);
            for (Direction d : Direction.values()) {
                int edge = d.getAxisDirection() == Direction.AxisDirection.POSITIVE ? N - 1 : 0;
                boolean[] want = new boolean[a.cells.length];
                for (int x = 0; x < N; x++) {
                    for (int y = 0; y < N; y++) {
                        for (int z = 0; z < N; z++) {
                            want[at(x, y, z)] = a.cells[switch (d.getAxis()) {
                                case X -> at(edge, y, z);
                                case Y -> at(x, edge, z);
                                case Z -> at(x, y, edge);
                            }];
                        }
                    }
                }
                check(java.util.Arrays.equals(cells(a.shape.getFaceShape(d)), want), d + " 面，第 " + round + " 轮");
            }
        }
    }

    static void odds() {
        VoxelShape slab = box(0, 0, 0, 16, 8, 16);
        VoxelShape whole = Shapes.or(slab, box(0, 8, 0, 16, 16, 16));
        check(whole.rmcBoxes().length == 6, "两块半砖并成一个盒子");
        check(!Shapes.joinIsNotEmpty(Shapes.block(), whole, BooleanOp.NOT_SAME), "两块半砖等于整块");
        check(Shapes.join(slab, slab, BooleanOp.ONLY_FIRST).isEmpty(), "自己减自己是空的");
        check(Shapes.or(Shapes.empty(), slab) == slab && Shapes.or(slab, Shapes.empty()) == slab, "并上空的还是自己");
        check(Shapes.box(0, 0, 0, 1, 1.0E-8, 1).isEmpty(), "太薄的盒子是空的");
        // 差一点点的两条切割线算同一条，不留下头发丝一样的缝
        VoxelShape near = Shapes.or(slab, Shapes.box(0, 0.5 + 1.0E-9, 0, 1, 1, 1));
        check(near.rmcBoxes().length == 6, "切割线差 1e-9 时合得上");
        VoxelShape up = slab.move(0, 0.5, 0);
        check(up.min(Direction.Axis.Y) == 0.5 && up.max(Direction.Axis.Y) == 1.0 && slab.max(Direction.Axis.Y) == 0.5, "平移");
        check(Shapes.empty().min(Direction.Axis.X) == Double.POSITIVE_INFINITY, "空形状的最小值");
        // 栅栏碰撞高 24，伸出方块也要保留
        VoxelShape tall = Shapes.or(box(6, 0, 6, 10, 24, 10), box(6, 0, 0, 10, 24, 6));
        check(tall.max(Direction.Axis.Y) == 1.5 && tall.rmcBoxes().length == 6, "高过一格的形状");
        try {
            Shapes.box(1, 0, 0, 0, 1, 1);
            check(false, "上下界反了要抛异常");
        } catch (IllegalArgumentException e) {
            check(true, "");
        }
    }

    public static void main(String[] args) {
        joins();
        turns();
        faces();
        odds();
        System.out.println(passed + " 过，" + failed + " 失败");
        System.exit(failed == 0 ? 0 : 1);
    }
}
