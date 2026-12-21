package modelref;

import com.mojang.blaze3d.vertex.PoseStack;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemDisplayContext;
import net.minecraft.world.item.ItemStack;
import net.neoforged.neoforge.client.extensions.common.IClientItemExtensions;
import net.neoforged.neoforge.client.model.data.ModelData;

/**
 * C4 实体 / C5 物品渲染器取证。切零件用 BerDump 的那套（这一帧缓存里的零件 + 零件模型库 + 这个物品自己的原始模型）。
 * 实体：直接 create 出来，放在玩家旁边，调注册的渲染器（朝向 0 / 90 度，两个时刻）。结构实体（contraption 系 4 种）要先组装结构，这里只记“不画什么”，见 计划.md。
 * 物品：9 个 CustomRenderedItemModel 物品，6 种摆放场合 × 2 个时刻，从 renderByItem 起截（原版 ItemRenderer 已经套好显示变换之后的那一段）。
 */
final class EntityItemDump {
    private EntityItemDump() {}

    static final String NS = System.getProperty("modelref.ns", "create");
    static final float[][] TIMES = {{0, 0}, {13, 0.5f}};
    static final int LIGHT = 0xF000F0;

    static void entities(Path out) throws Exception {
        Minecraft mc = Minecraft.getInstance();
        BerDump.mc = mc;
        BerDump.level = mc.level;
        BerDump.compartmentNames = BerDump.compartmentNames();
        BerDump.spriteTable = new ArrayList<>();
        com.mojang.blaze3d.platform.Lighting.setupLevel();
        Files.createDirectories(out);
        Map<String, Object> all = new TreeMap<>();
        Map<String, Object> templates = new TreeMap<>();
        for (EntityType<?> t : BuiltInRegistries.ENTITY_TYPE) {
            ResourceLocation id = BuiltInRegistries.ENTITY_TYPE.getKey(t);
            if (!id.getNamespace().equals(NS)) continue;
            List<Object> frames = Json.arr();
            Map<String, Object> o = Json.obj();
            try {
                Entity e = t.create(mc.level);
                if (e == null) throw new IllegalStateException("create 返回 null");
                e.setPos(mc.player.getX() + 2, mc.player.getY(), mc.player.getZ() + 2);
                EntityRenderer<Entity> r = (EntityRenderer<Entity>) mc.getEntityRenderDispatcher().getRenderer(e);
                o.put("renderer", r.getClass().getName());
                o.put("entity_class", e.getClass().getName());
                for (float yaw : new float[] {0, 90}) {
                    for (float[] tm : TIMES) {
                        e.setYRot(yaw);
                        e.yRotO = yaw;
                        BerDump.setTime((int) tm[0], tm[1]);
                        net.createmod.catnip.render.SuperByteBufferCache.getInstance().invalidate();
                        Capture cap = new Capture();
                        Map<String, Object> f = Json.obj();
                        f.put("yaw", yaw);
                        f.put("ticks", (int) tm[0]);
                        f.put("partial", tm[1]);
                        try {
                            r.render(e, yaw, tm[1], new PoseStack(), cap, LIGHT);
                            f.put("vertex_count", cap.verts.size());
                            f.put("parts", BerDump.split(cap.verts, BerDump.templatesNow(templates)));
                        } catch (Throwable x) {
                            f.put("error", x.toString());
                        }
                        frames.add(f);
                    }
                }
            } catch (Throwable x) {
                o.put("error", x.toString());
            }
            o.put("size", List.of(t.getWidth(), t.getHeight()));
            o.put("frames", frames);
            all.put(id.toString(), o);
        }
        Map<String, Object> top = Json.obj();
        top.put("entities", all);
        top.put("templates", templates);
        top.put("sprites", BerDump.spriteTable);
        Files.writeString(out.resolve("entities.json"), Json.write(top));
    }

    static final ItemDisplayContext[] CONTEXTS = {ItemDisplayContext.GUI, ItemDisplayContext.FIRST_PERSON_RIGHT_HAND, ItemDisplayContext.THIRD_PERSON_RIGHT_HAND,
        ItemDisplayContext.GROUND, ItemDisplayContext.FIXED, ItemDisplayContext.HEAD};

    static void items(Path out) throws Exception {
        Minecraft mc = Minecraft.getInstance();
        BerDump.mc = mc;
        BerDump.level = mc.level;
        BerDump.compartmentNames = BerDump.compartmentNames();
        BerDump.spriteTable = new ArrayList<>();
        com.mojang.blaze3d.platform.Lighting.setupLevel();
        Files.createDirectories(out);
        Map<String, Object> all = new TreeMap<>();
        Map<String, Object> templates = new TreeMap<>();
        for (Item it : BuiltInRegistries.ITEM) {
            ResourceLocation id = BuiltInRegistries.ITEM.getKey(it);
            if (!id.getNamespace().equals(NS)) continue;
            ItemStack st = new ItemStack(it);
            var r = IClientItemExtensions.of(st).getCustomRenderer();
            if (r == null || r.getClass().getName().startsWith("net.minecraft.")) continue;
            Map<String, Object> o = Json.obj();
            o.put("renderer", r.getClass().getName());
            // 这个物品自己的原始模型（CustomRenderedItemModel.getOriginalModel）也当模板
            Map<String, List<Capture.V>> own = new HashMap<>();
            var bm = mc.getItemRenderer().getModel(st, null, null, 0);
            if (bm instanceof com.simibubi.create.foundation.item.render.CustomRenderedItemModel crm) own.put("item_original " + id, baked(crm.getOriginalModel()));
            List<Object> frames = Json.arr();
            for (ItemDisplayContext ctx : CONTEXTS) {
                for (float[] tm : TIMES) {
                    BerDump.setTime((int) tm[0], tm[1]);
                    net.createmod.catnip.render.SuperByteBufferCache.getInstance().invalidate();
                    Capture cap = new Capture();
                    Map<String, Object> f = Json.obj();
                    f.put("context", ctx.getSerializedName());
                    f.put("ticks", (int) tm[0]);
                    f.put("partial", tm[1]);
                    try {
                        r.renderByItem(st, ctx, new PoseStack(), cap, LIGHT, OverlayTexture.NO_OVERLAY);
                        Map<String, List<Capture.V>> tpl = BerDump.templatesNow(templates);
                        tpl.putAll(own);
                        f.put("vertex_count", cap.verts.size());
                        f.put("parts", BerDump.split(cap.verts, tpl));
                    } catch (Throwable x) {
                        f.put("error", x.toString());
                    }
                    frames.add(f);
                }
            }
            o.put("frames", frames);
            all.put(id.toString(), o);
        }
        Map<String, Object> top = Json.obj();
        top.put("note", "从 renderByItem 起截：原版 ItemRenderer 先套物品模型 display 里这个场合的变换、再 translate(-0.5,-0.5,-0.5)，然后调 renderByItem；CustomRenderedItemModelRenderer 又 translate(0.5,0.5,0.5)。矩阵是相对这一点的。");
        top.put("items", all);
        top.put("templates", templates);
        top.put("sprites", BerDump.spriteTable);
        Files.writeString(out.resolve("items.json"), Json.write(top));
    }

    /** 烘焙模型的面，照 PartialItemModelRenderer.renderBakedItemModel 的顺序（6 个方向各 setSeed(42)，最后 null）。 */
    static List<Capture.V> baked(net.minecraft.client.resources.model.BakedModel m) {
        Capture cap = new Capture();
        var vc = cap.getBuffer(RenderType.solid());
        RandomSource rnd = RandomSource.create();
        PoseStack ps = new PoseStack();
        List<Direction> sides = new ArrayList<>(List.of(Direction.values()));
        sides.add(null);
        for (Direction d : sides) {
            rnd.setSeed(42L);
            for (var q : m.getQuads(null, d, rnd, ModelData.EMPTY, null)) vc.putBulkData(ps.last(), q, 1, 1, 1, 1, LIGHT, OverlayTexture.NO_OVERLAY);
        }
        return cap.verts;
    }
}
