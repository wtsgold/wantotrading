#!/bin/sh
# Dedicated Linux deployment setup. Run as root before the unprivileged gateway.
# No user application/container receives the Docker socket or these host rules.
set -eu
network=wantotrading-runtime
subnet=172.30.248.0/24
if [ "$(id -u)" != 0 ]; then echo 'Run this host setup as root' >&2; exit 1; fi
if ! docker network inspect "$network" >/dev/null 2>&1; then
 docker network create --subnet "$subnet" --ipv6=false --opt com.docker.network.bridge.enable_icc=false "$network" >/dev/null
fi
actual=$(docker network inspect --format '{{(index .IPAM.Config 0).Subnet}}' "$network")
if [ "$actual" != "$subnet" ]; then echo 'The existing runtime network has a different subnet; preserved it' >&2; exit 1; fi
iptables -nL DOCKER-USER >/dev/null
iptables -N WANTO_EGRESS 2>/dev/null || true
iptables -F WANTO_EGRESS
iptables -A WANTO_EGRESS -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN
for range in 0.0.0.0/8 10.0.0.0/8 100.64.0.0/10 127.0.0.0/8 169.254.0.0/16 172.16.0.0/12 192.0.0.0/24 192.0.2.0/24 192.168.0.0/16 198.18.0.0/15 198.51.100.0/24 203.0.113.0/24 224.0.0.0/4 240.0.0.0/4; do
 iptables -A WANTO_EGRESS -d "$range" -j REJECT
done
iptables -A WANTO_EGRESS -j RETURN
iptables -C DOCKER-USER -s "$subnet" -j WANTO_EGRESS 2>/dev/null || iptables -I DOCKER-USER 1 -s "$subnet" -j WANTO_EGRESS
install -d -m 755 /run/wantotrading
network_id=$(docker network inspect --format '{{.Id}}' "$network")
printf '{"networkId":"%s","subnet":"%s","policy":"block-private-v1"}\n' "$network_id" "$subnet" > /run/wantotrading/egress.json
chmod 644 /run/wantotrading/egress.json
echo 'Isolated runtime network ready. Reapply this setup before the gateway on every host boot.'
