# 链接检查

兼容桥的 Java 那一半（`crates/jvmbridge/java/`）是自己写的同名类，只写模组用得到的。这个工具查有没有漏写、写错：读模组 jar 的类文件，对照编出来的桥，缺的逐条列出来。只读字节，不加载、不执行 jar 里的任何东西。

要 Java 25（类文件版本 69，用的是 JDK 自带的 `java.lang.classfile`，没有别的依赖）。

```
java LinkCheck.java --bridge <桥编出来的 class 目录或 jar> --vanilla <26.3.jar> --neoforge <NeoForge 源码目录> [--notes] <模组 jar>...
```

- `--vanilla`：本机官方启动器或 `crates/assets` 找得到的那个 26.3 客户端 jar。26.x 的 jar 不混淆，方法表直接从里面读，比照着反编译源码抄准。
- `--neoforge`：`reference/NeoForge-26.3`。只用来认模组重写了哪些 NeoForge 扩展接口的方法（`IBlockExtension` 这些，按名字认）。
- `--notes`：多列一类提示：模组里和原版方法同名、描述符不同的方法。原版 26.3 不会调它们（旧签名留下来的），照原样不用管，但要人看一眼是不是 NeoForge 改过签名。

退出码：0 全部对上；1 有缺的或对不上的；2 输入有问题（文件找不到、jar 里没有类、原版 jar 给错了），没查成。

## 查什么

模组这一边：

| 类别 | 意思 |
|---|---|
| 缺类 | 指令、描述符、注解里提到的类，桥和 JDK 里都没有 |
| 缺方法、缺字段 | 照 JVM 的规则（自己、父类、接口）找不到，按原版里真正声明它的类列 |
| 缺方法（模组重写了它） | 模组类重写了原版的方法，桥里没有，引擎就调不到。重写的方法不在常量池里，是对着原版 jar 的方法表查的 |
| 重写不了、父类不能继承 | 桥里写成了 `final` |
| 静态和实例弄反、类和接口弄反、访问不到 | 名字和描述符对得上，但运行时会抛 `IncompatibleClassChangeError`、`IllegalAccessError` |
| 函数接口对不上 | lambda、方法引用实现的接口，抽象方法的名字或描述符不同 |
| 模组没实现的抽象方法 | 桥里写成抽象的，模组的类没有实现 |
| 校验不过 | 照桥的继承关系跑一遍 JDK 的字节码校验器 |

桥这一边（只查 `net.minecraft`、`com.mojang`，NeoForge 手上没有类文件，对不了）：

- 公开和 protected 的成员原版里都要有，描述符、静态与否一致。桥自己要用、原版没有的，加 `@Extra` 注解。
- 继承关系不许和原版矛盾；祖先在桥里写了的，不许漏继承。
- 枚举常量要写全、顺序一样（模组会用 `ordinal()` 和 `switch`）。

查不到的：反射、行为对不对、NeoForge 类的描述符写错了但模组没用到。

## 自测

```
javac -encoding UTF-8 -d <临时目录> LinkCheck.java LinkCheckTest.java
java -cp <临时目录> LinkCheckTest
```

不用本机文件，每种毛病各弄坏一处，看查不查得出来。

`ShapesTest.java` 测的是桥里的 `VoxelShape`、`Shapes`：合并、相减、旋转、取面，和逐个小格子算的结果比。编的时候要带上编好的桥，跑起来不碰引擎：

```
javac -encoding UTF-8 -cp <桥的 class 目录> -d <临时目录> ShapesTest.java
java -cp <桥的 class 目录>;<临时目录> ShapesTest
```

`BlockShapesTest.java` 拿桥里的方块类（活板门、门、栅栏、栅栏门、楼梯、半砖、墙、铁栏杆、灯笼、锁链、原木、玻璃）和原版 26.3 对照：属性的先后和默认值，每个状态的形状、碰撞、挡光、支撑面。原版数据用仓库里的 `crates/world/data/blocks.bin`，编法同上，跑的时候把它的路径当参数：

```
java -cp <桥的 class 目录>;<临时目录> BlockShapesTest crates/world/data/blocks.bin
```
