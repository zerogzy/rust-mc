package modelref;

import com.simibubi.create.AllBlocks;
import com.simibubi.create.content.equipment.wrench.IWrenchable;
import com.simibubi.create.content.kinetics.base.IRotate;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.Mirror;
import net.minecraft.world.level.block.RotatedPillarBlock;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

/**
 * C6 交互取证：
 * - placement.json：每个方块（有物品的）的 getStateForPlacement 表。
 *   情形：没邻居；动力方块另加 6 个方向各一根轴（轴沿那个方向）；方块状态里有连接属性（north/south/…）的另加 6 个方向各一个同种方块。
 *   每种情形 = 点中的面（水平面再分上 1/4、中、下 1/4 三个点）× 朝向 4 × 俯仰 3 × 潜行 2 = 336 格，每格存结果表里的序号（-1 = 放不了）。
 *   顺序：face(down,up,north,south,west,east) → 点（竖面只有中，水平面 上/中/下）→ yaw(0,90,180,270) → pitch(0,60,-60) → sneak(false,true)。
 * - wrench.json：IWrenchable.getRotatedBlockState（扳手右键点各面后的状态），每个状态 × 6 面。
 * - transform.json：BlockState.rotate(CLOCKWISE_90) 和 mirror(FRONT_BACK / LEFT_RIGHT)（结构旋转、蓝图镜像用）。
 */
final class PlaceDump {
    private PlaceDump() {}

    static final String NS = System.getProperty("modelref.ns", "create");
    static final float[] YAWS = {0, 90, 180, 270};
    static final float[] PITCHES = {0, 60, -60};

    static void run(Path out) throws Exception {
        Minecraft mc = Minecraft.getInstance();
        ClientLevel level = mc.level;
        Player pl = mc.player;
        Files.createDirectories(out);
        BlockPos pos = pl.blockPosition().offset(3, 3, 3);
        float yaw0 = pl.getYRot(), pitch0 = pl.getXRot();
        Map<String, Object> place = new TreeMap<>(), wrench = new TreeMap<>(), transform = new TreeMap<>();
        for (Block b : BuiltInRegistries.BLOCK) {
            ResourceLocation id = BuiltInRegistries.BLOCK.getKey(b);
            if (!id.getNamespace().equals(NS)) continue;
            List<BlockState> states = b.getStateDefinition().getPossibleStates();
            // ---- 扳手、旋转、镜像 ----
            if (b instanceof IWrenchable w) {
                List<Object> rows = Json.arr();
                for (BlockState s : states) {
                    List<Object> r = Json.arr();
                    for (Direction d : Direction.values()) {
                        BlockState t;
                        try { t = w.getRotatedBlockState(s, d); } catch (Throwable e) { t = null; }
                        r.add(t == null ? -1 : states.indexOf(t));
                    }
                    rows.add(r);
                }
                Map<String, Object> o = Json.obj();
                o.put("class", b.getClass().getName());
                o.put("by_face_down_up_north_south_west_east", rows);
                wrench.put(id.toString(), o);
            }
            List<Object> tr = Json.arr();
            boolean anyChange = false;
            for (BlockState s : states) {
                int r90 = states.indexOf(s.rotate(Rotation.CLOCKWISE_90)), fb = states.indexOf(s.mirror(Mirror.FRONT_BACK)), lr = states.indexOf(s.mirror(Mirror.LEFT_RIGHT));
                int me = states.indexOf(s);
                anyChange |= r90 != me || fb != me || lr != me;
                tr.add(List.of(r90, fb, lr));
            }
            if (anyChange) transform.put(id.toString(), Map.of("rotate_cw90__mirror_front_back__mirror_left_right", tr));
            // ---- 放置 ----
            if (!(b.asItem() instanceof BlockItem bi) || bi.getBlock() != b) continue;
            ItemStack stack = new ItemStack(b.asItem());
            List<Object[]> setups = new ArrayList<>();
            setups.add(new Object[] {"none", null, null});
            if (b instanceof IRotate)
                for (Direction d : Direction.values()) setups.add(new Object[] {"shaft_" + d.getName(), d, AllBlocks.SHAFT.getDefaultState().setValue(RotatedPillarBlock.AXIS, d.getAxis())});
            boolean conn = b.getStateDefinition().getProperties().stream().anyMatch(p -> List.of("north", "south", "east", "west", "up", "down").contains(p.getName()));
            if (conn) for (Direction d : Direction.values()) setups.add(new Object[] {"same_" + d.getName(), d, b.defaultBlockState()});
            List<String> results = new ArrayList<>();
            Map<String, Object> table = Json.obj();
            String err = null;
            for (Object[] su : setups) {
                BlockPos np = su[1] == null ? null : pos.relative((Direction) su[1]);
                if (np != null) level.setBlock(np, (BlockState) su[2], 0);
                List<Object> cells = Json.arr();
                for (Direction face : Direction.values()) {
                    double[] hy = face.getAxis().isVertical() ? new double[] {0} : new double[] {0.25, 0, -0.25};
                    for (double dy : hy) {
                        // 点中的是 pos 背后那块（pos.relative(face.opposite)）的 face 面：命中点在两格交界面上
                        Vec3 hitv = Vec3.atCenterOf(pos).add(-0.5 * face.getStepX(), -0.5 * face.getStepY() + dy, -0.5 * face.getStepZ());
                        BlockPos clicked = pos.relative(face.getOpposite());
                        for (float yaw : YAWS) for (float pitch : PITCHES) for (boolean sneak : new boolean[] {false, true}) {
                            pl.setYRot(yaw);
                            pl.setXRot(pitch);
                            pl.setShiftKeyDown(sneak);
                            int idx;
                            try {
                                BlockPlaceContext ctx = new BlockPlaceContext(pl, InteractionHand.MAIN_HAND, stack, new BlockHitResult(hitv, face, clicked, false));
                                BlockState got = b.getStateForPlacement(ctx);
                                if (got == null) idx = -1;
                                else {
                                    String k = BerDump.stateKey(got);
                                    idx = results.indexOf(k);
                                    if (idx < 0) { idx = results.size(); results.add(k); }
                                }
                            } catch (Throwable e) {
                                idx = -2;
                                err = e.toString();
                            }
                            cells.add(idx);
                        }
                    }
                }
                table.put((String) su[0], cells);
                if (np != null) level.setBlock(np, Blocks.AIR.defaultBlockState(), 0);
            }
            Map<String, Object> o = Json.obj();
            o.put("results", results);
            o.put("setups", table);
            if (err != null) o.put("error", err);
            place.put(id.toString(), o);
        }
        pl.setYRot(yaw0);
        pl.setXRot(pitch0);
        pl.setShiftKeyDown(false);
        Map<String, Object> m = Json.obj();
        m.put("note", "格子顺序：face(down,up,north,south,west,east) → 点（竖直的面只有中；水平的面 上1/4、中、下1/4）→ yaw(0,90,180,270；0=朝南) → pitch(0,60,-60；正=低头) → sneak(false,true)。"
            + " 值 = results 的序号；-1 放不了（getStateForPlacement 返回 null）；-2 出错（见 error）。点中的是 pos 背后那格的 face 面，命中点在交界面上。");
        m.put("blocks", place);
        Files.writeString(out.resolve("placement.json"), Json.write(m));
        Map<String, Object> wm = Json.obj();
        wm.put("note", "每个状态（按 getPossibleStates 的顺序）× 扳手点中的面 → 新状态的序号；-1 = 返回 null。状态顺序同 facts.json 里这个方块的 states。");
        wm.put("blocks", wrench);
        Files.writeString(out.resolve("wrench.json"), Json.write(wm));
        Map<String, Object> tm = Json.obj();
        tm.put("note", "每个状态 → [顺时针转 90° 后, FRONT_BACK 镜像后, LEFT_RIGHT 镜像后] 的序号。都不变的方块不列。");
        tm.put("blocks", transform);
        Files.writeString(out.resolve("transform.json"), Json.write(tm));
    }
}
