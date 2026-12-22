# RouterOS 7 / topology-only export
/system identity
set name=edge
/interface ethernet
set [ find default-name=ether1 ] name="provider handoff"
/interface bridge
add name=br0 vlan-filtering=yes
/interface bridge port
add bridge=br0 interface=ether2 pvid=10
/interface bridge vlan
add bridge=br0 tagged=br0 untagged=ether2 vlan-ids=10
/interface vlan
add interface=br0 name=inside vlan-id=10
/interface gre
add local-address=192.0.2.10 name=gre1 \
    remote-address=192.0.2.20
/ip address
add address=192.0.2.10/24 interface="provider handoff"
add address=10.10.10.1/24 interface=inside
add address=172.18.1.1/30 interface=gre1
/ip ipsec peer
add address=192.0.2.30/32 local-address=192.0.2.10 name=peer1 exchange-mode=ike2
/ip ipsec policy
add peer=peer1 tunnel=yes src-address=10.10.10.0/24 dst-address=10.10.10.0/24 action=encrypt
