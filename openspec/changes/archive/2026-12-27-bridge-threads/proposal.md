# 两条线程一起进 Java（bridge-threads）

## Why

单人的服务端要搬到自己的线程（`server-thread`），以后客户端线程和服务端线程会同时进 Java。桥现在「换成谁的玩家对象」和「调 Java」分两步，中间被另一条线程插进来，就会拿着别人的玩家对象、菜单办事；两条线程的每刻事件还会让世界和模组实体一刻走两遍。

## What Changes

- 「现在是谁、坐着什么」每条线程各记各的。
- 从换人到这次 Java 调用结束，别的线程等着；同一条线程里 Java 再调回来、再进去不受影响。
- 加 `jvmbridge::follows(bool)`：这条线程是同一个进程里跟着服务端的客户端。它的每刻事件不带着走世界和实体；换世界、重生、走人只听服务端那条线程的。

不做：客户端和服务端各一套玩家对象（原版是两个对象）；什么时候调 `follows` 由 `server-thread` 接。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `compat-bridge-players`：加两条线程的规矩。

## Impact

`jvmbridge/src/{vm,people,event,block,item,payload,mob}.rs`。没有新依赖，协议和存档不变。
