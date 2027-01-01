// 导出互相引用、成环的标签在原版里最后各有什么（`TagLoader.load` 加 `TagLoader.build`）。用法见 标签.sh
//   tag_order.jsonl：每行一组，{"tags": {<标签>: <标签文件的 values>}, "built": {<标签>: [<成员>]}}，没加载的标签不在 built 里
// 标签写成真的数据包文件再读，名字的先后、哈希表的次序都是原版自己的。引用自己的不出：原版 `DependencySorter.isCyclic` 遇到它会无限递归。
import com.google.gson.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.server.packs.*;
import net.minecraft.server.packs.repository.PackSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;

public class TagDump {
    static final String[] SPACES = {"minecraft", "a", "zz"};
    static final String[] WORDS = {"a", "a-b", "a/b", "a.b", "load", "tick", "x_1", "very/long/name"};

    public static void main(String[] a) throws Exception {
        Gson gson = new GsonBuilder().disableHtmlEscaping().create();
        Random r = new Random(26_3);
        StringBuilder out = new StringBuilder();
        // 12 和 13、24 和 25、48 和 49：哈希表扩容的前后
        for (int size : new int[] {2, 2, 2, 2, 3, 3, 3, 5, 8, 12, 13, 24, 25, 48, 49, 100}) {
            for (int k = 0; k < 3; k++) {
                List<String> ids = names(r, size);
                Map<String, JsonArray> tags = new TreeMap<>();
                for (String id : ids) tags.put(id, values(r, id, ids));
                out.append(gson.toJson(run(Path.of(a[1]).resolve(size + "-" + k + "-" + out.length()), tags))).append('\n');
            }
        }
        // 同一个桶里的两个，名字只差一截「-」开头的：先后按文件名排，`.json` 的点比「-」大，和按标签名排相反
        int pairs = 0;
        for (char c = 'a'; c <= 'z'; c++) {
            for (char d = 'a'; d <= 'z' && pairs < 4; d++) {
                String one = "minecraft:" + c, two = one + "-" + d;
                if (bucket(one) != bucket(two)) continue;
                Map<String, JsonArray> tags = new TreeMap<>();
                tags.put(one, values(two, one));
                tags.put(two, values(one, two));
                out.append(gson.toJson(run(Path.of(a[1]).resolve("pair-" + pairs++), tags))).append('\n');
            }
        }
        if (pairs != 4) throw new IllegalStateException("只找到 " + pairs + " 对");
        Files.write(Path.of(a[0]), out.toString().getBytes(StandardCharsets.UTF_8));
    }

    // 只有两个标签时在 `HashMap` 的哪个桶里（16 个桶）
    static int bucket(String id) {
        int h = Identifier.parse(id).hashCode();
        return (h ^ h >>> 16) & 15;
    }

    // 自己的一个成员，再引用另一个，不必需
    static JsonArray values(String other, String id) {
        JsonArray list = new JsonArray();
        list.add("e:" + id.replace(':', '/'));
        JsonObject e = new JsonObject();
        e.addProperty("id", "#" + other);
        e.addProperty("required", false);
        list.add(e);
        return list;
    }

    static List<String> names(Random r, int size) {
        Set<String> ids = new LinkedHashSet<>();
        while (ids.size() < size) {
            String word = WORDS[r.nextInt(WORDS.length)];
            ids.add(SPACES[r.nextInt(SPACES.length)] + ":" + (r.nextInt(3) == 0 ? word : word + r.nextInt(size * 2)));
        }
        return new ArrayList<>(ids);
    }

    // 自己的一个成员，再引用一到三个别的标签，多数是不必需的（必需的成了环两个都不加载，看不出先后）
    static JsonArray values(Random r, String id, List<String> ids) {
        JsonArray list = new JsonArray();
        list.add("e:" + id.replace(':', '/'));
        for (int n = 1 + r.nextInt(3); n > 0; n--) {
            String other = ids.get(r.nextInt(ids.size()));
            if (other.equals(id)) continue;
            JsonObject e = new JsonObject();
            e.addProperty("id", "#" + other);
            e.addProperty("required", r.nextInt(5) == 0);
            list.add(e);
        }
        return list;
    }

    static JsonObject run(Path root, Map<String, JsonArray> tags) throws Exception {
        JsonObject files = new JsonObject(), made = new JsonObject();
        for (var e : tags.entrySet()) {
            Identifier id = Identifier.parse(e.getKey());
            Path p = root.resolve("data/" + id.getNamespace() + "/tags/function/" + id.getPath() + ".json");
            Files.createDirectories(p.getParent());
            JsonObject file = new JsonObject();
            file.add("values", e.getValue());
            Files.writeString(p, file.toString());
            files.add(e.getKey(), e.getValue());
        }
        PackLocationInfo info = new PackLocationInfo("t", Component.literal("t"), PackSource.DEFAULT, Optional.empty());
        try (var packs = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(new PathPackResources(info, root)))) {
            TagLoader<String> loader = new TagLoader<>((id, required) -> Optional.of(id.toString()), "tags/function");
            var loaded = loader.load(packs);
            if (loaded.size() != tags.size()) throw new IllegalStateException("读到 " + loaded.size() + " 个标签，写了 " + tags.size());
            for (var e : new TreeMap<>(loader.build(loaded)).entrySet()) {
                JsonArray list = new JsonArray();
                e.getValue().forEach(list::add);
                made.add(e.getKey().toString(), list);
            }
        }
        JsonObject o = new JsonObject();
        o.add("tags", files);
        o.add("built", made);
        return o;
    }
}
