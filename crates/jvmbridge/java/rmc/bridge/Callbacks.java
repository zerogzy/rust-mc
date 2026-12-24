package rmc.bridge;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

/** Rust 调 Java 的入口（design.md D9），参数只有编号和数字。只在方块重写了对应的方法时才会被调。 */
final class Callbacks {
    private Callbacks() {}

    private static final ServerLevel LEVEL = ServerLevel.INSTANCE;

    /** 现在的玩家，朝向设成这次的。 */
    private static Player player(float yaw, float pitch) {
        Player p = Player.rmcCurrent();
        p.setYRot(yaw);
        p.setXRot(pitch);
        return p;
    }

    /** 0 PASS，1 SUCCESS，2 CONSUME，3 FAIL，4 TRY_WITH_EMPTY_HAND。 */
    private static int code(InteractionResult r) {
        if (r == InteractionResult.SUCCESS || r == InteractionResult.SUCCESS_SERVER) {
            return 1;
        }
        if (r == InteractionResult.CONSUME) {
            return 2;
        }
        if (r == InteractionResult.FAIL) {
            return 3;
        }
        if (r == InteractionResult.TRY_WITH_EMPTY_HAND) {
            return 4;
        }
        return r.consumesAction() ? 1 : 0;
    }

    private static BlockHitResult hit(int x, int y, int z, int face, double px, double py, double pz, boolean inside) {
        return new BlockHitResult(new Vec3(px, py, pz), Direction.from3DDataValue(face), new BlockPos(x, y, z), inside);
    }

    static int use(int state, int x, int y, int z, boolean withItem, int hand, int face, double px, double py, double pz,
            boolean inside, float yaw, float pitch) {
        Player player = player(yaw, pitch);
        BlockState s = Ids.state(state);
        BlockHitResult hit = hit(x, y, z, face, px, py, pz, inside);
        if (!withItem) {
            return code(s.useWithoutItem(LEVEL, player, hit));
        }
        InteractionHand h = hand == 0 ? InteractionHand.MAIN_HAND : InteractionHand.OFF_HAND;
        return code(s.useItemOn(player.getItemInHand(h), LEVEL, player, h, hit));
    }

    /** x y z 是要放进去的格子，cx cy cz 是点到的格子。放不了是 -1。 */
    static int placement(int block, int x, int y, int z, int cx, int cy, int cz, int face, double px, double py, double pz,
            boolean inside, boolean replaceClicked, float yaw, float pitch, boolean sneaking) {
        BlockPlaceContext c = new BlockPlaceContext(
                hit(cx, cy, cz, face, px, py, pz, inside), new BlockPos(x, y, z), replaceClicked, yaw, pitch, sneaking,
                new ItemStack(Ids.block(block).asItem()));
        BlockState s = Ids.block(block).getStateForPlacement(c);
        return s == null ? -1 : Ids.id(s);
    }

    static void placedBy(int state, int x, int y, int z, float yaw, float pitch) {
        BlockState s = Ids.state(state);
        s.getBlock().setPlacedBy(LEVEL, new BlockPos(x, y, z), s, player(yaw, pitch), new ItemStack(s.getBlock().asItem()));
    }

    static int updateShape(int state, int x, int y, int z, int dir, int neighbor) {
        BlockPos pos = new BlockPos(x, y, z);
        Direction d = Direction.from3DDataValue(dir);
        return Ids.id(Ids.state(state).updateShape(LEVEL, LEVEL, pos, d, pos.relative(d), Ids.state(neighbor), LEVEL.getRandom()));
    }

    static void neighborChanged(int state, int x, int y, int z, int from) {
        Ids.state(state).handleNeighborChanged(LEVEL, new BlockPos(x, y, z), Ids.state(from).getBlock(), null, false);
    }

    static void onPlace(int state, int x, int y, int z, int old) {
        Ids.state(state).onPlace(LEVEL, new BlockPos(x, y, z), Ids.state(old), false);
    }

    static void afterRemoval(int state, int x, int y, int z) {
        Ids.state(state).affectNeighborsAfterRemoval(LEVEL, new BlockPos(x, y, z), false);
    }

    static void tick(int state, int x, int y, int z, boolean random) {
        BlockState s = Ids.state(state);
        BlockPos pos = new BlockPos(x, y, z);
        if (random) {
            s.randomTick(LEVEL, pos, LEVEL.getRandom());
        } else {
            s.tick(LEVEL, pos, LEVEL.getRandom());
        }
    }
}
