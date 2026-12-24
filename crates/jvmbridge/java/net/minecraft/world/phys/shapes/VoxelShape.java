package net.minecraft.world.phys.shapes;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.core.Direction;
import net.minecraft.core.Vec3i;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;

/**
 * 三个轴各切若干刀分成的格子，每格实或空。
 *
 * <p>原版是抽象类，按坐标能不能落在 1/8 格上分成几种子类；这里只有 Cells 一种，坐标一律存小数。
 */
public abstract class VoxelShape {
    /** 每个轴的切割线，从小到大；空形状是三个长度 1 的数组。 */
    final double[][] cuts;
    /** 下标 (x * ny + y) * nz + z。 */
    final boolean[] full;
    private final boolean empty;

    static final class Cells extends VoxelShape {
        Cells(double[] xs, double[] ys, double[] zs, boolean[] full) {
            super(xs, ys, zs, full);
        }
    }

    private VoxelShape(double[] xs, double[] ys, double[] zs, boolean[] full) {
        this.cuts = new double[][] {xs, ys, zs};
        this.full = full;
        boolean any = false;
        for (boolean cell : full) {
            any |= cell;
        }
        this.empty = !any;
    }

    int size(Direction.Axis axis) {
        return this.cuts[axis.ordinal()].length - 1;
    }

    private int cell(int x, int y, int z) {
        return (x * (this.cuts[1].length - 1) + y) * (this.cuts[2].length - 1) + z;
    }

    boolean isFull(int x, int y, int z) {
        return x >= 0 && y >= 0 && z >= 0
                && x < this.cuts[0].length - 1 && y < this.cuts[1].length - 1 && z < this.cuts[2].length - 1
                && this.full[this.cell(x, y, z)];
    }

    public boolean isEmpty() {
        return this.empty;
    }

    /** 空形状返回正无穷，照原版。 */
    public double min(Direction.Axis axis) {
        double min = Double.POSITIVE_INFINITY;
        for (Box box : this.boxes()) {
            min = Math.min(min, axis.choose(box.x1, box.y1, box.z1));
        }
        return min;
    }

    /** 空形状返回负无穷，照原版。 */
    public double max(Direction.Axis axis) {
        double max = Double.NEGATIVE_INFINITY;
        for (Box box : this.boxes()) {
            max = Math.max(max, axis.choose(box.x2, box.y2, box.z2));
        }
        return max;
    }

    public AABB bounds() {
        if (this.empty) {
            throw new UnsupportedOperationException("No bounds for empty shape.");
        }
        return new AABB(
                this.min(Direction.Axis.X), this.min(Direction.Axis.Y), this.min(Direction.Axis.Z),
                this.max(Direction.Axis.X), this.max(Direction.Axis.Y), this.max(Direction.Axis.Z));
    }

    public VoxelShape singleEncompassing() {
        if (this.empty) {
            return Shapes.empty();
        }
        AABB box = this.bounds();
        return Shapes.box(box.minX, box.minY, box.minZ, box.maxX, box.maxY, box.maxZ);
    }

    public VoxelShape move(Vec3 delta) {
        return this.move(delta.x, delta.y, delta.z);
    }

    public VoxelShape move(Vec3i delta) {
        return this.move(delta.getX(), delta.getY(), delta.getZ());
    }

    public VoxelShape move(double dx, double dy, double dz) {
        return this.empty
                ? Shapes.empty()
                : new Cells(shifted(this.cuts[0], dx), shifted(this.cuts[1], dy), shifted(this.cuts[2], dz), this.full);
    }

    private static double[] shifted(double[] cuts, double by) {
        double[] out = cuts.clone();
        for (int i = 0; i < out.length; i++) {
            out[i] += by;
        }
        return out;
    }

    /** 去掉两边一样的切割线，盖住的区域不变。 */
    public VoxelShape optimize() {
        if (this.empty) {
            return Shapes.empty();
        }
        int[] xs = this.usefulCuts(0);
        int[] ys = this.usefulCuts(1);
        int[] zs = this.usefulCuts(2);
        if (xs.length == this.cuts[0].length && ys.length == this.cuts[1].length && zs.length == this.cuts[2].length) {
            return this;
        }
        boolean[] cells = new boolean[(xs.length - 1) * (ys.length - 1) * (zs.length - 1)];
        int at = 0;
        for (int x = 0; x < xs.length - 1; x++) {
            for (int y = 0; y < ys.length - 1; y++) {
                for (int z = 0; z < zs.length - 1; z++) {
                    cells[at++] = this.full[this.cell(xs[x], ys[y], zs[z])];
                }
            }
        }
        return new Cells(picked(this.cuts[0], xs), picked(this.cuts[1], ys), picked(this.cuts[2], zs), cells);
    }

    private static double[] picked(double[] cuts, int[] keep) {
        double[] out = new double[keep.length];
        for (int i = 0; i < keep.length; i++) {
            out[i] = cuts[keep[i]];
        }
        return out;
    }

    /** 这个轴上两边的格子不全一样的切割线。 */
    private int[] usefulCuts(int axis) {
        int[] keep = new int[this.cuts[axis].length];
        int count = 0;
        for (int i = 0; i < keep.length; i++) {
            if (!this.sameSlabs(axis, i - 1, i)) {
                keep[count++] = i;
            }
        }
        return java.util.Arrays.copyOf(keep, count);
    }

    private boolean sameSlabs(int axis, int a, int b) {
        int u = this.cuts[(axis + 1) % 3].length - 1;
        int v = this.cuts[(axis + 2) % 3].length - 1;
        for (int i = 0; i < u; i++) {
            for (int j = 0; j < v; j++) {
                if (this.slabCell(axis, a, i, j) != this.slabCell(axis, b, i, j)) {
                    return false;
                }
            }
        }
        return true;
    }

    private boolean slabCell(int axis, int slab, int i, int j) {
        return switch (axis) {
            case 0 -> this.isFull(slab, i, j);
            case 1 -> this.isFull(j, slab, i);
            default -> this.isFull(i, j, slab);
        };
    }

    private record Box(double x1, double y1, double z1, double x2, double y2, double z2) {}

    /** 拆成不重叠的盒子。先沿 z 连成条，再向 x 扩，最后向 y 扩，顺序和原版的 forAllBoxes 一样。 */
    private List<Box> boxes() {
        List<Box> out = new ArrayList<>();
        if (this.empty) {
            return out;
        }
        int nx = this.cuts[0].length - 1;
        int ny = this.cuts[1].length - 1;
        int nz = this.cuts[2].length - 1;
        boolean[] left = this.full.clone();
        for (int y = 0; y < ny; y++) {
            for (int x = 0; x < nx; x++) {
                for (int z = 0; z < nz; z++) {
                    if (!left[this.cell(x, y, z)]) {
                        continue;
                    }
                    int z2 = z + 1;
                    while (z2 < nz && left[this.cell(x, y, z2)]) {
                        z2++;
                    }
                    int x2 = x + 1;
                    while (x2 < nx && this.strip(left, x2, y, z, z2)) {
                        x2++;
                    }
                    int y2 = y + 1;
                    while (y2 < ny && this.sheet(left, x, x2, y2, z, z2)) {
                        y2++;
                    }
                    for (int i = x; i < x2; i++) {
                        for (int j = y; j < y2; j++) {
                            java.util.Arrays.fill(left, this.cell(i, j, z), this.cell(i, j, z) + z2 - z, false);
                        }
                    }
                    out.add(new Box(this.cuts[0][x], this.cuts[1][y], this.cuts[2][z], this.cuts[0][x2], this.cuts[1][y2], this.cuts[2][z2]));
                }
            }
        }
        return out;
    }

    private boolean strip(boolean[] left, int x, int y, int z1, int z2) {
        for (int z = z1; z < z2; z++) {
            if (!left[this.cell(x, y, z)]) {
                return false;
            }
        }
        return true;
    }

    private boolean sheet(boolean[] left, int x1, int x2, int y, int z1, int z2) {
        for (int x = x1; x < x2; x++) {
            if (!this.strip(left, x, y, z1, z2)) {
                return false;
            }
        }
        return true;
    }

    public void forAllBoxes(Shapes.DoubleLineConsumer consumer) {
        for (Box box : this.boxes()) {
            consumer.consume(box.x1, box.y1, box.z1, box.x2, box.y2, box.z2);
        }
    }

    public List<AABB> toAabbs() {
        List<AABB> out = new ArrayList<>();
        this.forAllBoxes((x1, y1, z1, x2, y2, z2) -> out.add(new AABB(x1, y1, z1, x2, y2, z2)));
        return out;
    }

    /** 贴着那一面的截面，沿那个轴拉满一格。 */
    public VoxelShape getFaceShape(Direction direction) {
        if (this.empty || this == Shapes.block()) {
            return this;
        }
        int axis = direction.getAxis().ordinal();
        double at = direction.getAxisDirection() == Direction.AxisDirection.POSITIVE ? 1.0 - Shapes.EPSILON : Shapes.EPSILON;
        int slab = Shapes.slabAt(this.cuts[axis], at);
        int u = this.cuts[(axis + 1) % 3].length - 1;
        int v = this.cuts[(axis + 2) % 3].length - 1;
        double[][] cuts = this.cuts.clone();
        cuts[axis] = new double[] {0.0, 1.0};
        boolean[] cells = new boolean[u * v];
        VoxelShape layout = new Cells(cuts[0], cuts[1], cuts[2], cells);
        for (int i = 0; i < u; i++) {
            for (int j = 0; j < v; j++) {
                int cell = switch (axis) {
                    case 0 -> layout.cell(0, i, j);
                    case 1 -> layout.cell(j, 0, i);
                    default -> layout.cell(i, j, 0);
                };
                cells[cell] = this.slabCell(axis, slab, i, j);
            }
        }
        return new Cells(cuts[0], cuts[1], cuts[2], cells).optimize();
    }

    /** 盖住的区域拆成不重叠的盒子，每 6 个数一个：x1 y1 z1 x2 y2 z2。 */
    @Extra
    public float[] rmcBoxes() {
        List<Box> boxes = this.boxes();
        float[] out = new float[boxes.size() * 6];
        int at = 0;
        for (Box box : boxes) {
            out[at++] = (float) box.x1;
            out[at++] = (float) box.y1;
            out[at++] = (float) box.z1;
            out[at++] = (float) box.x2;
            out[at++] = (float) box.y2;
            out[at++] = (float) box.z2;
        }
        return out;
    }

    @Override
    public String toString() {
        return this.empty ? "EMPTY" : "VoxelShape[" + this.bounds() + "]";
    }
}
