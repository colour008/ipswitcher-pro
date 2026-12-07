import type { TerminalHighlightConfig } from '@/types/terminalHighlight';

/**
 * 终端诊断输出着色配置（仅修改字体前景色，不改变背景色）
 * 后续可将该配置结构接入“设置 -> 终端着色”供用户自定义
 */
export const DEFAULT_TERMINAL_HIGHLIGHT_CONFIG: TerminalHighlightConfig = {
    enabled: true,

    // 暗色主题前景色（RGB）
    darkColors: {
        section:    [96, 165, 250],  // 柔和蓝：适配器 / 章节标题
        key:        [148, 163, 184], // 灰蓝：配置键名
        ip:         [56, 189, 248],  // 青蓝：IPv4 / IPv6
        mac:        [192, 132, 252], // 淡紫：MAC / DUID
        statusOk:   [74, 222, 128],  // 翠绿：已启用 / 是 / 正常 / 延迟
        statusWarn: [251, 191, 36],  // 琥珀：否 / 混合 / 自动 / 等待
        statusErr:  [248, 113, 113], // 珊瑚红：失败 / 超时 / 断开
        tag:        [45, 212, 191],  // 青绿：(首选) / 协议状态
        muted:      [71, 85, 105],   // 深灰：对齐点号 (.....)
    },

    // 亮色主题前景色（RGB）
    lightColors: {
        section:    [29, 78, 216],   // 深蓝：适配器 / 章节标题
        key:        [71, 85, 105],   // 深灰蓝：配置键名
        ip:         [2, 132, 199],   // 钢蓝：IPv4 / IPv6
        mac:        [126, 34, 206],  // 紫罗兰：MAC / DUID
        statusOk:   [21, 128, 61],   // 森林绿：已启用 / 是 / 正常 / 延迟
        statusWarn: [180, 83, 9],    // 棕橙：否 / 混合 / 自动 / 等待
        statusErr:  [185, 28, 28],   // 深红：失败 / 超时 / 断开
        tag:        [15, 118, 110],  // 深青：(首选) / 协议状态
        muted:      [148, 163, 184], // 浅灰：对齐点号 (.....)
    },

    rules: [
        // 1. 章节 / 网卡适配器标题（精确匹配标题行，避免误伤普通行）
        {
            id: 'section-header',
            label: '章节与网卡适配器标题',
            enabled: true,
            category: 'section',
            pattern: '^(?:Windows IP 配置|Windows IP Configuration|(?:以太网|无线局域网|WLAN|蓝牙)?\\s*适配器\\s+.+:|活动路由:|永久路由:|接口列表|IPv4 路由表|IPv6 路由表)$',
            flags: 'i',
            priority: 100,
        },

        // 2. ipconfig 对齐点号弱化（.....）
        {
            id: 'ipconfig-dots',
            label: '对齐点号弱化',
            enabled: true,
            category: 'muted',
            pattern: '(?:\\.\\s+){2,}\\.',
            flags: 'g',
            priority: 20,
        },

        // 3. 常见诊断输出键名（ipconfig / route / arp / nslookup）
        {
            id: 'diag-keys',
            label: '诊断字段键名',
            enabled: true,
            category: 'key',
            pattern: '^\\s*(?:主机名|主 DNS 后缀|节点类型|IP 路由已启用|WINS 代理已启用|连接特定的 DNS 后缀|描述|物理地址|DHCP 已启用|自动配置已启用|本地链接 IPv6 地址|IPv4 地址|子网掩码|获得租约的时间|租约过期的时间|默认网关|DHCP 服务器|DHCPv6 IAID|DHCPv6 客户端 DUID|主 WINS 服务器|TCPIP 上的 NetBIOS|服务器|Address|Addresses|Aliases|网络目标|网络掩码|网关|跃点数)(?=\\s*(?:\\.|[:：]))',
            flags: 'gm',
            priority: 30,
        },

        // 4. MAC 地址（如 04-7C-16-D0-E1-8E）
        {
            id: 'mac-address',
            label: 'MAC 地址',
            enabled: true,
            category: 'mac',
            pattern: '\\b(?:[0-9a-fA-F]{2}[:-]){5}[0-9a-fA-F]{2}\\b',
            flags: 'g',
            priority: 80,
        },

        // 5. IPv4 地址与子网掩码
        {
            id: 'ipv4-address',
            label: 'IPv4 地址',
            enabled: true,
            category: 'ip',
            pattern: '(?<![\\d.])(?:\\d{1,3}\\.){3}\\d{1,3}(?:/\\d{1,2})?(?![\\d.])',
            flags: 'g',
            priority: 85,
        },

        // 6. IPv6 地址
        {
            id: 'ipv6-address',
            label: 'IPv6 地址',
            enabled: true,
            category: 'ip',
            pattern: '(?:[a-f\\d]{1,4}:){2,}[a-f\\d:]*(?:/\\d{1,3})?(?:%\\d+)?|::[a-f\\d:]*(?:/\\d{1,3})?',
            flags: 'gi',
            priority: 85,
        },

        // 7. 括号状态标签（如 (首选)）与网络连接类型（如 动态、在链路上）
        {
            id: 'status-tags',
            label: '状态标签与连接类型',
            enabled: true,
            category: 'tag',
            pattern: '[（(][^）)]+[）)]|(?:在链路上|动态)',
            flags: 'g',
            priority: 70,
        },

        // 8. 正常 / 成功状态（ping 延迟、TTL、已启用、是、ESTABLISHED、LISTENING）
        {
            id: 'status-ok',
            label: '正常 / 成功状态',
            enabled: true,
            category: 'statusOk',
            pattern: '(?:\\b\\d+(?:\\.\\d+)?\\s*(?:ms|毫秒)\\b|\\bTTL=\\d+\\b|\\bESTABLISHED\\b|\\bLISTENING\\b|(?:已启用|已连接|正常|是)(?=\\s*$|\\s*\\r?$)|来自\\s+[^\\s]+\\s+的回复|Reply from)',
            flags: 'gi',
            priority: 75,
        },

        // 9. 警告 / 中性状态（否、混合、自动、TIME_WAIT、CLOSE_WAIT、非默认状态）
        {
            id: 'status-warn',
            label: '警告 / 中性状态',
            enabled: true,
            category: 'statusWarn',
            pattern: '(?:\\bTIME_WAIT\\b|\\bCLOSE_WAIT\\b|\\bSYN_SENT\\b|(?:否|混合|自动)(?=\\s*$|\\s*\\r?$)|<\\s*1\\s*毫秒)',
            flags: 'gi',
            priority: 75,
        },

        // 10. 错误 / 失败状态（ping 超时、不可达、失败、错误、断开）
        {
            id: 'status-err',
            label: '错误 / 失败状态',
            enabled: true,
            category: 'statusErr',
            pattern: '(?:请求超时|无法访问目标主机|找不到|失败|错误|已断开|媒体已断开|Request timed out|Destination host unreachable|timed out|unreachable|failed|error)',
            flags: 'gi',
            priority: 90,
        },
    ],
};