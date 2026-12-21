package modelref;

import com.mojang.blaze3d.vertex.VertexConsumer;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.texture.TextureAtlas;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.resources.ResourceLocation;

/**
 * 把原版渲染器“画”出来的顶点全部截下来（不真的画）。
 * 每个顶点记：位置、颜色、贴图坐标（反查成 贴图名 + 贴图内像素）、覆盖层、光照、法线、渲染层。
 */
public final class Capture implements MultiBufferSource {
    public static final class V {
        public float x, y, z;
        public int r = 255, g = 255, b = 255, a = 255;
        public float u, v;
        public int ou, ov; // overlay
        public int lu, lv; // light（方块光、天空光 打包前的两半）
        public float nx, ny, nz;
        public String layer;
    }

    public final List<V> verts = new ArrayList<>();
    private final Map<RenderType, Rec> recs = new HashMap<>();

    @Override
    public VertexConsumer getBuffer(RenderType type) {
        return recs.computeIfAbsent(type, t -> new Rec(layerName(t)));
    }

    public void clear() {
        verts.clear();
    }

    static String layerName(RenderType t) {
        // CompositeRenderType.toString() = "RenderType[名字:状态…]"
        String s = t.toString();
        int i = s.indexOf('[');
        int j = s.indexOf(':', i + 1);
        return i >= 0 && j > i ? s.substring(i + 1, j) : s;
    }

    private final class Rec implements VertexConsumer {
        final String layer;
        V cur;

        Rec(String layer) {
            this.layer = layer;
        }

        @Override
        public VertexConsumer addVertex(float x, float y, float z) {
            cur = new V();
            cur.x = x;
            cur.y = y;
            cur.z = z;
            cur.layer = layer;
            verts.add(cur);
            return this;
        }

        @Override
        public VertexConsumer setColor(int r, int g, int b, int a) {
            cur.r = r;
            cur.g = g;
            cur.b = b;
            cur.a = a;
            return this;
        }

        @Override
        public VertexConsumer setUv(float u, float v) {
            cur.u = u;
            cur.v = v;
            return this;
        }

        @Override
        public VertexConsumer setUv1(int u, int v) {
            cur.ou = u;
            cur.ov = v;
            return this;
        }

        @Override
        public VertexConsumer setUv2(int u, int v) {
            cur.lu = u;
            cur.lv = v;
            return this;
        }

        @Override
        public VertexConsumer setNormal(float x, float y, float z) {
            cur.nx = x;
            cur.ny = y;
            cur.nz = z;
            return this;
        }
    }

    // ---------- 图集坐标 → 贴图名 + 像素 ----------

    private static List<TextureAtlasSprite> sprites;
    private static TextureAtlasSprite last;

    @SuppressWarnings("unchecked")
    static List<TextureAtlasSprite> sprites() {
        if (sprites != null) return sprites;
        TextureAtlas atlas = Minecraft.getInstance().getModelManager().getAtlas(TextureAtlas.LOCATION_BLOCKS);
        try {
            for (Field f : TextureAtlas.class.getDeclaredFields()) {
                if (Map.class.isAssignableFrom(f.getType())) {
                    f.setAccessible(true);
                    Map<ResourceLocation, TextureAtlasSprite> m = (Map<ResourceLocation, TextureAtlasSprite>) f.get(atlas);
                    if (!m.isEmpty() && m.values().iterator().next() instanceof TextureAtlasSprite) {
                        sprites = new ArrayList<>(m.values());
                        return sprites;
                    }
                }
            }
        } catch (ReflectiveOperationException e) {
            throw new RuntimeException(e);
        }
        throw new IllegalStateException("找不到方块图集的贴图表");
    }

    /** 找包含 (u,v) 的贴图；边上的点算进去。找不到返回 null（说明画到了图集里没有的地方）。 */
    static TextureAtlasSprite spriteAt(float u, float v) {
        final float e = 1e-6f;
        if (last != null && u >= last.getU0() - e && u <= last.getU1() + e && v >= last.getV0() - e && v <= last.getV1() + e) return last;
        for (TextureAtlasSprite s : sprites()) {
            if (u >= s.getU0() - e && u <= s.getU1() + e && v >= s.getV0() - e && v <= s.getV1() + e) {
                last = s;
                return s;
            }
        }
        return null;
    }

    public static String spriteName(TextureAtlasSprite s) {
        return s == null ? null : s.contents().name().toString();
    }

    /** 贴图内像素坐标（左上角 0,0；整张贴图的宽高按贴图自己的像素，动画贴图按一帧）。 */
    public static float[] pixel(TextureAtlasSprite s, float u, float v) {
        float w = s.contents().width();
        float h = s.contents().height();
        return new float[] {(u - s.getU0()) / (s.getU1() - s.getU0()) * w, (v - s.getV0()) / (s.getV1() - s.getV0()) * h};
    }

    /** 一个顶点写成 JSON 数组：[x,y,z, 贴图序号, px,py, r,g,b,a, 方块光,天空光, 覆盖u,覆盖v, nx,ny,nz, 层序号]。 */
    public static List<Object> vertexRow(V v, List<String> spriteTable, List<String> layerTable) {
        TextureAtlasSprite s = spriteAt(v.u, v.v);
        List<Object> row = new ArrayList<>(18);
        row.add(v.x);
        row.add(v.y);
        row.add(v.z);
        if (s == null) {
            row.add(-1);
            row.add(v.u);
            row.add(v.v);
        } else {
            String n = spriteName(s);
            int idx = spriteTable.indexOf(n);
            if (idx < 0) {
                idx = spriteTable.size();
                spriteTable.add(n);
            }
            float[] p = pixel(s, v.u, v.v);
            row.add(idx);
            row.add(p[0]);
            row.add(p[1]);
        }
        row.add(v.r);
        row.add(v.g);
        row.add(v.b);
        row.add(v.a);
        row.add(v.lu);
        row.add(v.lv);
        row.add(v.ou);
        row.add(v.ov);
        row.add(v.nx);
        row.add(v.ny);
        row.add(v.nz);
        int li = layerTable.indexOf(v.layer);
        if (li < 0) {
            li = layerTable.size();
            layerTable.add(v.layer);
        }
        row.add(li);
        return row;
    }
}
