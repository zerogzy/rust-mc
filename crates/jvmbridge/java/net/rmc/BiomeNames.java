package net.rmc;

import com.mojang.datafixers.util.Either;
import com.mojang.serialization.Codec;
import com.mojang.serialization.DataResult;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Iterator;
import java.util.List;
import java.util.Optional;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderSet;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.tags.TagKey;
import net.minecraft.world.level.biome.Biome;
import rmc.bridge.BiomeModifiers;

/**
 * 一组群系，只记名字：一个标签（"#命名空间:标签"）或者几个群系（"命名空间:群系"）。名字都补成带命名空间的。
 * 桥里没有群系的对象，"某个群系在不在里面"不看传进来的 Holder，交给 rmc.bridge.BiomeModifiers 当时的判断。
 */
public final class BiomeNames implements HolderSet<Biome> {
    /** Biome.LIST_CODEC：一个字符串或者一串字符串。 */
    public static final Codec<HolderSet<Biome>> CODEC = Codec.either(Codec.STRING, Codec.STRING.listOf())
            .<HolderSet<Biome>>comapFlatMap(BiomeNames::read, set -> Either.right(((BiomeNames) set).entries));

    private final List<String> entries;

    private BiomeNames(List<String> entries) {
        this.entries = Collections.unmodifiableList(entries);
    }

    private static DataResult<HolderSet<Biome>> read(Either<String, List<String>> json) {
        List<String> out = new ArrayList<>();
        Optional<String> single = json.left();
        if (single.isPresent() && single.get().startsWith("#")) {
            Identifier tag = Identifier.tryParse(single.get().substring(1));
            if (tag == null) {
                return DataResult.error(() -> "Not a valid resource location: " + single.get());
            }
            out.add("#" + tag);
            return DataResult.success(new BiomeNames(out));
        }
        // 列表里只能是群系名，不能再写标签，照原版
        for (String name : single.map(List::of).orElseGet(() -> json.right().orElseThrow())) {
            Identifier id = Identifier.tryParse(name);
            if (id == null) {
                return DataResult.error(() -> "Not a valid resource location: " + name);
            }
            out.add(id.toString());
        }
        return DataResult.success(new BiomeNames(out));
    }

    /** 条目：标签是 "#命名空间:标签"，群系是 "命名空间:群系"。 */
    public List<String> entries() {
        return this.entries;
    }

    @Override
    public boolean contains(Holder<Biome> value) {
        return BiomeModifiers.contains(this.entries);
    }

    @Override
    public Optional<TagKey<Biome>> unwrapKey() {
        if (this.entries.size() == 1 && this.entries.get(0).startsWith("#")) {
            return Optional.of(TagKey.create(Registries.BIOME, Identifier.parse(this.entries.get(0).substring(1))));
        }
        return Optional.empty();
    }

    /** 没有群系的对象可给：写一次警告，什么也不给。 */
    @Override
    public Iterator<Holder<Biome>> iterator() {
        Todo.once("列举一组群系（HolderSet<Biome>）里的群系");
        return Collections.emptyIterator();
    }

    @Override
    public String toString() {
        return "BiomeNames" + this.entries;
    }
}
