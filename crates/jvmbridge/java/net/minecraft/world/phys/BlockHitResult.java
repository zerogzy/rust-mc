package net.minecraft.world.phys;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;

public class BlockHitResult extends HitResult {
    private final Direction direction;
    private final BlockPos blockPos;
    private final boolean miss;
    private final boolean inside;

    public BlockHitResult(Vec3 location, Direction direction, BlockPos pos, boolean inside) {
        this(false, location, direction, pos, inside);
    }

    private BlockHitResult(boolean miss, Vec3 location, Direction direction, BlockPos pos, boolean inside) {
        super(location);
        this.miss = miss;
        this.direction = direction;
        this.blockPos = pos;
        this.inside = inside;
    }

    public static BlockHitResult miss(Vec3 location, Direction direction, BlockPos pos) {
        return new BlockHitResult(true, location, direction, pos, false);
    }

    public BlockHitResult withDirection(Direction direction) {
        return new BlockHitResult(this.miss, this.location, direction, this.blockPos, this.inside);
    }

    public BlockHitResult withPosition(BlockPos pos) {
        return new BlockHitResult(this.miss, this.location, this.direction, pos, this.inside);
    }

    public BlockPos getBlockPos() {
        return this.blockPos;
    }

    public Direction getDirection() {
        return this.direction;
    }

    @Override
    public HitResult.Type getType() {
        return this.miss ? HitResult.Type.MISS : HitResult.Type.BLOCK;
    }

    public boolean isInside() {
        return this.inside;
    }
}
