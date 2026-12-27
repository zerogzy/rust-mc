package net.minecraft.world.phys;

import io.netty.buffer.ByteBuf;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.network.codec.StreamCodec;

public class BlockHitResult extends HitResult {
    /** 最后一个是撞没撞到世界边界，桥里总是没有。 */
    public static final StreamCodec<ByteBuf, BlockHitResult> STREAM_CODEC = StreamCodec.of((output, hit) -> {
        BlockPos pos = hit.getBlockPos();
        BlockPos.STREAM_CODEC.encode(output, pos);
        Direction.STREAM_CODEC.encode(output, hit.getDirection());
        Vec3 at = hit.getLocation();
        output.writeFloat((float) (at.x - pos.getX()));
        output.writeFloat((float) (at.y - pos.getY()));
        output.writeFloat((float) (at.z - pos.getZ()));
        output.writeBoolean(hit.isInside());
        output.writeBoolean(false);
    }, input -> {
        BlockPos pos = BlockPos.STREAM_CODEC.decode(input);
        Direction face = Direction.STREAM_CODEC.decode(input);
        Vec3 at = new Vec3((double) pos.getX() + input.readFloat(), (double) pos.getY() + input.readFloat(), (double) pos.getZ() + input.readFloat());
        boolean inside = input.readBoolean();
        input.readBoolean();
        return new BlockHitResult(at, face, pos, inside);
    });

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
