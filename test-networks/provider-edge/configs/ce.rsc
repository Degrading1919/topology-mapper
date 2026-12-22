/system identity
set name=core
/ip address
add interface=ether1 address=198.51.100.2/30
/ipv6 address
add address=2001:db8:100::2/64 interface=ether1 advertise=no
/routing bgp instance
add name=outside as=64513 router-id=198.51.100.2
/routing bgp connection
add name=uplink instance=outside local.role=ebgp remote.address=198.51.100.1/32 remote.as=64512
/ip route
add dst-address=0.0.0.0/0 gateway=198.51.100.1
