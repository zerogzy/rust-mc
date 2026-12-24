# 对照数据

`tools/地形导出/导出.sh` 用官方 26.3 jar 自己的代码跑出来的，不要手改。条件：主世界噪声设置，去掉含水层（`aquifers`），矿脉规则关掉。三个种子：0、12345、-4172144997902289642。

浮点数写成位的十六进制，不补前导零：f32 是 `to_bits()` 的 u32，f64 是 u64。整数是带符号十进制。每行用空格分开。

- `random.txt`
  - `sequence <xoroshiro|legacy> <种子>` 后面依次是在同一个随机源上连续取的数，写成 `种类:值`：`int`（i32）、`bounded/<上限>`（i32）、`long`（i64）、`float`（f32 位）、`double`（f64 位）、`bool`（true/false）、`gaussian`（f64 位）。
  - `at <源> <种子> <x> <y> <z> <long>`：`源(种子).fork_positional().at(x,y,z).next_long()`。
  - `hash <源> <种子> <名字> <long>`：`….from_hash_of(名字).next_long()`；名字为空串时写成 `-`。
- `noise.txt`
  - `noise <种子> <噪声名> <x> <y> <z> <值>`：坐标是 f64 位，值是 f32 位；主世界设置的 `RandomState` 里那个噪声的 `get(x,y,z)`。
  - `simplex <种子> <x> <y> <z> <二维值> <三维值>`：`SimplexNoise(legacy(种子))` 的 `get(x, y)` 和 `get(x, y, z)`。
  - `blended <种子> <x> <y> <z> <值>`：`old_blended_noise`（xz_scale 0.25、y_scale 0.125、xz_factor 80、y_factor 160、smear 8）用 `xoroshiro(种子)` 编译，按单点采样；坐标是整数。
- `router.txt`。路由项名是路由的八项，加上 `solid_final_density`（底层取法的 `final_density`）。
  - `value <种子> <路由项> <x> <y> <z> <f32 位>`：不带缓存，单点采样。
  - `volume <种子> <路由项> <cx> <cz> <哈希> <下标>:<f32 位>…`：新建一个带缓存的环境，采 `DensityVolume(16, 384, 16, cx*16, -64, cz*16)` 整块；哈希是对每个值依次 `h = (h ^ (位 as u64)) * 0x100000001b3`（环绕乘，初值 `0xcbf29ce484222325`），写成 u64 十六进制；后面是抽样的几个值。
- `biomes.txt`
  - `quart <种子> <qx> <qy> <qz> <群系>`：单点查四分之一格。
  - `block <种子> <x> <y> <z> <群系>`：方块位置（放大以后）。
  - `cold <群系> <x> <y> <z> <true|false>`：`coldEnoughToSnow`，海平面 63。
- `chunks.txt`：`<种子> <cx> <cz> <挑它的理由>`，理由是 `origin`、`negative`、`far` 或者中心所在的群系名。
- `chunks.zip`
  - `biome_parameters.txt`：主世界参数表，每行 `<群系> <温度最小> <最大> <湿度最小> <最大> <大陆性…> <侵蚀度…> <深度…> <怪异度…> <偏移>`，量化后的整数。
  - `<种子>/<cx>_<cz>/biomes.txt`：第一行是调色板（群系名）；后面 16 行，次序是 z 外、x 内，每行 96 个下标，从 qy = -16 往上。
  - `<种子>/<cx>_<cz>/<full|solid>_<fill|surface>.txt`：完整／底层取法，铺地表前／后。第一行是调色板（方块名，默认状态不写属性）；后面 256 行，次序是 z 外、x 内，每行是从 y = -64 往上的游程 `<下标>*<格数>`，一共 384 格。
