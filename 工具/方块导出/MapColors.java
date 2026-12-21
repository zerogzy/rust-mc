// 导出每种方块在地图上的颜色编号（默认状态）和颜色表，写成 mapcolor.txt。用法见 导出.sh
import java.io.*;
import java.nio.file.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.material.MapColor;

public class MapColors {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        StringBuilder s = new StringBuilder("#");
        for (int i = 0; i < 62; i++) s.append(String.format(" %06x", MapColor.byId(i).col));
        s.append('\n');
        for (var b : BuiltInRegistries.BLOCK)
            s.append(BuiltInRegistries.BLOCK.getKey(b).getPath()).append(' ').append(b.defaultBlockState().getMapColor(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).id).append('\n');
        Files.writeString(Path.of(a[0]), s);
    }
}
