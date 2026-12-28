# cc-system-devices Specification

## Purpose

装上系统电脑模组时多出来的系统高级电脑和系统口袋电脑：终端界面、红石、Lua 程序、声音和联机时的共享；默认不装，不装时没有这些方块和物品。

## Requirements

### Requirement: 系统电脑方块
装上模组 `cc_system_devices` 以后 SHALL 有系统高级电脑和系统口袋电脑。放下的电脑正面 SHALL 朝着放的人；右键开机并打开终端。开没开、光标闪不闪 SHALL 反映在方块状态上，编号和标签 SHALL 跟着物品走。电脑六面的红石和捆绑线进出 SHALL 照电脑自己的面算。

#### Scenario: 创造模式拆掉、中键
- **WHEN** 对开过机的和没开过机的电脑各按一次中键，再用创造模式各拆一次
- **THEN** 开过机的两次都给带着编号的，没开过机的中键给普通的、拆掉什么都不掉

#### Scenario: 拆了再放
- **WHEN** 生存模式拆掉开过机的电脑，再放回去
- **THEN** 还是原来那一台

#### Scenario: 红石进出
- **WHEN** 程序让背面输出红石，背面有红石灯，再在顶上放红石块
- **THEN** 灯亮了，程序读到顶面有红石

### Requirement: 终端界面
终端 SHALL 把按键、打的字、鼠标、粘贴交给电脑，键码 SHALL 是 GLFW 的。按住 Ctrl+T、S、R 半秒 SHALL 终止、关机、重启；侧栏 SHALL 有开关和终止两个按钮。两格一个的中文 SHALL 用平滑字体画。

#### Scenario: 打一行命令
- **WHEN** 打开电脑，敲 `type rom` 和回车
- **THEN** 屏幕上出现 `directory`

#### Scenario: 按键的事件
- **WHEN** 程序在收事件时按一下 T
- **THEN** 依次收到 `key 84 false`、`char t`、`key_up 84`

#### Scenario: 粘贴
- **WHEN** 剪贴板里有两行，按 Ctrl+V
- **THEN** 只贴进第一行

#### Scenario: 鼠标
- **WHEN** 在屏幕上点、拖、松开、滚轮、右键
- **THEN** 程序依次收到对应的事件，坐标是第几个字

#### Scenario: 按住终止
- **WHEN** 按住 Ctrl+T 四分之一秒松开，再按住半秒以上
- **THEN** 第一次程序还在跑，第二次停下、回到命令行

#### Scenario: 侧栏的开关
- **WHEN** 点侧栏的开关两次
- **THEN** 电脑先关机，再开机

#### Scenario: 中文
- **WHEN** 程序用 `uterm.print` 印"你好"
- **THEN** 两个字用平滑字体画出来，别的字照旧用终端字体

### Requirement: 联机
电脑 SHALL 只在服务端跑。右键电脑时服务端 SHALL 开机并让他打开终端，屏幕 SHALL 跟着服务端那台走，只发给开着它的和手上拿着它的人。只有他开着的那台 SHALL 收他的输入。走远了、电脑拆了、口袋电脑换下去了，服务端 SHALL 关掉他的界面。

#### Scenario: 两个人看着同一台
- **WHEN** 甲、乙都开着同一台电脑，甲敲字，乙再敲字
- **THEN** 两个人的屏幕上都出现对方敲的字

#### Scenario: 不是他开着的
- **WHEN** 乙没有打开电脑，发来给甲那台电脑的关机
- **THEN** 甲的电脑还开着，乙收不到屏幕

#### Scenario: 走远了
- **WHEN** 甲开着电脑走出 20 格，再发来关机
- **THEN** 他的界面关掉，电脑还开着

### Requirement: 口袋电脑
使用手上的口袋电脑 SHALL 开机并打开终端。物品 SHALL 记着编号和开没开，手上的模型 SHALL 跟着亮、跟着闪，拿着时 SHALL 看得到它的屏幕。

#### Scenario: 口袋电脑
- **WHEN** 使用手上的口袋电脑，敲 `type rom` 和回车，再关掉界面
- **THEN** 屏幕上出现 `directory`，物品记着编号和开着，手上那台的屏幕还是最后的样子

#### Scenario: 换下去了
- **WHEN** 开着口袋电脑的界面，手里的东西换掉
- **THEN** 界面关掉

### Requirement: 声音
`speaker.playAudio` 的样本 SHALL 发给听得到的人，按电脑的位置、16 格乘音量放；`audio.play` 的 mp3 SHALL 在 `audio.setRange` 的范围里放，出了范围停。电脑拆了、关了 SHALL 停。

#### Scenario: 扬声器
- **WHEN** 电脑放一段样本，再把它拆掉
- **THEN** 旁边的人收到这段样本和电脑的位置，拆掉以后收到停止

#### Scenario: 放音乐
- **WHEN** 电脑循环放一首比一块大的 mp3，范围 8 格，听的人再走出 20 格
- **THEN** 分几块到齐，和原来的文件一样，走出范围收到停止
