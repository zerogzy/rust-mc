package net.minecraft.world.level.biome;

import com.mojang.serialization.Codec;
import net.minecraft.core.HolderSet;
import net.rmc.BiomeNames;

/**
 * 原版的同名类，只当类型用，加上读"一组群系"的 LIST_CODEC。群系的内容在引擎那边，桥里没有 Biome 的对象。
 */
public final class Biome {
    /**
     * 一组群系：json 里是 "#命名空间:标签"、一个群系名、或者一串群系名。读出来的是 net.rmc.BiomeNames，只记名字。
     * 原版还认直接写在里面的群系定义，NeoForge 还认 {"type": "neoforge:any"} 这类组合，桥里都不认，解码报错。
     */
    public static final Codec<HolderSet<Biome>> LIST_CODEC = BiomeNames.CODEC;

    private Biome() {}
}
