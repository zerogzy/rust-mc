#!/bin/bash
# 传输层在真的 Linux 网络栈上的数字（openspec 变更 net-linux-bench）。要 root、iproute2、iperf3、jq。
# 用法：sudo tools/bench/net-linux.sh <net_bench 的路径> [share|game|model|load]…（不写就全跑）
#
# 全部在一个自己的网络空间里跑，不动这台机器的网络。两头都在它的回环上，同一个时钟，单程延迟才量得准。
# 服务端在 127.0.0.2、客户端在 127.0.0.1，按来源地址分方向。
set -euo pipefail

BENCH=$(realpath "${1:?要写 net_bench 的路径}")
shift
[ $# -gt 0 ] || set -- share game model load
for w in "$@"; do
    case $w in share | game | model | load) ;; *) echo "不认识 $w" >&2; exit 2 ;; esac
done
[ "$(id -u)" = 0 ] || { echo "要 root" >&2; exit 2; }
for c in tc ip iperf3 jq; do command -v $c > /dev/null || { echo "没有 $c" >&2; exit 2; }; done

SERVER=127.0.0.2
MBIT=20
RTT=50
BDP=$((MBIT * 1000 * RTT / 8))
ROUNDS=${ROUNDS:-3}

NS=rmc-test-net-$$
OUT=$(mktemp -d /tmp/rmc-test-net-XXXXXX)
cleanup() {
    ip netns pids $NS 2> /dev/null | xargs -r kill 2> /dev/null || true
    ip netns del $NS 2> /dev/null || true
    rm -rf "$OUT"
}
trap cleanup EXIT
ip netns add $NS
in_ns() { ip netns exec $NS "$@"; }
# 回环默认一包 64 KB，改成和网线一样；系统也不许把几包并成一大包交下来，不然一丢就是一串
in_ns ip link set lo mtu 1500 gso_max_segs 1 up
# 线路设在收包的一侧（经 ifb0 转一道），不设在发包的出口：出口丢了包，系统会当场告诉本机的 TCP，
# 它马上就减速，UDP 却不知道，抢带宽时 TCP 白白吃亏；真的网络里丢包谁都不通知。
in_ns ip link add ifb0 type ifb
in_ns ip link set ifb0 mtu 1500 up
in_ns sysctl -qw net.ipv4.tcp_congestion_control=cubic
modprobe tcp_bbr
echo "内核 $(uname -r)，$(nproc) 个处理器，TCP 用 $(in_ns sysctl -n net.ipv4.tcp_congestion_control)"

plain() {
    in_ns tc qdisc del dev lo clsact 2> /dev/null || true
    in_ns tc qdisc del dev ifb0 root 2> /dev/null || true
}

through() {
    in_ns tc qdisc add dev lo clsact
    in_ns tc filter add dev lo ingress matchall action mirred egress redirect dev ifb0
}

# 占得满的线路：服务端发出来的限带宽，最多排 $1 字节；往返的延迟全加在回来的方向上，排队的上限才是准的。
# QUIC 自己会并包（UDP GSO），不听 gso_max_segs 的；tbf 把比 burst 大的拆回一包一包。
narrow() {
    plain
    in_ns tc qdisc add dev ifb0 root handle 1: prio bands 2 priomap 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1 1
    in_ns tc qdisc add dev ifb0 parent 1:1 tbf rate ${MBIT}mbit burst 1600 limit "$1"
    in_ns tc qdisc add dev ifb0 parent 1:2 netem delay ${RTT}ms limit 200000
    in_ns tc filter add dev ifb0 parent 1: protocol ip u32 match ip src $SERVER/32 flowid 1:1
    through
}

# 丢包的线路（只给 WebSocket 用）：两个方向各一半延迟，各丢 $1%。确认包也会丢，自带的模型里确认包不丢。
lossy() {
    plain
    in_ns tc qdisc add dev ifb0 root netem delay $((RTT / 2))ms loss "$1%" limit 200000
    through
}

# 一条下载（TCP，服务端发给客户端），前 5 秒不算；$1 是端口，$2 是秒数，$3 是拥塞算法（不写是 cubic），
# 结果是 Mbit/s，写进 $OUT/$1
download() {
    local s
    in_ns iperf3 -s -1 -B $SERVER -p "$1" > /dev/null &
    s=$!
    sleep 0.3
    in_ns iperf3 -c $SERVER -p "$1" -R -C "${3:-cubic}" -O 5 -t "$2" -J | jq '.end.sum_received.bits_per_second / 1e6' > "$OUT/$1"
    wait $s # 它晚一点才退，不等的话下一次占不到这个端口
}

# $1 种类，结果是 Mbit/s，写进 $OUT/bench
pour() {
    in_ns "$BENCH" throughput --wire x --kind "$1" --bind $SERVER --seconds 35 | awk -F'|' '{ print $4 * 8 }' > "$OUT/bench"
}

for what in "$@"; do
    case $what in
        share)
            echo
            echo "## 抢带宽：$MBIT Mbit/s、往返 $RTT 毫秒，和一条 TCP Cubic 的下载一起灌 35 秒，Mbit/s"
            echo
            echo "| 最多排队（几倍时延积） | 轮 | 谁 | 它分到 | 下载分到 |"
            echo "|---|---|---|---|---|"
            for times in 1 4; do
                narrow $((BDP * times))
                for ((r = 1; r <= ROUNDS; r++)); do
                    for kind in bbr cubic ws; do
                        download 5201 30 &
                        d=$!
                        sleep 0.3
                        pour $kind
                        wait $d
                        printf '| %s | %s | %s | %.1f | %.1f |\n' $times $r $kind "$(cat "$OUT/bench")" "$(cat "$OUT/5201")"
                    done
                    # 对照：两条都是系统的 TCP，另一条用 Cubic，再换成内核自带的 BBR
                    for other in cubic bbr; do
                        download 5201 30 &
                        d=$!
                        download 5202 30 $other
                        wait $d
                        printf '| %s | %s | 对照：系统的 TCP %s | %.1f | %.1f |\n' $times $r $other "$(cat "$OUT/5202")" "$(cat "$OUT/5201")"
                    done
                done
            done
            ;;
        game)
            echo
            echo "## 旁边有人下载时的游戏：$MBIT Mbit/s、往返 $RTT 毫秒。延迟只算服务端到客户端排队的部分，路上的不算"
            for times in 1 4; do
                narrow $((BDP * times))
                for kind in bbr cubic ws; do
                    echo
                    in_ns "$BENCH" latency --wire "排 $times 倍、没人下载" --kind $kind --bind $SERVER --conns 1 --bulk 200 --seconds 20
                    download 5201 30 &
                    d=$!
                    sleep 5
                    in_ns "$BENCH" latency --wire "排 $times 倍、有人下载" --kind $kind --bind $SERVER --conns 1 --bulk 200 --seconds 20 | tail -1
                    wait $d
                    printf '\n下载分到 %.1f Mbit/s\n' "$(cat "$OUT/5201")"
                done
            done
            ;;
        model)
            echo
            echo "## WebSocket：自带的 TCP 模型和系统的 TCP，往返 $RTT 毫秒"
            plain
            for bulk in 0 200; do
                echo
                in_ns "$BENCH" latency --rtt $RTT --kind ws --bulk $bulk --seconds 20
                for loss in 0 1 5 10; do
                    lossy $loss
                    in_ns "$BENCH" latency --wire "系统 $loss%" --kind ws --bulk $bulk --seconds 20 | tail -1
                done
                plain
            done
            echo
            in_ns "$BENCH" throughput --rtt $RTT --kind ws --seconds 10
            printf '\n| 线路 | 协议 | MB/s |\n|---|---|---|\n'
            for loss in 0 1 5; do
                lossy $loss
                in_ns "$BENCH" throughput --wire "系统 $loss%" --kind ws --seconds 10
            done
            ;;
        load)
            echo
            echo "## 压测"
            echo
            plain
            in_ns "$BENCH" load
            ;;
    esac
done
