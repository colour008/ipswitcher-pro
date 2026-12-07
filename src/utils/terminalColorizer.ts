import type { HighlightCategory, RgbColor, TerminalHighlightConfig } from '@/types/terminalHighlight';
import { DEFAULT_TERMINAL_HIGHLIGHT_CONFIG } from '@/data/terminalHighlightConfig';

interface CompiledRule {
    category: HighlightCategory;
    regex: RegExp;
    priority: number;
}

interface Span {
    start: number;
    end: number;
    category: HighlightCategory;
    priority: number;
}

const ANSI_SEQ_RE = /\x1b\[[0-9;]*[a-zA-Z]|\x1b\][^\x07]*(?:\x07|\x1b\\)/g;
const HAS_SGR_RE = /\x1b\[[0-9;]*m/;

let compiledCacheKey = '';
let compiledRules: CompiledRule[] = [];

function getCompiledRules(config: TerminalHighlightConfig): CompiledRule[] {
    const key = JSON.stringify(config.rules);
    if (key === compiledCacheKey) return compiledRules;

    const list: CompiledRule[] = [];
    for (const rule of config.rules) {
        if (!rule.enabled || !rule.pattern.trim()) continue;
        try {
            const baseFlags = rule.flags ?? 'gi';
            const flags = baseFlags.includes('g') ? baseFlags : `${baseFlags}g`;
            list.push({
                category: rule.category,
                regex: new RegExp(rule.pattern, flags),
                priority: rule.priority ?? 50,
            });
        } catch {
            // 忽略无效正则，避免影响终端正常输出
        }
    }
    list.sort((a, b) => b.priority - a.priority);
    compiledCacheKey = key;
    compiledRules = list;
    return compiledRules;
}

function fgEscape(rgb: RgbColor): string {
    return `\x1b[38;2;${rgb[0]};${rgb[1]};${rgb[2]}m`;
}

/**
 * 对单行纯文本应用前景色高亮（不修改背景色）
 */
export function colorizeLine(
    line: string,
    isDark: boolean,
    config: TerminalHighlightConfig = DEFAULT_TERMINAL_HIGHLIGHT_CONFIG,
): string {
    if (!config.enabled) return line;

    const eolMatch = line.match(/(\r?\n)$/);
    const eol = eolMatch ? eolMatch[1] : '';
    const rawBody = eol ? line.slice(0, -eol.length) : line;

    // 保留 Oh My Posh / Clink 等自带 ANSI 着色的行
    if (HAS_SGR_RE.test(rawBody)) return line;

    const plainText = rawBody.replace(ANSI_SEQ_RE, '');
    if (!plainText.trim()) return line;

    const rules = getCompiledRules(config);
    const rawSpans: Span[] = [];

    for (const rule of rules) {
        rule.regex.lastIndex = 0;
        for (const match of plainText.matchAll(rule.regex)) {
            if (match.index === undefined || !match[0]) continue;
            rawSpans.push({
                start: match.index,
                end: match.index + match[0].length,
                category: rule.category,
                priority: rule.priority,
            });
        }
    }

    if (!rawSpans.length) return line;

    // 高优先级优先，过滤重叠区间
    rawSpans.sort((a, b) => b.priority - a.priority || a.start - b.start);
    const accepted: Span[] = [];
    for (const s of rawSpans) {
        const overlaps = accepted.some((item) => s.start < item.end && s.end > item.start);
        if (!overlaps) accepted.push(s);
    }
    accepted.sort((a, b) => a.start - b.start);

    const palette = isDark ? config.darkColors : config.lightColors;
    let out = '';
    let cursor = 0;

    for (const span of accepted) {
        if (span.start > cursor) {
            out += plainText.slice(cursor, span.start);
        }
        const color = palette[span.category];
        // \x1b[39m 仅恢复默认前景色，不触碰背景色
        out += `${fgEscape(color)}${plainText.slice(span.start, span.end)}\x1b[39m`;
        cursor = span.end;
    }

    if (cursor < plainText.length) {
        out += plainText.slice(cursor);
    }

    return out + eol;
}