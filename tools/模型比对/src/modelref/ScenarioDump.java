package modelref;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.mojang.blaze3d.vertex.PoseStack;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.concurrent.TimeUnit;
import net.createmod.catnip.animation.AnimationTickHolder;
import net.createmod.catnip.render.SuperByteBufferCache;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderer;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.commands.CommandSource;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec2;
import net.minecraft.world.phys.Vec3;

/**
 * C7 场景录制：在原版世界里用命令把机器摆好、让它真的转起来，逐刻截渲染器输出（按零件切开）+ 方块实体数据。
 * 场景文件：-Dmodelref.scenarios=<json>（导出原版.py 传 tools\模型比对\场景\<名字>.json），-Dmodelref.only=场景1,场景2。
 * 场景格式：
 *   {"name": "...", "note": "...", "setup": ["setblock ~0 ~0 ~0 create:creative_motor[facing=up]{...}", ...],
 *    "at": {"40": ["命令", ...]}, "ticks": 100, "every": 1, "watch": [[0,1,0], ...], "entities": false}
 * 命令在服务端执行，~ 相对场景原点（玩家旁边的地面）。每个场景开始前先清空原点周围 ±12 格。
 * 每刻：先等服务端这一刻跑完、客户端收到同步，再截（partialTick 设成 0）。
 */
final class ScenarioDump {
    private ScenarioDump() {}

    static List<JsonObject> scenarios;
    static int cur = -1, t;
    static BlockPos origin;
    static Map<String, Object> rec;
    static List<Object> frames;
    static Map<String, String> lastNbt;
    static List<String> messages;
    static Map<String, Object> templates;
    static final Set<String> ONLY = System.getProperty("modelref.only", "").isEmpty() ? Set.of() : Set.of(System.getProperty("modelref.only").split(","));

    /** 每个客户端刻调一次；全部场景录完返回 true。 */
    static boolean tick(Path out) throws Exception {
        Minecraft mc = Minecraft.getInstance();
        if (scenarios == null) {
            Files.createDirectories(out);
            JsonObject root = JsonParser.parseString(Files.readString(Path.of(System.getProperty("modelref.scenarios")), StandardCharsets.UTF_8)).getAsJsonObject();
            scenarios = new ArrayList<>();
            for (JsonElement e : root.getAsJsonArray("scenarios")) {
                JsonObject o = e.getAsJsonObject();
                if (ONLY.isEmpty() || ONLY.contains(o.get("name").getAsString())) scenarios.add(o);
            }
            origin = mc.player.blockPosition().offset(8, 0, 0);
            BerDump.mc = mc;
            BerDump.level = mc.level;
            BerDump.compartmentNames = BerDump.compartmentNames();
            com.mojang.blaze3d.platform.Lighting.setupLevel();
            next();
        }
        if (cur >= scenarios.size()) return true;
        JsonObject sc = scenarios.get(cur);
        int ticks = sc.get("ticks").getAsInt(), every = sc.has("every") ? sc.get("every").getAsInt() : 1;
        if (t == 0) {
            run("fill ~-12 ~ ~-12 ~12 ~12 ~12 air");
            run("kill @e[type=!player,distance=..20]");
            for (JsonElement c : sc.getAsJsonArray("setup")) run(c.getAsString());
        }
        if (sc.has("at") && sc.getAsJsonObject("at").has(String.valueOf(t)))
            for (JsonElement c : sc.getAsJsonObject("at").getAsJsonArray(String.valueOf(t))) run(c.getAsString());
        // 等 2 刻让客户端收到方块和方块实体数据
        if (t >= 2 && (t - 2) % every == 0) frames.add(capture(mc, sc, t - 2));
        t++;
        if (t > ticks + 2) {
            rec.put("frames", frames);
            rec.put("templates", templates);
            rec.put("sprites", BerDump.spriteTable);
            rec.put("command_messages", messages);
            Files.writeString(out.resolve(sc.get("name").getAsString() + ".json"), Json.write(rec));
            next();
        }
        return cur >= scenarios.size();
    }

    static void next() {
        cur++;
        t = 0;
        if (cur >= scenarios.size()) return;
        JsonObject sc = scenarios.get(cur);
        rec = Json.obj();
        rec.put("name", sc.get("name").getAsString());
        if (sc.has("note")) rec.put("note", sc.get("note").getAsString());
        List<Object> setup = Json.arr();
        for (JsonElement c : sc.getAsJsonArray("setup")) setup.add(c.getAsString());
        rec.put("setup", setup);
        if (sc.has("at")) rec.put("at", sc.getAsJsonObject("at").toString());
        rec.put("origin_note", "watch 的坐标相对场景原点；矩阵在方块自己的坐标系里（渲染器收到的 PoseStack 是单位阵，原点在方块的最小角）");
        frames = Json.arr();
        lastNbt = new HashMap<>();
        messages = new ArrayList<>();
        templates = new TreeMap<>();
        BerDump.spriteTable = new ArrayList<>();
    }

    /** 在服务端线程执行命令，等它跑完；失败信息记下来。 */
    static void run(String cmd) throws Exception {
        MinecraftServer server = Minecraft.getInstance().getSingleplayerServer();
        String c = cmd.startsWith("/") ? cmd.substring(1) : cmd;
        server.submit(() -> {
            ServerLevel lvl = server.overworld();
            CommandSource src = new CommandSource() {
                public void sendSystemMessage(Component m) { messages.add(c + " → " + m.getString()); }
                public boolean acceptsSuccess() { return false; }
                public boolean acceptsFailure() { return true; }
                public boolean shouldInformAdmins() { return false; }
            };
            CommandSourceStack st = new CommandSourceStack(src, Vec3.atLowerCornerOf(origin), Vec2.ZERO, lvl, 4, "modelref", Component.literal("modelref"), server, null);
            server.getCommands().performPrefixedCommand(st, c);
        }).get(10, TimeUnit.SECONDS);
    }

    static Map<String, Object> capture(Minecraft mc, JsonObject sc, int frame) throws Exception {
        Map<String, Object> f = Json.obj();
        f.put("t", frame);
        f.put("anim_ticks", AnimationTickHolder.getTicks());
        BerDump.setTime(AnimationTickHolder.getTicks(), 0);
        Map<String, Object> w = Json.obj();
        for (JsonElement e : sc.getAsJsonArray("watch")) {
            JsonArray a = e.getAsJsonArray();
            BlockPos p = origin.offset(a.get(0).getAsInt(), a.get(1).getAsInt(), a.get(2).getAsInt());
            String key = a.get(0).getAsInt() + "," + a.get(1).getAsInt() + "," + a.get(2).getAsInt();
            Map<String, Object> o = Json.obj();
            var state = mc.level.getBlockState(p);
            o.put("block", BuiltInRegistries.BLOCK.getKey(state.getBlock()).toString());
            o.put("state", BerDump.stateKey(state));
            BlockEntity be = mc.level.getBlockEntity(p);
            if (be != null) {
                BlockEntityRenderer<BlockEntity> r = mc.getBlockEntityRenderDispatcher().getRenderer(be);
                if (r != null) {
                    try {
                        SuperByteBufferCache.getInstance().invalidate();
                        Capture cap = new Capture();
                        r.render(be, 0, new PoseStack(), cap, 0xF000F0, OverlayTexture.NO_OVERLAY);
                        o.put("vertex_count", cap.verts.size());
                        o.put("parts", BerDump.split(cap.verts, BerDump.templatesNow(templates)));
                    } catch (Throwable x) {
                        o.put("render_error", x.toString());
                    }
                }
                // 方块实体数据：客户端（同步来的）和服务端（全部）；和上一帧一样就不重复写
                String cn = be.saveWithoutMetadata(mc.level.registryAccess()).toString();
                if (!cn.equals(lastNbt.get("c" + key))) { o.put("nbt_client", cn); lastNbt.put("c" + key, cn); }
                MinecraftServer server = mc.getSingleplayerServer();
                String sn = server.submit(() -> {
                    BlockEntity sb = server.overworld().getBlockEntity(p);
                    return sb == null ? "" : sb.saveWithoutMetadata(server.registryAccess()).toString();
                }).get(10, TimeUnit.SECONDS);
                if (!sn.equals(lastNbt.get("s" + key))) { o.put("nbt_server", sn); lastNbt.put("s" + key, sn); }
            }
            w.put(key, o);
        }
        f.put("watch", w);
        if (sc.has("entities") && sc.get("entities").getAsBoolean()) {
            List<Object> ents = Json.arr();
            for (Entity en : mc.level.getEntities((Entity) null, new AABB(origin).inflate(12), x -> !(x instanceof net.minecraft.world.entity.player.Player))) {
                Map<String, Object> o = Json.obj();
                o.put("type", BuiltInRegistries.ENTITY_TYPE.getKey(en.getType()).toString());
                o.put("pos_rel", List.of(en.getX() - origin.getX(), en.getY() - origin.getY(), en.getZ() - origin.getZ()));
                o.put("yaw", en.getYRot());
                try {
                    EntityRenderer<Entity> r = (EntityRenderer<Entity>) mc.getEntityRenderDispatcher().getRenderer(en);
                    SuperByteBufferCache.getInstance().invalidate();
                    Capture cap = new Capture();
                    r.render(en, en.getYRot(), 0, new PoseStack(), cap, 0xF000F0);
                    o.put("renderer", r.getClass().getName());
                    o.put("vertex_count", cap.verts.size());
                    o.put("parts", BerDump.split(cap.verts, BerDump.templatesNow(templates)));
                } catch (Throwable x) {
                    o.put("render_error", x.toString());
                }
                ents.add(o);
            }
            f.put("entities", ents);
        }
        return f;
    }
}
