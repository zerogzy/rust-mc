package net.minecraft.core;

import io.netty.buffer.ByteBuf;
import java.util.Iterator;
import java.util.NoSuchElementException;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.world.level.block.Rotation;

public class BlockPos extends Vec3i {
    public static final StreamCodec<ByteBuf, BlockPos> STREAM_CODEC =
            StreamCodec.of(FriendlyByteBuf::writeBlockPos, input -> FriendlyByteBuf.readBlockPos(input));
    public static final BlockPos ZERO = new BlockPos(0, 0, 0);

    /** x、z 各 26 位，y 12 位；从高到低是 x、z、y。 */
    public long asLong() {
        return asLong(this.getX(), this.getY(), this.getZ());
    }

    public static long asLong(int x, int y, int z) {
        return (x & 0x3FFFFFFL) << 38 | (z & 0x3FFFFFFL) << 12 | y & 0xFFFL;
    }

    public static BlockPos of(long blockNode) {
        return new BlockPos(getX(blockNode), getY(blockNode), getZ(blockNode));
    }

    public static int getX(long blockNode) {
        return (int) (blockNode >> 38);
    }

    public static int getY(long blockNode) {
        return (int) (blockNode << 52 >> 52);
    }

    public static int getZ(long blockNode) {
        return (int) (blockNode << 26 >> 38);
    }

    public BlockPos(int x, int y, int z) {
        super(x, y, z);
    }

    public static BlockPos containing(double x, double y, double z) {
        return new BlockPos((int) Math.floor(x), (int) Math.floor(y), (int) Math.floor(z));
    }

    public BlockPos immutable() {
        return this;
    }

    public MutableBlockPos mutable() {
        return new MutableBlockPos(this.getX(), this.getY(), this.getZ());
    }

    public BlockPos atY(int y) {
        return new BlockPos(this.getX(), y, this.getZ());
    }

    @Override
    public BlockPos offset(int x, int y, int z) {
        return x == 0 && y == 0 && z == 0 ? this : new BlockPos(this.getX() + x, this.getY() + y, this.getZ() + z);
    }

    @Override
    public BlockPos offset(Vec3i vec) {
        return this.offset(vec.getX(), vec.getY(), vec.getZ());
    }

    @Override
    public BlockPos subtract(Vec3i vec) {
        return this.offset(-vec.getX(), -vec.getY(), -vec.getZ());
    }

    @Override
    public BlockPos multiply(int scale) {
        return new BlockPos(this.getX() * scale, this.getY() * scale, this.getZ() * scale);
    }

    @Override
    public BlockPos above() {
        return this.above(1);
    }

    @Override
    public BlockPos above(int steps) {
        return this.relative(Direction.UP, steps);
    }

    @Override
    public BlockPos below() {
        return this.below(1);
    }

    @Override
    public BlockPos below(int steps) {
        return this.relative(Direction.DOWN, steps);
    }

    @Override
    public BlockPos north() {
        return this.north(1);
    }

    @Override
    public BlockPos north(int steps) {
        return this.relative(Direction.NORTH, steps);
    }

    @Override
    public BlockPos south() {
        return this.south(1);
    }

    @Override
    public BlockPos south(int steps) {
        return this.relative(Direction.SOUTH, steps);
    }

    @Override
    public BlockPos west() {
        return this.west(1);
    }

    @Override
    public BlockPos west(int steps) {
        return this.relative(Direction.WEST, steps);
    }

    @Override
    public BlockPos east() {
        return this.east(1);
    }

    @Override
    public BlockPos east(int steps) {
        return this.relative(Direction.EAST, steps);
    }

    @Override
    public BlockPos relative(Direction direction) {
        return this.relative(direction, 1);
    }

    @Override
    public BlockPos relative(Direction direction, int steps) {
        return this.offset(direction.getStepX() * steps, direction.getStepY() * steps, direction.getStepZ() * steps);
    }

    public BlockPos rotate(Rotation rotation) {
        return switch (rotation) {
            case NONE -> this;
            case CLOCKWISE_90 -> new BlockPos(-this.getZ(), this.getY(), this.getX());
            case CLOCKWISE_180 -> new BlockPos(-this.getX(), this.getY(), -this.getZ());
            case COUNTERCLOCKWISE_90 -> new BlockPos(this.getZ(), this.getY(), -this.getX());
        };
    }

    /** 两个角之间的全部方块，x 变得最快，然后 y，最后 z。照原版，每一步返回的是同一个可变对象。 */
    public static Iterable<BlockPos> betweenClosed(BlockPos a, BlockPos b) {
        return betweenClosed(
                Math.min(a.getX(), b.getX()), Math.min(a.getY(), b.getY()), Math.min(a.getZ(), b.getZ()),
                Math.max(a.getX(), b.getX()), Math.max(a.getY(), b.getY()), Math.max(a.getZ(), b.getZ()));
    }

    public static Iterable<BlockPos> betweenClosed(int minX, int minY, int minZ, int maxX, int maxY, int maxZ) {
        int width = maxX - minX + 1;
        int height = maxY - minY + 1;
        int end = width * height * (maxZ - minZ + 1);
        return () -> new Iterator<>() {
            private final MutableBlockPos cursor = new MutableBlockPos();
            private int index;

            @Override
            public boolean hasNext() {
                return this.index < end;
            }

            @Override
            public BlockPos next() {
                if (this.index >= end) {
                    throw new NoSuchElementException();
                }
                int x = this.index % width;
                int slice = this.index / width;
                this.index++;
                return this.cursor.set(minX + x, minY + slice % height, minZ + slice / height);
            }
        };
    }

    public static class MutableBlockPos extends BlockPos {
        public MutableBlockPos() {
            this(0, 0, 0);
        }

        public MutableBlockPos(int x, int y, int z) {
            super(x, y, z);
        }

        @Override
        public BlockPos immutable() {
            return new BlockPos(this.getX(), this.getY(), this.getZ());
        }

        // 可变的位置算出来的新位置不能是它自己
        @Override
        public BlockPos offset(int x, int y, int z) {
            return super.offset(x, y, z).immutable();
        }

        @Override
        public BlockPos rotate(Rotation rotation) {
            return super.rotate(rotation).immutable();
        }

        public MutableBlockPos set(int x, int y, int z) {
            this.assign(x, y, z);
            return this;
        }

        public MutableBlockPos set(Vec3i vec) {
            return this.set(vec.getX(), vec.getY(), vec.getZ());
        }

        public MutableBlockPos setWithOffset(Vec3i pos, Direction direction) {
            return this.set(pos.getX() + direction.getStepX(), pos.getY() + direction.getStepY(), pos.getZ() + direction.getStepZ());
        }

        public MutableBlockPos setWithOffset(Vec3i pos, int x, int y, int z) {
            return this.set(pos.getX() + x, pos.getY() + y, pos.getZ() + z);
        }

        public MutableBlockPos move(Direction direction) {
            return this.move(direction, 1);
        }

        public MutableBlockPos move(Direction direction, int steps) {
            return this.move(direction.getStepX() * steps, direction.getStepY() * steps, direction.getStepZ() * steps);
        }

        public MutableBlockPos move(int x, int y, int z) {
            return this.set(this.getX() + x, this.getY() + y, this.getZ() + z);
        }

        public MutableBlockPos setX(int x) {
            return this.set(x, this.getY(), this.getZ());
        }

        public MutableBlockPos setY(int y) {
            return this.set(this.getX(), y, this.getZ());
        }

        public MutableBlockPos setZ(int z) {
            return this.set(this.getX(), this.getY(), z);
        }
    }
}
