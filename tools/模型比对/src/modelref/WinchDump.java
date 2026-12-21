package modelref;

import com.mojang.blaze3d.vertex.PoseStack;
import com.simibubi.create.AllBlocks;
import com.simibubi.create.content.kinetics.base.DirectionalAxisKineticBlock;
import com.simibubi.create.content.kinetics.base.DirectionalKineticBlock;
import com.simibubi.create.content.kinetics.base.IRotate;
import com.simibubi.create.content.kinetics.base.KineticBlockEntity;
import com.simibubi.create.content.kinetics.base.KineticBlockEntityRenderer;
import com.simibubi.create.content.kinetics.base.KineticBlockEntityVisual;
import dev.engine_room.flywheel.lib.model.baked.PartialModel;
import dev.simulated_team.simulated.content.blocks.rope.rope_winch.RopeWinchBlock;
import dev.simulated_team.simulated.content.blocks.rope.rope_winch.RopeWinchBlockEntity;
import dev.simulated_team.simulated.content.blocks.rope.strand.client.ClientRopePoint;
import dev.simulated_team.simulated.content.blocks.rope.strand.client.ClientRopeStrand;
import dev.simulated_team.simulated.index.SimBlocks;
import dev.simulated_team.simulated.index.SimPartialModels;
import dev.simulated_team.simulated.index.SimSpriteShifts;
import it.unimi.dsi.fastutil.objects.ObjectArrayList;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;
import java.util.UUID;
import net.createmod.catnip.animation.AnimationTickHolder;
import net.createmod.catnip.animation.LerpedFloat;
import net.createmod.catnip.render.CachedBuffers;
import net.createmod.catnip.render.SuperByteBuffer;
import net.minecraft.client.DeltaTracker;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.renderer.LevelRenderer;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.block.model.BakedQuad;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderer;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.client.resources.model.BakedModel;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.util.RandomSource;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemDisplayContext;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.RotatedPillarBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.neoforged.neoforge.client.model.data.ModelData;
import org.joml.Vector3d;

/**
 * 绳索绞盘（simulated:rope_winch）的原版取证。
 * 原版渲染器：RopeWinchRenderer.renderSafe → 转轴（随动力转）+ 绳卷（系着绳才画，贴图滚动）+ RopeStrandRenderer（绳子每段一根 + 节点结）。
 * 这里让原版代码自己画，截下顶点，再按零件切开、反推每个零件的变换和贴图偏移。
 */
final class WinchDump {
    private WinchDump() {}

    static final float[] RPMS = {0, 16, 64, -64, 256};
    /** (整刻, 刻内小数)：AnimationTickHolder 的 ticks 和 DeltaTracker 的 partialTick。 */
    static final float[][] TIMES = {{0, 0}, {7, 0.25f}, {40, 0.5f}, {1203, 0.75f}};
    static final int FULL_LIGHT = 0xF000F0;

    static Minecraft mc;
    static ClientLevel level;
    static final List<String> spriteTable = new ArrayList<>();
    static final List<String> layerTable = new ArrayList<>();

    static void run(Path out) throws Exception {
        mc = Minecraft.getInstance();
        level = mc.level;
        Path dir = out;
        Files.createDirectories(dir.resolve("frames"));

        // Create 的 SuperByteBuffer 把漫反射明暗烘进顶点颜色，用的是 RenderSystem 当前的两个光照方向
        // （开光影包时不烘）。世界里画方块实体前原版会调 Lighting.setupLevel()，这里照做并把方向记下来。
        com.mojang.blaze3d.platform.Lighting.setupLevel();
        BlockPos base = mc.player.blockPosition();
        // 三个位置：齿轮错位看 (x+y+z)%2（Java 的 % 对负数得负数），所以取一个偶、一个奇、一个负坐标。
        BlockPos p0 = new BlockPos(4, base.getY() + 3, 4);
        BlockPos p1 = p0.east();
        BlockPos pn = new BlockPos(-5, base.getY() + 3, -4);

        RopeWinchBlock block = SimBlocks.ROPE_WINCH.get();
        List<BlockState> states = new ArrayList<>(block.getStateDefinition().getPossibleStates());

        // ---- 零件原始顶点（模板） ----
        Map<String, Object> parts = Json.obj();
        BlockState ropeState = AllBlocks.ROPE.getDefaultState();
        parts.put("shaft", template(CachedBuffers.partial(SimPartialModels.ROPE_WINCH_SHAFT, states.get(0)), SimPartialModels.ROPE_WINCH_SHAFT));
        parts.put("rope_coil", template(CachedBuffers.partial(SimPartialModels.ROPE_WINCH_ROPE_COIL, states.get(0)), SimPartialModels.ROPE_WINCH_ROPE_COIL));
        parts.put("rope_segment", template(CachedBuffers.partialFacing(SimPartialModels.ROPE, ropeState, Direction.NORTH), SimPartialModels.ROPE));
        parts.put("rope_knot", template(CachedBuffers.partialFacing(SimPartialModels.ROPE_KNOT, ropeState, Direction.NORTH), SimPartialModels.ROPE_KNOT));

        // ---- 状态表：方块状态、转轴、碰撞、静态模型 ----
        List<Object> stateRows = Json.arr();
        for (BlockState s : states) stateRows.add(stateInfo(block, s, p0));

        // ---- 动画帧 ----
        List<Object> index = Json.arr();
        int n = 0;
        for (BlockState s : states) {
            List<Object> frames = Json.arr();
            for (float rpm : RPMS) {
                for (float[] t : TIMES) frames.add(frame(s, p0, rpm, (int) t[0], t[1], true, null, null));
            }
            // 没系绳：绳卷不画
            frames.add(frame(s, p0, 64, 7, 0.25f, false, null, null));
            // 另两个位置：看齿轮错位
            frames.add(frame(s, p1, 64, 40, 0.5f, true, null, null));
            frames.add(frame(s, pn, 64, 40, 0.5f, true, null, null));
            String name = stateKey(s);
            Map<String, Object> f = Json.obj();
            f.put("state", props(s));
            f.put("frames", frames);
            f.put("sprites", new ArrayList<>(spriteTable));
            f.put("layers", new ArrayList<>(layerTable));
            Files.writeString(dir.resolve("frames").resolve(name + ".json"), Json.write(f));
            index.add(name);
            n += frames.size();
        }

        // ---- 绳子（不同形状、带插值）----
        BlockState hang = block.defaultBlockState().setValue(DirectionalKineticBlock.FACING, Direction.DOWN)
            .setValue(DirectionalAxisKineticBlock.AXIS_ALONG_FIRST_COORDINATE, false);
        List<Object> ropeFrames = Json.arr();
        Vector3d c = new Vector3d(p0.getX() + 0.5, p0.getY() + 0.5, p0.getZ() + 0.5);
        ropeFrames.add(ropeFrame(hang, p0, "垂直往下（第一段 0.4 格）", line(c, new double[][] {{0, 0, 0}, {0, -0.4, 0}, {0, -1.4, 0}, {0, -2.4, 0}, {0, -3.4, 0}}), null, 0));
        ropeFrames.add(ropeFrame(hang, p0, "斜着下垂（悬链）", line(c, new double[][] {{0, 0, 0}, {0.7, -0.6, 0}, {1.6, -1.0, 0.1}, {2.6, -1.2, 0.2}, {3.6, -1.1, 0.3}, {4.6, -0.8, 0.4}, {5.5, -0.3, 0.5}}), null, 0));
        ropeFrames.add(ropeFrame(hang, p0, "往上走（触发 dot<-0.15 以外的分支）", line(c, new double[][] {{0, 0, 0}, {0.3, 0.9, 0}, {0.6, 1.85, 0.2}, {1.5, 2.2, 0.4}}), null, 0));
        ropeFrames.add(ropeFrame(hang, p0, "第一点重复（测去重 <1e-3）", line(c, new double[][] {{0, 0, 0}, {0, -0.0001, 0}, {0, -1, 0}, {0, -2, 0}}), null, 0));
        List<Vector3d> now = line(c, new double[][] {{0, 0, 0}, {0, -1, 0}, {0.5, -1.9, 0}, {1.2, -2.6, 0}});
        List<Vector3d> prev = line(c, new double[][] {{0, 0, 0}, {0, -1, 0}, {0, -2, 0}, {0, -3, 0}});
        ropeFrames.add(ropeFrame(hang, p0, "上一刻→这一刻插值（partial 0.5）", now, prev, 0.5f));
        Map<String, Object> rope = Json.obj();
        rope.put("frames", ropeFrames);
        rope.put("sprites", new ArrayList<>(spriteTable));
        rope.put("layers", new ArrayList<>(layerTable));
        Files.writeString(dir.resolve("rope.json"), Json.write(rope));

        // ---- 放置 ----
        Files.writeString(dir.resolve("placement.json"), Json.write(placement(block, p0)));

        // ---- 物品 ----
        Files.writeString(dir.resolve("item.json"), Json.write(item()));

        // ---- 速度换算 ----
        Files.writeString(dir.resolve("speed.json"), Json.write(speed(states.get(0), p0)));

        Map<String, Object> top = Json.obj();
        top.put("block", "simulated:rope_winch");
        top.put("source", "Create 6.0.10 + Simulated 1.3.2 (aeronautics-bundled 1.3.2)，原版客户端 NeoForge 21.1.266");
        top.put("frame_count", n + ropeFrames.size());
        top.put("rpms", RPMS);
        top.put("times", List.of(List.of(0, 0), List.of(7, 0.25), List.of(40, 0.5), List.of(1203, 0.75)));
        top.put("positions", List.of(xyz(p0), xyz(p1), xyz(pn)));
        top.put("light_passed_to_renderer", FULL_LIGHT);
        top.put("sprite_shift", Map.of(
            "from", SimSpriteShifts.ROPE_WINCH_COIL.getOriginal().contents().name().toString(),
            "to", SimSpriteShifts.ROPE_WINCH_COIL.getTarget().contents().name().toString()));
        top.put("config", config());
        top.put("diffuse", diffuseInfo());
        top.put("parts", parts);
        top.put("states", stateRows);
        top.put("frame_files", index);
        top.put("sprites", new ArrayList<>(spriteTable));
        top.put("layers", new ArrayList<>(layerTable));
        Files.writeString(dir.resolve("winch.json"), Json.write(top));
    }

    // ------------------------------------------------------------------ 帧

    @SuppressWarnings({"unchecked", "rawtypes"})
    static Map<String, Object> frame(BlockState s, BlockPos pos, float rpm, int ticks, float partial, boolean attached,
                                     List<Vector3d> rope, List<Vector3d> ropePrev) throws Exception {
        RopeWinchBlockEntity be = (RopeWinchBlockEntity) ((EntityBlock) s.getBlock()).newBlockEntity(pos, s);
        be.setLevel(level);
        be.setSpeed(rpm);
        float ms = be.getMovementSpeed();
        // 绳卷滚动量：客户端每刻 clientAngle += getMovementSpeed()，这里按“已经这样转了 ticks 刻”设好上一刻和这一刻
        LerpedFloat ca = clientAngle(be);
        ca.setValue(ms * ticks);
        ca.setValue(ms * (ticks + 1));
        if (rope != null) {
            ClientRopeStrand strand = new ClientRopeStrand(UUID.nameUUIDFromBytes("model_ref".getBytes()));
            ObjectArrayList<ClientRopePoint> pts = strand.getPoints();
            for (int i = 0; i < rope.size(); i++) {
                Vector3d p = rope.get(i);
                Vector3d q = ropePrev != null ? ropePrev.get(i) : p;
                pts.add(new ClientRopePoint(new Vector3d(p), new Vector3d(q), new ObjectArrayList<>()));
            }
            be.getRopeHolder().giveFakeClientStrand(strand);
        } else if (attached) {
            be.getRopeHolder().giveFakeClientStrand(UUID.nameUUIDFromBytes("model_ref".getBytes()));
        }
        setTime(ticks, partial);
        float renderTime = AnimationTickHolder.getRenderTime(level);
        var axis = KineticBlockEntityRenderer.getRotationAxisOf(be);
        float angle = KineticBlockEntityRenderer.getAngleForBe(be, pos, axis);

        Capture cap = new Capture();
        BlockEntityRenderer r = mc.getBlockEntityRenderDispatcher().getRenderer(be);
        r.render(be, partial, new PoseStack(), cap, FULL_LIGHT, OverlayTexture.NO_OVERLAY);

        Map<String, Object> f = Json.obj();
        f.put("pos", xyz(pos));
        f.put("rpm", rpm);
        f.put("ticks", ticks);
        f.put("partial", partial);
        f.put("render_time", renderTime);
        f.put("rotation_axis", axis.getName());
        f.put("rotation_offset_deg", KineticBlockEntityVisual.rotationOffset(s, axis, pos));
        f.put("angle_rad", angle);
        f.put("movement_speed", ms);
        f.put("client_angle", Map.of("prev", ms * ticks, "value", ms * (ticks + 1), "at_partial", ca.getValue(partial)));
        f.put("rope_attached", be.getRopeHolder().isAttached());
        f.put("owns_rope", be.getRopeHolder().ownsRope());
        f.put("parts", split(cap.verts, s, be.getRopeHolder().isAttached(), rope != null));
        List<Object> rows = Json.arr();
        for (Capture.V v : cap.verts) rows.add(Capture.vertexRow(v, spriteTable, layerTable));
        f.put("vertex_format", "x,y,z, 贴图序号(-1=不在图集里，后两项是原始uv), 像素x,像素y, r,g,b,a, 方块光,天空光, 覆盖u,覆盖v, nx,ny,nz, 层序号");
        f.put("vertices", rows);
        return f;
    }

    static Map<String, Object> ropeFrame(BlockState s, BlockPos pos, String what, List<Vector3d> pts, List<Vector3d> prev, float partial) throws Exception {
        Map<String, Object> f = frame(s, pos, 0, 0, partial, true, pts, prev);
        f.put("what", what);
        List<Object> p = Json.arr();
        for (Vector3d v : pts) p.add(List.of(v.x, v.y, v.z));
        f.put("rope_points", p);
        if (prev != null) {
            List<Object> q = Json.arr();
            for (Vector3d v : prev) q.add(List.of(v.x, v.y, v.z));
            f.put("rope_points_prev", q);
        }
        List<Object> light = Json.arr();
        for (Vector3d v : pts) light.add(LevelRenderer.getLightColor(level, BlockPos.containing(v.x, v.y, v.z)));
        f.put("world_light_at_points", light);
        return f;
    }

    // ------------------------------------------------------------------ 按零件切开

    static final Map<String, List<Capture.V>> templates = new java.util.HashMap<>();

    static List<Object> split(List<Capture.V> verts, BlockState s, boolean attached, boolean rope) {
        List<Object> out = Json.arr();
        int at = 0;
        at = part(out, "shaft", verts, at);
        if (attached) at = part(out, "rope_coil", verts, at);
        else out.add(Map.of("name", "rope_coil", "visible", false));
        if (rope) {
            // RopeStrandRenderer：第 1 段只有绳身，之后每段 先结 再绳身
            int seg = 0;
            while (at < verts.size()) {
                if (seg > 0) at = part(out, "rope_knot", verts, at);
                at = part(out, "rope_segment", verts, at);
                seg++;
            }
        }
        if (at != verts.size()) {
            out.add(Map.of("name", "UNEXPLAINED", "start", at, "count", verts.size() - at));
        }
        return out;
    }

    static int part(List<Object> out, String name, List<Capture.V> verts, int at) {
        List<Capture.V> tpl = templates.get(name);
        int n = tpl.size();
        Map<String, Object> p = Json.obj();
        p.put("name", name);
        p.put("visible", true);
        p.put("start", at);
        p.put("count", n);
        if (at + n > verts.size()) {
            p.put("error", "顶点不够：期望 " + n + "，剩 " + (verts.size() - at));
            out.add(p);
            return verts.size();
        }
        List<Capture.V> drawn = verts.subList(at, at + n);
        Affine a = Affine.fit(tpl, drawn);
        p.put("matrix_3x4_row_major", a.m);
        p.put("fit_max_error", a.maxError);
        p.put("fit_ok", a.ok);
        // 贴图：原始 → 画出来
        TreeSet<String> from = new TreeSet<>(), to = new TreeSet<>();
        TreeSet<Double> du = new TreeSet<>(), dv = new TreeSet<>();
        for (int i = 0; i < n; i++) {
            Capture.V t = tpl.get(i), d = drawn.get(i);
            TextureAtlasSprite st = Capture.spriteAt(t.u, t.v), sd = Capture.spriteAt(d.u, d.v);
            from.add(String.valueOf(Capture.spriteName(st)));
            to.add(String.valueOf(Capture.spriteName(sd)));
            if (st != null && sd != null) {
                float[] pt = Capture.pixel(st, t.u, t.v), pd = Capture.pixel(sd, d.u, d.v);
                du.add(Math.round((pd[0] - pt[0]) * 1e4) / 1e4);
                dv.add(Math.round((pd[1] - pt[1]) * 1e4) / 1e4);
            }
        }
        p.put("sprite_from", new ArrayList<>(from));
        p.put("sprite_to", new ArrayList<>(to));
        p.put("uv_shift_px_u", new ArrayList<>(du));
        p.put("uv_shift_px_v", new ArrayList<>(dv));
        Capture.V v0 = drawn.get(0);
        p.put("light", List.of(v0.lu, v0.lv));
        p.put("color", List.of(v0.r, v0.g, v0.b, v0.a));
        p.put("layer", v0.layer);
        out.add(p);
        return at + n;
    }

    static Map<String, Object> template(SuperByteBuffer sbb, PartialModel pm) {
        Capture cap = new Capture();
        sbb.renderInto(new PoseStack(), cap.getBuffer(RenderType.solid()));
        String key = pm == SimPartialModels.ROPE_WINCH_SHAFT ? "shaft" : pm == SimPartialModels.ROPE_WINCH_ROPE_COIL ? "rope_coil"
            : pm == SimPartialModels.ROPE ? "rope_segment" : "rope_knot";
        templates.put(key, new ArrayList<>(cap.verts));
        Map<String, Object> m = Json.obj();
        m.put("model", pm.modelLocation().toString());
        m.put("vertex_count", cap.verts.size());
        List<Object> rows = Json.arr();
        for (Capture.V v : cap.verts) rows.add(Capture.vertexRow(v, spriteTable, layerTable));
        m.put("vertices", rows);
        return m;
    }

    // ------------------------------------------------------------------ 状态 / 放置 / 物品 / 速度

    static Map<String, Object> stateInfo(RopeWinchBlock block, BlockState s, BlockPos pos) {
        Map<String, Object> m = Json.obj();
        m.put("key", stateKey(s));
        m.put("props", props(s));
        IRotate rot = (IRotate) block;
        m.put("rotation_axis", rot.getRotationAxis(s).getName());
        List<Object> shafts = Json.arr();
        for (Direction d : Direction.values()) if (rot.hasShaftTowards(level, pos, s, d)) shafts.add(d.getName());
        m.put("shaft_faces", shafts);
        m.put("shape", boxes(s.getShape(level, pos)));
        m.put("collision", boxes(s.getCollisionShape(level, pos)));
        m.put("physics_collider", boxes(block.getSubLevelCollisionShape(level, s)));
        // 静态模型（区块网格里画的那部分）
        BakedModel model = mc.getBlockRenderer().getBlockModel(s);
        RandomSource rand = RandomSource.create(42);
        List<Object> layers = Json.arr();
        for (RenderType rt : model.getRenderTypes(s, rand, ModelData.EMPTY)) layers.add(Capture.layerName(rt));
        m.put("chunk_layers", layers);
        List<Object> quads = Json.arr();
        List<Direction> sides = new ArrayList<>();
        sides.add(null);
        sides.addAll(List.of(Direction.values()));
        for (Direction side : sides) {
            rand.setSeed(42);
            for (BakedQuad q : model.getQuads(s, side, rand, ModelData.EMPTY, null)) {
                Map<String, Object> qm = Json.obj();
                qm.put("cull", side == null ? null : side.getName());
                qm.put("face", q.getDirection().getName());
                qm.put("shade", q.isShade());
                qm.put("tint", q.getTintIndex());
                qm.put("sprite", q.getSprite().contents().name().toString());
                int[] d = q.getVertices();
                int stride = d.length / 4;
                List<Object> vs = Json.arr();
                for (int i = 0; i < 4; i++) {
                    int o = i * stride;
                    float x = Float.intBitsToFloat(d[o]), y = Float.intBitsToFloat(d[o + 1]), z = Float.intBitsToFloat(d[o + 2]);
                    float u = Float.intBitsToFloat(d[o + 4]), v = Float.intBitsToFloat(d[o + 5]);
                    float[] px = Capture.pixel(q.getSprite(), u, v);
                    vs.add(List.of(x, y, z, px[0], px[1]));
                }
                qm.put("vertices_xyz_px", vs);
                quads.add(qm);
            }
        }
        m.put("static_quads", quads);
        return m;
    }

    static Map<String, Object> placement(RopeWinchBlock block, BlockPos pos) {
        Player pl = mc.player;
        float yaw0 = pl.getYRot(), pitch0 = pl.getXRot();
        boolean sneak0 = pl.isShiftKeyDown();
        ItemStack stack = new ItemStack(block.asItem());
        // 邻居情形：没邻居；上下各放一根竖轴；四边各放一根指向绞盘的横轴；四边各放一根不指向的横轴
        List<Object[]> neighbours = new ArrayList<>();
        neighbours.add(new Object[] {"none", null, null});
        neighbours.add(new Object[] {"shaft_up_axis_y", Direction.UP, Direction.Axis.Y});
        neighbours.add(new Object[] {"shaft_down_axis_y", Direction.DOWN, Direction.Axis.Y});
        for (Direction d : Direction.Plane.HORIZONTAL) {
            neighbours.add(new Object[] {"shaft_" + d.getName() + "_axis_" + d.getAxis().getName(), d, d.getAxis()});
            Direction.Axis other = d.getAxis() == Direction.Axis.X ? Direction.Axis.Z : Direction.Axis.X;
            neighbours.add(new Object[] {"shaft_" + d.getName() + "_axis_" + other.getName(), d, other});
        }
        List<Object> rows = Json.arr();
        for (Object[] nb : neighbours) {
            BlockPos np = nb[1] == null ? null : pos.relative((Direction) nb[1]);
            if (np != null) level.setBlock(np, AllBlocks.SHAFT.getDefaultState().setValue(RotatedPillarBlock.AXIS, (Direction.Axis) nb[2]), 0);
            for (Direction face : Direction.values()) {
                for (float yaw : new float[] {0, 90, 180, 270}) {
                    for (float pitch : new float[] {0, 60, -60}) {
                        for (boolean sneak : new boolean[] {false, true}) {
                            pl.setYRot(yaw);
                            pl.setXRot(pitch);
                            pl.setShiftKeyDown(sneak);
                            BlockHitResult hit = new BlockHitResult(Vec3.atCenterOf(pos), face, pos, false);
                            BlockPlaceContext ctx = new BlockPlaceContext(pl, InteractionHand.MAIN_HAND, stack, hit);
                            BlockState got = block.getStateForPlacement(ctx);
                            Map<String, Object> r = Json.obj();
                            r.put("neighbour", nb[0]);
                            r.put("clicked_face", face.getName());
                            r.put("yaw", yaw);
                            r.put("pitch", pitch);
                            r.put("sneak", sneak);
                            r.put("player_horizontal_facing", ctx.getHorizontalDirection().getName());
                            r.put("result", got == null ? null : props(got));
                            rows.add(r);
                        }
                    }
                }
            }
            if (np != null) level.setBlock(np, Blocks.AIR.defaultBlockState(), 0);
        }
        pl.setYRot(yaw0);
        pl.setXRot(pitch0);
        pl.setShiftKeyDown(sneak0);
        Map<String, Object> m = Json.obj();
        m.put("note", "BlockPlaceContext 点在 pos 本身（空气，可替换），clicked_face 即点中的面。yaw: 0=南 90=西 180=北 270=东（原版约定）。");
        m.put("rows", rows);
        return m;
    }

    static Map<String, Object> item() {
        ItemStack stack = new ItemStack(SimBlocks.ROPE_WINCH.get().asItem());
        Map<String, Object> m = Json.obj();
        for (ItemDisplayContext ctx : ItemDisplayContext.values()) {
            Capture cap = new Capture();
            mc.getItemRenderer().renderStatic(stack, ctx, FULL_LIGHT, OverlayTexture.NO_OVERLAY, new PoseStack(), cap, level, 0);
            List<Object> rows = Json.arr();
            for (Capture.V v : cap.verts) rows.add(Capture.vertexRow(v, spriteTable, layerTable));
            m.put(ctx.getSerializedName(), rows);
        }
        m.put("sprites", new ArrayList<>(spriteTable));
        m.put("layers", new ArrayList<>(layerTable));
        return m;
    }

    static Map<String, Object> speed(BlockState s, BlockPos pos) {
        RopeWinchBlockEntity be = (RopeWinchBlockEntity) ((EntityBlock) s.getBlock()).newBlockEntity(pos, s);
        be.setLevel(level);
        List<Object> rows = Json.arr();
        for (float rpm = -256; rpm <= 256; rpm += 8) {
            be.setSpeed(rpm);
            rows.add(List.of(rpm, be.getMovementSpeed(), KineticBlockEntity.convertToLinear(rpm), KineticBlockEntity.convertToAngular(rpm)));
        }
        for (float rpm : new float[] {1, 3, 250.9f, 251, 251.5f, 300, -300}) {
            be.setSpeed(rpm);
            rows.add(List.of(rpm, be.getMovementSpeed(), KineticBlockEntity.convertToLinear(rpm), KineticBlockEntity.convertToAngular(rpm)));
        }
        Map<String, Object> m = Json.obj();
        m.put("columns", List.of("rpm", "getMovementSpeed(格/刻)", "convertToLinear", "convertToAngular(度/刻)"));
        m.put("rows", rows);
        return m;
    }

    static Map<String, Object> diffuseInfo() {
        Map<String, Object> m = Json.obj();
        try {
            Field f = com.mojang.blaze3d.systems.RenderSystem.class.getDeclaredField("shaderLightDirections");
            f.setAccessible(true);
            org.joml.Vector3f[] d = (org.joml.Vector3f[]) f.get(null);
            m.put("light_dir0", List.of(d[0].x, d[0].y, d[0].z));
            m.put("light_dir1", List.of(d[1].x, d[1].y, d[1].z));
        } catch (Throwable t) {
            m.put("error", t.toString());
        }
        m.put("formula", "颜色 *= min(1, (max(0, dir0·n) + max(0, dir1·n)) * 0.6 + 0.4)，n 是变换后的法线；不 shade 的面用 n=(0,1,0)；开光影包时不乘（ShadeSeparatingSuperByteBuffer）");
        m.put("setup", "Lighting.setupLevel()");
        return m;
    }

    static Map<String, Object> config() {
        Map<String, Object> m = Json.obj();
        try {
            Object server = Class.forName("dev.simulated_team.simulated.service.SimConfigService").getField("INSTANCE").get(null);
            Object cfg = server.getClass().getMethod("server").invoke(server);
            Object blocks = cfg.getClass().getField("blocks").get(cfg);
            for (String f : new String[] {"maxRopeRange", "maxRopeStretchAllowed", "maxRopeZiplineAngle"}) {
                Object v = blocks.getClass().getField(f).get(blocks);
                m.put(f, v.getClass().getMethod("get").invoke(v));
            }
        } catch (Throwable t) {
            m.put("error", t.toString());
        }
        return m;
    }

    // ------------------------------------------------------------------ 小工具

    static void setTime(int ticks, float partial) throws Exception {
        Field f = AnimationTickHolder.class.getDeclaredField("ticks");
        f.setAccessible(true);
        f.setInt(null, ticks);
        DeltaTracker dt = mc.getTimer();
        for (String name : new String[] {"deltaTickResidual", "pausedDeltaTickResidual"}) {
            Field g = DeltaTracker.Timer.class.getDeclaredField(name);
            g.setAccessible(true);
            g.setFloat(dt, partial);
        }
    }

    static LerpedFloat clientAngle(RopeWinchBlockEntity be) throws Exception {
        Field f = RopeWinchBlockEntity.class.getDeclaredField("clientAngle");
        f.setAccessible(true);
        return (LerpedFloat) f.get(be);
    }

    static List<Vector3d> line(Vector3d c, double[][] offs) {
        List<Vector3d> l = new ArrayList<>();
        for (double[] o : offs) l.add(new Vector3d(c.x + o[0], c.y + o[1], c.z + o[2]));
        return l;
    }

    static Map<String, Object> props(BlockState s) {
        Map<String, Object> m = Json.obj();
        m.put("facing", s.getValue(DirectionalKineticBlock.FACING).getName());
        m.put("axis_along_first", s.getValue(DirectionalAxisKineticBlock.AXIS_ALONG_FIRST_COORDINATE));
        return m;
    }

    static String stateKey(BlockState s) {
        return s.getValue(DirectionalKineticBlock.FACING).getName() + "_" + (s.getValue(DirectionalAxisKineticBlock.AXIS_ALONG_FIRST_COORDINATE) ? "along" : "across");
    }

    static List<Object> boxes(VoxelShape shape) {
        List<Object> l = Json.arr();
        for (AABB b : shape.toAabbs()) l.add(List.of(b.minX * 16, b.minY * 16, b.minZ * 16, b.maxX * 16, b.maxY * 16, b.maxZ * 16));
        return l;
    }

    static List<Object> xyz(BlockPos p) {
        return List.of(p.getX(), p.getY(), p.getZ());
    }
}
