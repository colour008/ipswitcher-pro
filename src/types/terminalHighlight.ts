export type HighlightCategory =
    | 'section'   // 章节 / 适配器标题
    | 'key'       // 配置项键名（如 IPv4 地址、默认网关）
    | 'ip'        // IPv4 / IPv6 地址
    | 'mac'       // MAC / 物理地址
    | 'statusOk'  // 正常 / 已启用 / 是 / 通畅 / 响应延迟
    | 'statusWarn'// 警告 / 混合 / 自动 / 否 / 等待
    | 'statusErr' // 失败 / 超时 / 不可达 / 已断开
    | 'tag'       // 括号状态（如 首选）与协议/端口
    | 'muted';    // 对齐点号（.....）等弱化文本

export type RgbColor = [number, number, number];

export interface HighlightRuleItem {
    id: string;
    label: string;
    enabled: boolean;
    category: HighlightCategory;
    /** 正则表达式字符串（不含外层斜杠） */
    pattern: string;
    /** 正则标志，默认 'gi' */
    flags?: string;
    /** 优先级，数字越大越先匹配 */
    priority?: number;
}

export interface TerminalHighlightConfig {
    enabled: boolean;
    darkColors: Record<HighlightCategory, RgbColor>;
    lightColors: Record<HighlightCategory, RgbColor>;
    rules: HighlightRuleItem[];
}