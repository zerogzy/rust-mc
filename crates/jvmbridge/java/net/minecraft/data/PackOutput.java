package net.minecraft.data;

import java.nio.file.Path;
import net.minecraft.resources.Identifier;

/** 原版的同名类：数据生成往哪个目录写。只算路径、不碰文件，照原版做了；数据生成本身在游戏里不跑。 */
public class PackOutput {
    private final Path outputFolder;

    public PackOutput(Path outputFolder) {
        this.outputFolder = outputFolder;
    }

    public Path getOutputFolder() {
        return this.outputFolder;
    }

    public Path getOutputFolder(PackOutput.Target target) {
        return this.getOutputFolder().resolve(target.directory);
    }

    public PackOutput.PathProvider createPathProvider(PackOutput.Target target, String kind) {
        return new PackOutput.PathProvider(this, target, kind);
    }

    public static class PathProvider {
        private final Path root;
        private final String kind;

        PathProvider(PackOutput output, PackOutput.Target target, String kind) {
            this.root = output.getOutputFolder(target);
            this.kind = kind;
        }

        public Path file(Identifier element, String extension) {
            return this.root.resolve(element.getNamespace()).resolve(this.kind).resolve(element.getPath() + "." + extension);
        }

        public Path json(Identifier element) {
            return this.root.resolve(element.getNamespace()).resolve(this.kind).resolve(element.getPath() + ".json");
        }
    }

    public enum Target {
        DATA_PACK("data"),
        RESOURCE_PACK("assets"),
        REPORTS("reports");

        private final String directory;

        Target(String directory) {
            this.directory = directory;
        }
    }
}
