package net.neoforged.neoforge.registries;

import java.util.Collection;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;
import java.util.function.BiConsumer;
import java.util.function.Function;
import java.util.function.Supplier;
import java.util.function.UnaryOperator;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.tags.TagKey;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.neoforged.bus.api.IEventBus;
import net.rmc.Extra;
import rmc.bridge.ModLoading;

/**
 * 模组登记方块、物品的清单。NeoForge 在注册事件里建对象；这里没有事件，
 * register(bus) 把自己交给 rmc.bridge.ModLoading，由它按注册表的顺序调 collect。
 */
public class DeferredRegister<T> {
    private final ResourceKey<? extends Registry<T>> registryKey;
    private final String namespace;
    private final Map<Identifier, Entry<T>> entries = new LinkedHashMap<>();
    private boolean collected;
    private boolean registeredEventBus;

    private record Entry<T>(DeferredHolder<T, T> holder, Supplier<? extends T> make) {}

    protected DeferredRegister(ResourceKey<? extends Registry<T>> registryKey, String namespace) {
        this.registryKey = Objects.requireNonNull(registryKey);
        this.namespace = Objects.requireNonNull(namespace);
    }

    public static <T> DeferredRegister<T> create(Registry<T> registry, String namespace) {
        return new DeferredRegister<>(registry.key(), namespace);
    }

    public static <T> DeferredRegister<T> create(ResourceKey<? extends Registry<T>> key, String namespace) {
        return new DeferredRegister<>(key, namespace);
    }

    public static <B> DeferredRegister<B> create(Identifier registryName, String modid) {
        return new DeferredRegister<>(ResourceKey.<B>createRegistryKey(registryName), modid);
    }

    public static Items createItems(String modid) {
        return new Items(modid);
    }

    public static Blocks createBlocks(String modid) {
        return new Blocks(modid);
    }

    public <I extends T> DeferredHolder<T, I> register(String name, Supplier<? extends I> sup) {
        return this.register(name, key -> sup.get());
    }

    @SuppressWarnings("unchecked")
    public <I extends T> DeferredHolder<T, I> register(String name, Function<Identifier, ? extends I> func) {
        if (this.collected) {
            throw new IllegalStateException("Cannot register new entries to DeferredRegister after RegisterEvent has been fired.");
        }
        Identifier key = Identifier.fromNamespaceAndPath(this.namespace, Objects.requireNonNull(name));
        Objects.requireNonNull(func);
        DeferredHolder<T, I> holder = this.createHolder(this.registryKey, key);
        if (this.entries.putIfAbsent(key, new Entry<>((DeferredHolder<T, T>) holder, () -> func.apply(key))) != null) {
            throw new IllegalArgumentException("Duplicate registration " + name);
        }
        return holder;
    }

    protected <I extends T> DeferredHolder<T, I> createHolder(ResourceKey<? extends Registry<T>> registryKey, Identifier key) {
        return DeferredHolder.create(registryKey, key);
    }

    public TagKey<T> createTagKey(String path) {
        return this.createTagKey(Identifier.fromNamespaceAndPath(this.namespace, Objects.requireNonNull(path)));
    }

    public TagKey<T> createTagKey(Identifier location) {
        return TagKey.create(this.registryKey, Objects.requireNonNull(location));
    }

    public void register(IEventBus bus) {
        if (this.registeredEventBus) {
            throw new IllegalStateException("Cannot register DeferredRegister to more than one event bus.");
        }
        this.registeredEventBus = true;
        ModLoading.add(this);
    }

    public Collection<DeferredHolder<T, ? extends T>> getEntries() {
        return Collections.unmodifiableList(this.entries.values().stream().<DeferredHolder<T, ? extends T>>map(Entry::holder).toList());
    }

    public ResourceKey<? extends Registry<T>> getRegistryKey() {
        return this.registryKey;
    }

    public Identifier getRegistryName() {
        return this.registryKey.identifier();
    }

    public String getNamespace() {
        return this.namespace;
    }

    /** 注册表的名字，如 minecraft:block。 */
    @Extra
    public final String registryName() {
        return this.registryKey.identifier().toString();
    }

    @Extra
    public final String namespace() {
        return this.namespace;
    }

    /** 按登记的顺序建对象、填进持有者，每个把路径（不带命名空间）和对象交给 out。 */
    @Extra
    public final void collect(BiConsumer<String, Object> out) {
        this.collected = true;
        this.entries.forEach((key, entry) -> {
            T value = Objects.requireNonNull(entry.make.get(), () -> "Registered null for " + key);
            entry.holder.rmcBind(value);
            out.accept(key.getPath(), value);
        });
    }

    public static class Blocks extends DeferredRegister<Block> {
        protected Blocks(String namespace) {
            super(Registries.BLOCK, namespace);
        }

        @Override
        @SuppressWarnings("unchecked")
        public <B extends Block> DeferredBlock<B> register(String name, Function<Identifier, ? extends B> func) {
            return (DeferredBlock<B>) super.<B>register(name, func);
        }

        @Override
        public <B extends Block> DeferredBlock<B> register(String name, Supplier<? extends B> sup) {
            return this.register(name, key -> sup.get());
        }

        public <B extends Block> DeferredBlock<B> registerBlock(
                String name, Function<BlockBehaviour.Properties, ? extends B> func, Supplier<BlockBehaviour.Properties> properties) {
            return this.register(name, key -> func.apply(properties.get().setId(ResourceKey.create(Registries.BLOCK, key))));
        }

        public <B extends Block> DeferredBlock<B> registerBlock(
                String name, Function<BlockBehaviour.Properties, ? extends B> func, UnaryOperator<BlockBehaviour.Properties> properties) {
            return this.registerBlock(name, func, () -> properties.apply(BlockBehaviour.Properties.of()));
        }

        public <B extends Block> DeferredBlock<B> registerBlock(String name, Function<BlockBehaviour.Properties, ? extends B> func) {
            return this.registerBlock(name, func, BlockBehaviour.Properties::of);
        }

        public DeferredBlock<Block> registerSimpleBlock(String name, Supplier<BlockBehaviour.Properties> properties) {
            return this.registerBlock(name, Block::new, properties);
        }

        public DeferredBlock<Block> registerSimpleBlock(String name, UnaryOperator<BlockBehaviour.Properties> properties) {
            return this.registerBlock(name, Block::new, properties);
        }

        public DeferredBlock<Block> registerSimpleBlock(String name) {
            return this.registerBlock(name, Block::new);
        }

        @Override
        protected <I extends Block> DeferredBlock<I> createHolder(ResourceKey<? extends Registry<Block>> registryKey, Identifier key) {
            return DeferredBlock.createBlock(ResourceKey.create(registryKey, key));
        }
    }

    public static class Items extends DeferredRegister<Item> {
        protected Items(String namespace) {
            super(Registries.ITEM, namespace);
        }

        @Override
        @SuppressWarnings("unchecked")
        public <I extends Item> DeferredItem<I> register(String name, Function<Identifier, ? extends I> func) {
            return (DeferredItem<I>) super.<I>register(name, func);
        }

        @Override
        public <I extends Item> DeferredItem<I> register(String name, Supplier<? extends I> sup) {
            return this.register(name, key -> sup.get());
        }

        public DeferredItem<BlockItem> registerSimpleBlockItem(
                String name, Supplier<? extends Block> block, Supplier<Item.Properties> properties) {
            return this.registerItem(name, props -> new BlockItem(block.get(), props), () -> properties.get().useBlockDescriptionPrefix());
        }

        public DeferredItem<BlockItem> registerSimpleBlockItem(String name, Supplier<? extends Block> block) {
            return this.registerSimpleBlockItem(name, block, () -> new Item.Properties());
        }

        public <I extends Item> DeferredItem<I> registerItem(
                String name, Function<Item.Properties, ? extends I> func, Supplier<Item.Properties> properties) {
            return this.register(name, key -> func.apply(properties.get().setId(ResourceKey.create(Registries.ITEM, key))));
        }

        public <I extends Item> DeferredItem<I> registerItem(String name, Function<Item.Properties, ? extends I> func) {
            return this.registerItem(name, func, () -> new Item.Properties());
        }

        @Override
        protected <I extends Item> DeferredItem<I> createHolder(ResourceKey<? extends Registry<Item>> registryKey, Identifier key) {
            return DeferredItem.createItem(ResourceKey.create(registryKey, key));
        }
    }
}
