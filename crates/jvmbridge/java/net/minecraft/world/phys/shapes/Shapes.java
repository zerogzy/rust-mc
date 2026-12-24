package net.minecraft.world.phys.shapes;

import java.util.Arrays;
import java.util.EnumMap;
import java.util.Map;
import net.minecraft.core.Direction;
import net.minecraft.world.phys.AABB;
import net.rmc.Extra;

public final class Shapes {
    /** 差别小于它的两条切割线算同一条；边长小于它的盒子算空。 */
    public static final double EPSILON = 1.0E-7;

    private static final VoxelShape EMPTY =
            new VoxelShape.Cells(new double[] {0.0},new double[] {0.0}, new double[] {0.0}, new boolean[0]);
    private static final VoxelShape BLOCK =
            new VoxelShape.Cells(new double[] {0.0, 1.0}, new double[] {0.0, 1.0}, new double[] {0.0, 1.0}, new boolean[] {true});

    private Shapes() {}

    public static VoxelShape empty() {
        return EMPTY;
    }

    public static VoxelShape block() {
        return BLOCK;
    }

    public static VoxelShape box(double minX, double minY, double minZ, double maxX, double maxY, double maxZ) {
        if (minX > maxX || minY > maxY || minZ > maxZ) {
            throw new IllegalArgumentException("The min values need to be smaller or equals to the max values");
        }
        return create(minX, minY, minZ, maxX, maxY, maxZ);
    }

    public static VoxelShape create(AABB aabb) {
        return create(aabb.minX, aabb.minY, aabb.minZ, aabb.maxX, aabb.maxY, aabb.maxZ);
    }

    public static VoxelShape create(double minX, double minY, double minZ, double maxX, double maxY, double maxZ) {
        if (maxX - minX < EPSILON || maxY - minY < EPSILON || maxZ - minZ < EPSILON) {
            return EMPTY;
        }
        if (near(minX, 0.0) && near(minY, 0.0) && near(minZ, 0.0) && near(maxX, 1.0) && near(maxY, 1.0) && near(maxZ, 1.0)) {
            return BLOCK;
        }
        return new VoxelShape.Cells(new double[] {minX, maxX}, new double[] {minY, maxY}, new double[] {minZ, maxZ}, new boolean[] {true});
    }

    private static boolean near(double a, double b) {
        return Math.abs(a - b) < EPSILON;
    }

    public static VoxelShape or(VoxelShape first, VoxelShape second) {
        return join(first, second, BooleanOp.OR);
    }

    public static VoxelShape or(VoxelShape first, VoxelShape... tail) {
        VoxelShape out = first;
        for (VoxelShape shape : tail) {
            out = or(out, shape);
        }
        return out;
    }

    public static VoxelShape join(VoxelShape first, VoxelShape second, BooleanOp op) {
        return joinUnoptimized(first, second, op).optimize();
    }

    public static VoxelShape joinUnoptimized(VoxelShape first, VoxelShape second, BooleanOp op) {
        if (op.apply(false, false)) {
            throw new IllegalArgumentException();
        }
        if (first == second) {
            return op.apply(true, true) ? first : EMPTY;
        }
        if (first.isEmpty()) {
            return op.apply(false, true) ? second : EMPTY;
        }
        if (second.isEmpty()) {
            return op.apply(true, false) ? first : EMPTY;
        }
        double[] xs = merged(first.cuts[0], second.cuts[0]);
        double[] ys = merged(first.cuts[1], second.cuts[1]);
        double[] zs = merged(first.cuts[2], second.cuts[2]);
        int[][] a = {slabs(first.cuts[0], xs), slabs(first.cuts[1], ys), slabs(first.cuts[2], zs)};
        int[][] b = {slabs(second.cuts[0], xs), slabs(second.cuts[1], ys), slabs(second.cuts[2], zs)};
        boolean[] cells = new boolean[(xs.length - 1) * (ys.length - 1) * (zs.length - 1)];
        int at = 0;
        for (int x = 0; x < xs.length - 1; x++) {
            for (int y = 0; y < ys.length - 1; y++) {
                for (int z = 0; z < zs.length - 1; z++) {
                    cells[at++] = op.apply(first.isFull(a[0][x], a[1][y], a[2][z]), second.isFull(b[0][x], b[1][y], b[2][z]));
                }
            }
        }
        return new VoxelShape.Cells(xs, ys, zs, cells);
    }

    public static boolean joinIsNotEmpty(VoxelShape first, VoxelShape second, BooleanOp op) {
        return !joinUnoptimized(first, second, op).isEmpty();
    }

    /** 两组切割线并在一起，挨得太近的只留前一条。 */
    private static double[] merged(double[] a, double[] b) {
        double[] out = new double[a.length + b.length];
        int count = 0;
        int i = 0;
        int j = 0;
        while (i < a.length || j < b.length) {
            double next = j >= b.length || i < a.length && a[i] < b[j] + EPSILON ? a[i++] : b[j++];
            if (count == 0 || next > out[count - 1] + EPSILON) {
                out[count++] = next;
            }
        }
        return Arrays.copyOf(out, count);
    }

    /** 新的每一格落在原来的第几格，在外面的是 -1 或格数。 */
    private static int[] slabs(double[] cuts, double[] merged) {
        int[] out = new int[merged.length - 1];
        for (int i = 0; i < out.length; i++) {
            out[i] = slabAt(cuts, merged[i] + (merged[i + 1] - merged[i]) * 0.5);
        }
        return out;
    }

    static int slabAt(double[] cuts, double at) {
        int slab = -1;
        while (slab + 1 < cuts.length && cuts[slab + 1] <= at) {
            slab++;
        }
        return slab;
    }

    /** 给朝北的形状，得到四个朝向的。 */
    public static Map<Direction, VoxelShape> rotateHorizontal(VoxelShape north) {
        Map<Direction, VoxelShape> out = new EnumMap<>(Direction.class);
        VoxelShape shape = north;
        Direction direction = Direction.NORTH;
        do {
            out.put(direction, shape);
            shape = rmcClockwise(shape);
            direction = direction.getClockWise();
        } while (direction != Direction.NORTH);
        return out;
    }

    public static Map<Direction.Axis, VoxelShape> rotateHorizontalAxis(VoxelShape zAxis) {
        Map<Direction.Axis, VoxelShape> out = new EnumMap<>(Direction.Axis.class);
        out.put(Direction.Axis.Z, zAxis);
        out.put(Direction.Axis.X, rmcClockwise(zAxis));
        return out;
    }

    /** 从上往下看绕方块中心顺时针转 90 度（北边的转到东边）。 */
    @Extra
    public static VoxelShape rmcClockwise(VoxelShape shape) {
        VoxelShape[] out = {EMPTY};
        shape.forAllBoxes((x1, y1, z1, x2, y2, z2) ->
                out[0] = joinUnoptimized(out[0], create(1.0 - z2, y1, x1, 1.0 - z1, y2, x2), BooleanOp.OR));
        return out[0].optimize();
    }

    public interface DoubleLineConsumer {
        void consume(double x1, double y1, double z1, double x2, double y2, double z2);
    }
}
