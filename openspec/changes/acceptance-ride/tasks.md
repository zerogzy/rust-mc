## 1. 坐骑跟着骑手走

- [x] 1.1 离开、进来、保存、打开；场景测试 `scenario_net_mounts::`（断线重进、下来以后离开）、`scenario_player_data::`（骑着时保存）
- [x] 1.2 一组的全部单项测试：推 `change/acceptance-ride-ci`，CI 过

## 2. 总验收

- [ ] 2.1 客户端报坐骑、骑手，能按潜行；总控加骑乘的四轮；服务器程序认 `--mods`，场景测试 `dedicated_server::`（装上默认不装的、写错了）
- [ ] 2.2 本机跑 `ride`、`ride-ws`、`ride-bad`、`ride-ws-bad`，再跑 `quic`、`ws`、`quic-bad`、`ws-bad`、`mods`、`mods-ws`、`solo`、`lan`；变异一处（离开时不收坐骑，要被抓到）
- [ ] 2.3 自查；CI 过；归档；收尾说明写过了哪些、各用多久
