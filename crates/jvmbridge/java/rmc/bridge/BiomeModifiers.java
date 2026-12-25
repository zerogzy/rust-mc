package rmc.bridge;

import com.mojang.serialization.DataResult;
import com.mojang.serialization.MapCodec;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Predicate;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.util.random.Weighted;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.MobSpawnSettings;
import net.neoforged.neoforge.common.world.BiomeModifier;
import net.neoforged.neoforge.common.world.ModifiableBiomeInfo;
import net.rmc.Json;
import net.rmc.Todo;

/**
 * NeoForge 的群系修改器（数据包里 data/&lt;命名空间&gt;/neoforge/biome_modifier/*.json）在桥这边的入口。
 *
 * <p>模组往 neoforge:biome_modifier_serializers 登记修改器的种类（一个 MapCodec），引擎读到修改器文件后，
 * 对每个群系调一次 apply：用那个种类的 codec 解码文件，在 ADD 阶段调它的 modify，把它加的生物生成项拿回去。
 * 桥里没有群系的对象，修改器问"这个群系在不在某一组里"（HolderSet.contains）时，答案由调用方给的 isIn 定。
 *
 * <p>没做的：只在 Phase.ADD 调一次（别的四个阶段不调）；只取生物生成项，修改器对气候、特效、地物的改动没有地方放。
 */
public final class BiomeModifiers {
    private BiomeModifiers() {}

    private static final Map<String, MapCodec<? extends BiomeModifier>> TYPES = new ConcurrentHashMap<>();

    /** 正在 apply 的那次调用给的判断；不在 apply 里是 null。每个线程各自一份。 */
    private static final ThreadLocal<Predicate<String>> IS_IN = new ThreadLocal<>();

    /** 没给群系名时，交给 modify 的那个 Holder 的名字。 */
    private static final String UNNAMED = "rmc:unnamed_biome";

    /**
     * 登记一个修改器种类。
     *
     * @param id 全名，如 waddles:penguin_spawn（就是修改器文件里 "type" 写的）；同一个名字再登记是替换
     */
    public static void register(String id, MapCodec<? extends BiomeModifier> codec) {
        if (id == null || codec == null) {
            throw new NullPointerException("群系修改器的名字和 codec 都不能是 null");
        }
        TYPES.put(id, codec);
    }

    /** 这个种类登记过没有。 */
    public static boolean has(String type) {
        return TYPES.containsKey(type);
    }

    /** 同 {@link #apply(String, String, String, Predicate)}，不给群系名。 */
    public static String[] apply(String type, String json, Predicate<String> isIn) {
        return apply(type, json, null, isIn);
    }

    /**
     * 对一个群系跑一个修改器。
     *
     * @param type  修改器的种类，如 waddles:penguin_spawn
     * @param json  整份修改器文件的文本
     * @param biome 这个群系的全名，交给 modify 的 Holder 用它当键；null 时用一个占位的名字
     *              （修改器直接对 Holder 问标签、取名字时才有区别，只问 HolderSet.contains 的没区别）
     * @param isIn  群系在不在一个条目里：条目是 "#命名空间:标签" 或 "命名空间:群系"（都带命名空间）。
     *              一组里任一条目为真，HolderSet.contains 就是真
     * @return modify 加的生物生成项，每项 4 个字符串连着放：实体类型全名、权重、一群最少几只、最多几只
     * @throws IllegalArgumentException 种类没登记、json 读不了、解码失败（消息里有种类名和 DFU 式的原因，缺字段是 "No key 字段名 in ..."）
     */
    public static String[] apply(String type, String json, String biome, Predicate<String> isIn) {
        java.util.Objects.requireNonNull(isIn, "isIn");
        MapCodec<? extends BiomeModifier> codec = TYPES.get(type);
        if (codec == null) {
            throw new IllegalArgumentException("群系修改器 " + type + " 没有登记过");
        }
        Map<String, Object> tree;
        try {
            tree = Json.read(json);
        } catch (RuntimeException e) {
            throw new IllegalArgumentException("群系修改器 " + type + " 的 json 读不了：" + e, e);
        }
        if (tree == null) {
            throw new IllegalArgumentException("群系修改器 " + type + " 的 json 读不了：不是一个对象");
        }
        DataResult<? extends BiomeModifier> decoded = codec.rmcDecode(tree);
        if (decoded.isError()) {
            throw new IllegalArgumentException("群系修改器 " + type + " 解码失败：" + decoded.error().orElseThrow().message());
        }
        BiomeModifier modifier = decoded.getOrThrow();

        ModifiableBiomeInfo.BiomeInfo.Builder builder = new ModifiableBiomeInfo.BiomeInfo.Builder();
        Holder<Biome> holder = new Holder.Reference<>(ResourceKey.create(Registries.BIOME, Identifier.parse(biome == null ? UNNAMED : biome)), null);
        RegistryAccess registries = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        Predicate<String> before = IS_IN.get();
        IS_IN.set(isIn);
        try {
            // modify 抛的异常原样往外抛
            modifier.modify(registries, holder, BiomeModifier.Phase.ADD, builder);
        } finally {
            if (before == null) {
                IS_IN.remove();
            } else {
                IS_IN.set(before);
            }
        }

        List<String> out = new ArrayList<>();
        for (Weighted<MobSpawnSettings.SpawnerData> spawn : builder.getMobSpawnSettings().rmcSpawns()) {
            MobSpawnSettings.SpawnerData data = spawn.value();
            out.add(data.type().builtInRegistryHolder().key().identifier().toString());
            out.add(Integer.toString(spawn.weight()));
            out.add(Integer.toString(data.count().minInclusive()));
            out.add(Integer.toString(data.count().maxInclusive()));
        }
        return out.toArray(String[]::new);
    }

    /** net.rmc.BiomeNames（HolderSet&lt;Biome&gt;）的 contains 调到这里：任一条目为真就是真。不在 apply 里时写一次警告、算不在。 */
    public static boolean contains(List<String> entries) {
        Predicate<String> isIn = IS_IN.get();
        if (isIn == null) {
            Todo.once("在群系修改器之外问一组群系里有没有某个群系（HolderSet<Biome>.contains）");
            return false;
        }
        for (String entry : entries) {
            if (isIn.test(entry)) {
                return true;
            }
        }
        return false;
    }
}
