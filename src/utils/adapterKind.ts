import type { AdapterInfo } from '@/types';

/// 名称 / 描述中出现即视为虚拟/软件适配器的关键字（小写匹配，仅在后端物理属性缺失时兜底使用）
const VIRTUAL_KEYWORDS = [
  'virtual',
  'vmware',
  'virtualbox',
  'hyper-v',
  'hyperv',
  'vethernet',
  'tap-windows',
  'tap adapter',
  'tap-',
  'wintun',
  'tailscale',
  'zerotier',
  'wireguard',
  'openvpn',
  'anyconnect',
  'npcap',
  'loopback',
  'wan miniport',
  'parallels',
  'virtio',
  'virtio-net',
  'docker',
  'vnet',
  'vmnet',
  'vpn',
  '虚拟',
  '环回',
];

function matchesKeyword(name: string, description: string): boolean {
  const hay = `${name} ${description}`.toLowerCase();
  return VIRTUAL_KEYWORDS.some((k) => hay.includes(k));
}

/// 判断是否为虚拟/软件适配器：后端 PhysicalAdapter 为 false 直接判定；
/// 注意 VMware/VirtualBox 等虚拟适配器在部分系统上 PhysicalAdapter 仍为 true，
/// 因此其余情况（true 或读取不到）再用名称/描述关键字兜底，两者满足其一即视为虚拟。
export function isVirtualAdapter(a: AdapterInfo): boolean {
	if (a.physical_adapter === false) return true;
	return matchesKeyword(a.name, a.description);
}
