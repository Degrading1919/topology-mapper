# Offline import cases

Choose **one** `configs` directory at a time. The adjacent manifests are expected results for tests. Do not feed them to reconstruction. The optional access wire is the only additional input shown below. The files are topology examples for importing into Topology Mapper. They are not deployment instructions or complete working device images.

From the repository root with Windows PowerShell, build once and run the examples.

~~~powershell
.\Build.ps1 -Test
.\Launch.ps1 .\test-networks\overlapping-wan\configs --wan-analysis
.\Launch.ps1 .\test-networks\provider-edge\configs --batfish-layer1 .\test-networks\provider-edge\layer1.json --wan-analysis
.\Launch.ps1 .\test-networks\routeros-ospf\configs
.\Launch.ps1 .\test-networks\vrp-routing\configs --source-index
~~~

| Case | What to verify |
| --- | --- |
| [overlapping-wan](overlapping-wan/ground-truth.json) | Four gateways named edge, all with VLAN 10 and 10.10.10.1/24. Match GRE between RouterOS and Cisco IOS, policy-to-interface IPsec between RouterOS and FortiGate, and interface IPsec between FortiGate and PAN-OS. The two outer pairs reuse tunnel addresses. The provider is absent. Keep four separate LANs and all forwarding results unknown. |
| [provider-edge](provider-edge/ground-truth.json) | Huawei VRP peers with Junos and RouterOS. A Cisco access switch and two other devices have overlapping LANs. Compare the three local attachments without observations to the two domains with the single supplied cable. |
| [routeros-ospf](routeros-ospf/ground-truth.json) | Nine routers, one bridge switch and six DHCP clients. Seven point-to-point router pairs are supported by config. Three switch-facing and six client-facing cables need additional evidence. |
| [vrp-routing](vrp-routing/ground-truth.json) | Three routers on wider subnets. Check reciprocal next hops, host route ownership and withdrawn routes. |
| [vrp-bundles](vrp-bundles/ground-truth.json) | Two switches, three configured Eth-Trunk members on each. Local membership cannot establish which cable goes to which peer port. |

## Origin and licensing

The first two cases are authored for this project. The three remaining cases preserve third-party configuration files and MIT notices. Each expected manifest was prepared separately for scoring. The engine has no dependency on the authors' lab environments.

- [Tyla Lin, mt-ospf](https://github.com/tylalin/mt-ospf/tree/82e0544083fdd90e098c97459e3b50a5b8fc4557) supplies all 16 RouterOS files. [License](routeros-ospf/LICENSE). In this lab the data link named `eth1` in the manifest corresponds to `ether2` in the CHR export. The evaluator records this one-port offset in the expected endpoints. It never rewrites configured ports or assumes this mapping for other networks.
- [Jesus Alejandro Elguera Tovar, Huawei networking labs](https://github.com/jesustovaarr/huawei-ensp-networking-labs/tree/5fa1eac98bdbbf1cd5c6c3cc053e558b8d103e5b) supplies the three R files from lab 04 and the two S files from lab 02. [Routing license](vrp-routing/LICENSE) and [switching license](vrp-bundles/LICENSE). They contain sequential commands, including withdrawals and state changes. Only the documented subset is interpreted.

See [vendor import coverage](../docs/vendor-import.md) for caveats and [validation](../docs/validation.md) for the separate external corpus.
