<script setup lang="ts">
import { onMounted, onUnmounted, ref, shallowRef, watch } from 'vue';
import { ElMessage } from 'element-plus';
import { Terminal, type ITerminalOptions, type ITheme } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import '@xterm/xterm/css/xterm.css';
import { ptyStart, ptyWrite, ptyResize, ptyStop, ptyHasChild, onPtyOutput, onPtyExit } from '@/api/ipc';
import { useScopedListeners } from '@/composables/useScopedListeners';
import { appConfig } from '@/composables/useStore';
import { colorizeLine } from '@/utils/terminalColorizer';
import { DEFAULT_TERMINAL_HIGHLIGHT_CONFIG } from '@/data/terminalHighlightConfig';

const props = defineProps<{ cursorColor?: string | null; fontSize?: number | null }>();
const emit = defineEmits<{ 'status-change': [status: TermStatus] }>();
const registerListener = useScopedListeners();

type TermStatus = 'ready' | 'running' | 'stopped';
const status = ref<TermStatus>('ready');

const hostRef = ref<HTMLDivElement | null>(null);
const term = shallowRef<Terminal | null>(null);
const fit = shallowRef<FitAddon | null>(null);
const ptyId = ref('');
const alive = ref(false);
let disposed = false;

let resizeObserver: ResizeObserver | null = null;
let themeObserver: MutationObserver | null = null;
let promptStart: ReturnType<Terminal['registerMarker']> | undefined;
let clinkSession = false;
let startupOutput = '';
let restarting = false;
let highlightingAvailable = true;
// 用于跨 chunk 拼接未闭合的 ANSI 控制码
let pendingAnsiChunk = '';

/// 预填到当前 shell 输入行、尚未回车执行的命令
let previewLine = '';
/// 会话尚未就绪时暂存的预填命令，就绪后补发
let pendingPreview = '';
/// 等待 shell 提示符渲染完成后再补发预填命令的定时器
let readyTimer: ReturnType<typeof setTimeout> | null = null;
/// 命令进程存活轮询：查询 shell 是否仍有后代命令进程，判断命令是否结束
let pollTimer: ReturnType<typeof setInterval> | null = null;
let pollDelayTimer: ReturnType<typeof setTimeout> | null = null;
let noChildStreak = 0;
const POLL_INTERVAL_MS = 500;
const STOP_POLL_INTERVAL_MS = 120;
/// 连续多次轮询都无后代进程才判定结束，规避命令派生瞬间的竞态
const NO_CHILD_STREAK = 2;

const darkTheme: ITheme = {
  background: '#16181d',
  foreground: '#e2e8f0',
  cursor: '#4c8dff',
  cursorAccent: '#16181d',
  selectionBackground: 'rgba(76, 141, 255, 0.28)',
  black: '#1a1d22',
  red: '#f87171',
  green: '#4ade80',
  yellow: '#fbbf24',
  blue: '#60a5fa',
  magenta: '#c084fc',
  cyan: '#22d3ee',
  white: '#e2e8f0',
  brightBlack: '#64748b',
  brightRed: '#fca5a5',
  brightGreen: '#86efac',
  brightYellow: '#fde047',
  brightBlue: '#93c5fd',
  brightMagenta: '#d8b4fe',
  brightCyan: '#67e8f9',
  brightWhite: '#ffffff',
};

const lightTheme: ITheme = {
  background: '#e9edf3',
  foreground: '#1e293b',
  cursor: '#2563eb',
  cursorAccent: '#e9edf3',
  selectionBackground: 'rgba(37, 99, 235, 0.18)',
  black: '#1e293b',
  red: '#dc2626',
  green: '#16a34a',
  yellow: '#d97706',
  blue: '#2563eb',
  magenta: '#9333ea',
  cyan: '#0891b2',
  white: '#f8f9fb',
  brightBlack: '#64748b',
  brightRed: '#ef4444',
  brightGreen: '#22c55e',
  brightYellow: '#f59e0b',
  brightBlue: '#3b82f6',
  brightMagenta: '#a855f7',
  brightCyan: '#06b6d4',
  brightWhite: '#ffffff',
};

const currentDark = () => document.documentElement.classList.contains('dark');
function transformPtyOutput(rawData: string): string {
  if (!highlightingAvailable) return rawData;
  const combined = pendingAnsiChunk + rawData;
  pendingAnsiChunk = '';

  const lastEsc = combined.lastIndexOf('\x1b');
  let workStr = combined;
  if (lastEsc !== -1) {
    const tail = combined.slice(lastEsc);
    // 只暂存未完成的控制序列，完整的光标显示指令（如 CSI ?25h）立即交给 xterm。
    if (tail === '\x1b' || /^\x1b\[[0-?]*[ -/]*$/.test(tail)) {
      pendingAnsiChunk = tail;
      workStr = combined.slice(0, lastEsc);
    }
  }

  const isDark = currentDark();
  const parts = workStr.split(/(\r\n|\r|\n)/);
  let out = '';
  for (const [index, part] of parts.entries()) {
    // 保留原始换行及 Clink/ConPTY 的光标定位和重绘指令。
    if (index % 2 !== 0 || /[\x00-\x08\x0b-\x1f\x7f-\x9f]/.test(part)) {
      out += part;
    } else if (part) {
      out += colorizeLine(part, isDark, DEFAULT_TERMINAL_HIGHLIGHT_CONFIG);
    }
  }
  return out;
}

/// 内置字体回退栈：优先 Nerd Font 保证 Oh My Posh 图标/箭头完整，
/// 再回退系统等宽字体、中文字体与符号字体。
const FALLBACK_FONTS = [
  'JetBrainsMono NF',
  'MesloLGS Nerd Font',
  'Maple Mono NF CN',
  'Maple Mono SC NF',
  'Sarasa Mono SC Nerd',
  'CaskaydiaCove NF',
  'FiraCode NF',
  'Hack NF',
  'Consolas',
  'Cascadia Mono',
  'Cascadia Code',
  'Microsoft YaHei Mono',
  'Microsoft YaHei',
  'Segoe UI Symbol',
  'monospace',
];

function fontFamily(): string {
  const chosen = appConfig.value.terminal_font?.trim();
  const stack = chosen ? [chosen, ...FALLBACK_FONTS] : FALLBACK_FONTS;
  return stack
      .map((font) => (/["\\]/.test(font) ? font : /\s/.test(font) ? `"${font}"` : font))
      .join(', ');
}

type CursorStyle = 'block' | 'bar' | 'underline';

function cursorStyle(): CursorStyle {
  const s = appConfig.value.terminal_cursor_style;
  return s === 'bar' || s === 'underline' ? s : 'block';
}

function cursorBlink(): boolean {
  const b = appConfig.value.terminal_cursor_blink;
  return b === null || b === undefined ? true : b;
}

function fontSize(): number {
  const points = props.fontSize ?? appConfig.value.terminal_font_size ?? 12;
  const clampedPoints = Number.isFinite(points) ? Math.min(24, Math.max(10, Math.round(points))) : 12;
  return Math.round(clampedPoints * 4 / 3);
}

function cursorColor(): string | undefined {
  return (props.cursorColor ?? appConfig.value.terminal_cursor_color)?.trim() || undefined;
}

function applyTheme() {
  const base = currentDark() ? darkTheme : lightTheme;
  const theme = { ...base, cursor: cursorColor() ?? base.cursor };
  if (term.value) term.value.options.theme = theme;
  if (hostRef.value) hostRef.value.style.background = base.background;
}

async function ensureSession() {
  if (alive.value || disposed) return;
  const sessionId = crypto.randomUUID();
  ptyId.value = sessionId;
  const cols = term.value?.cols ?? 80;
  const rows = term.value?.rows ?? 24;
  await ptyStart(sessionId, cols, rows);
  if (disposed) {
    await ptyStop(sessionId);
    return;
  }
  alive.value = true;
  if (term.value && (term.value.cols !== cols || term.value.rows !== rows)) {
    void ptyResize(ptyId.value, term.value.cols, term.value.rows);
  }
  if (pendingPreview) {
    if (readyTimer) clearTimeout(readyTimer);
    readyTimer = setTimeout(flushPendingPreview, 350);
  }
}

function flushPendingPreview() {
  readyTimer = null;
  if (!pendingPreview || !alive.value || status.value !== 'ready') return;
  const line = pendingPreview;
  pendingPreview = '';
  void ptyWrite(ptyId.value, line);
  previewLine = line;
}

function fitVisibleTerminal() {
  const el = hostRef.value;
  if (el?.clientWidth && el.clientHeight) {
    fit.value?.fit();
  }
}

function focusTerminalOnClick(event: MouseEvent) {
  const t = term.value;
  if (!t || t.hasSelection()) return;
  if (event.target instanceof Element && event.target.closest('.scrollbar, a')) return;
  t.scrollToBottom();
  t.focus();
}

function clearOutput() {
  const t = term.value;
  if (!t || restarting || status.value !== 'ready') return;
  if (alive.value && clinkSession) {
    // 由 Clink 同步清屏和重绘输入行，保留它记录的光标坐标。
    void ptyWrite(ptyId.value, '\x0c');
    t.focus();
    return;
  }
  pendingAnsiChunk = '';
  const buffer = t.buffer.active;
  if (buffer.type !== 'normal') return;
  t.clearSelection();

  const cursor = buffer.cursorY;
  let first = cursor;
  const marker = promptStart;
  if (marker && !marker.isDisposed) {
    first = Math.max(0, Math.min(cursor, marker.line - buffer.baseY));
  } else {
    while (first > 0) {
      const line = buffer.getLine(buffer.baseY + first);
      const previous = buffer.getLine(buffer.baseY + first - 1);
      if (!line?.isWrapped) {
        let hasPromptSegment = false;
        for (let col = 0; previous && col < previous.length; col++) {
          const cell = previous.getCell(col);
          if (cell && !cell.isBgDefault() && cell.getChars().trim()) {
            hasPromptSegment = true;
            break;
          }
        }
        if (!hasPromptSegment) break;
      }
      first--;
    }
  }

  // 卷起 first 行以上的历史，使当前提示符/输入行上移到视口顶部；
  // 再用 3J 清空回滚缓冲，避免上滚残留；当前提示符行与已输入内容原样保留。
  const scrollUp = first ? `\x1b[${first}S` : '';
  const move = `\x1b[${cursor - first + 1};${buffer.cursorX + 1}H`;
  t.write(scrollUp + move + '\x1b[3J', () => {
    if (marker && promptStart === marker) {
      marker.dispose();
      promptStart = t.registerMarker(-(cursor - first));
    }
    t.scrollToBottom();
  });
  t.focus();
}

function setupTerminal() {
  const el = hostRef.value;
  if (!el) return;
  const options: ITerminalOptions = {
    fontFamily: fontFamily(),
    fontSize: fontSize(),
    lineHeight: 1.05,
    scrollback: 5000,
    cursorBlink: cursorBlink(),
    cursorStyle: cursorStyle(),
    cursorInactiveStyle: cursorStyle(),
    cursorWidth: 2,
    convertEol: true,
    allowTransparency: true,
    theme: currentDark() ? darkTheme : lightTheme,
  };
  const t = new Terminal(options);
  const addon = new FitAddon();
  t.loadAddon(addon);
  t.open(el);
  term.value = t;
  fit.value = addon;
  fitVisibleTerminal();

  for (const code of [133, 633]) {
    t.parser.registerOscHandler(code, (data) => {
      const kind = data.split(';', 1)[0];
      if (kind === 'A' || kind === 'C' || kind === 'D') {
        promptStart?.dispose();
        promptStart = kind === 'A' ? t.registerMarker() : undefined;
        // 命令执行结束、shell 回到提示符（A=提示符开始 / C=命令结束 / D=提示符结束）
        if (kind === 'A' && status.value !== 'ready') finishRunning();
      }
      return false;
    });
  }

  t.attachCustomKeyEventHandler((event) => {
    if (event.type === 'keydown' && event.key === 'Enter' && event.repeat) {
      event.preventDefault();
      return false;
    }
    return true;
  });

  t.onData((data) => {
    if (!alive.value) return;
    if (data.includes('\r') && status.value === 'ready') {
      previewLine = '';
      setStatus('running');
      startPolling();
    } else if (data === '\x03' && status.value === 'running') {
      markStopped();
    }
    void ptyWrite(ptyId.value, data);
  });

  t.onResize(({ cols, rows }) => {
    if (alive.value) void ptyResize(ptyId.value, cols, rows);
  });

  resizeObserver = new ResizeObserver(fitVisibleTerminal);
  resizeObserver.observe(el);

  themeObserver = new MutationObserver(applyTheme);
  themeObserver.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ['class'],
  });

  applyTheme();
}

watch(
    () => appConfig.value.terminal_font,
    () => {
      if (!term.value || !fit.value) return;
      term.value.options.fontFamily = fontFamily();
      fitVisibleTerminal();
    },
);

watch(() => fontSize(), (size) => {
  if (!term.value) return;
  term.value.options.fontSize = size;
  fitVisibleTerminal();
});

watch(
    () => [
      appConfig.value.terminal_cursor_style,
      appConfig.value.terminal_cursor_blink,
      cursorColor(),
    ],
    () => {
      if (!term.value) return;
      term.value.options.cursorStyle = cursorStyle();
      term.value.options.cursorInactiveStyle = cursorStyle();
      term.value.options.cursorBlink = cursorBlink();
      applyTheme();
    },
);

async function init() {
  setupTerminal();
  await registerListener(
      onPtyOutput((p) => {
        if (p.pty_id !== ptyId.value || !term.value) return;
        if (!clinkSession && startupOutput.length < 2048) {
          startupOutput = (startupOutput + p.data).slice(0, 2048);
          clinkSession = /Clink v\d/i.test(startupOutput);
        }
        let outputToWrite = p.data;
        try {
          outputToWrite = transformPtyOutput(p.data);
        } catch (error) {
          highlightingAvailable = false;
          pendingAnsiChunk = '';
          console.warn('终端输出着色已停用，回退原始输出：', error);
        }
        term.value.write(outputToWrite);
      }),
  );
  await registerListener(
      onPtyExit((p) => {
        if (p.pty_id !== ptyId.value) return;
        alive.value = false;
        stopPolling();
        setStatus('ready');
        void ptyStop(p.pty_id);
      }),
  );
  await ensureSession().catch((e) => {
    if (!disposed) ElMessage.error(`终端启动失败：${e}`);
  });
}

function stopPolling() {
  if (pollTimer) { clearInterval(pollTimer); pollTimer = null; }
  if (pollDelayTimer) { clearTimeout(pollDelayTimer); pollDelayTimer = null; }
  noChildStreak = 0;
}

function startPolling(waitingForStop = false) {
  stopPolling();
  if (waitingForStop) {
    pollTimer = setInterval(pollCommandProcess, STOP_POLL_INTERVAL_MS);
    return;
  }
  // 留一点宽限，等 shell 派生命令子进程，避免首次轮询漏判
  pollDelayTimer = setTimeout(() => {
    pollDelayTimer = null;
    pollTimer = setInterval(pollCommandProcess, POLL_INTERVAL_MS);
  }, 400);
}

async function pollCommandProcess() {
  if (status.value === 'ready') return;
  const sessionId = ptyId.value;
  const activeTimer = pollTimer;
  let hasChild = false;
  try {
    hasChild = await ptyHasChild(sessionId);
  } catch {
    return; // 查询异常时保守保持执行中，不贸然判定结束
  }
  if (pollTimer !== activeTimer || ptyId.value !== sessionId) return;
  if (hasChild) {
    noChildStreak = 0;
    return;
  }
  noChildStreak += 1;
  if (noChildStreak >= NO_CHILD_STREAK) finishRunning();
}

function setStatus(s: TermStatus) {
  status.value = s;
  emit('status-change', s);
}

/// 命令执行结束、shell 回到提示符：直接回到“已就绪”
function finishRunning() {
  stopPolling();
  setStatus('ready');
  if (pendingPreview) {
    if (readyTimer) clearTimeout(readyTimer);
    readyTimer = setTimeout(flushPendingPreview, 350);
  }
}

/// 中断期间继续观察进程，等命令退出后再允许清屏和预填。
function markStopped() {
  setStatus('stopped');
  startPolling(true);
}

function clearLineInput() {
  if (!alive.value) return;
  const backspaces = previewLine ? '\x7f'.repeat(previewLine.length + 1) : '';
  previewLine = '';
  void ptyWrite(ptyId.value, `\u0015\u000b${backspaces}`);
}

defineExpose({
  runCommand(line: string) {
    const trimmed = line.trim();
    if (!trimmed || !alive.value || status.value !== 'ready') return;
    pendingPreview = '';
    setStatus('running');
    startPolling();
    // 输入行已是目标预填命令：等价于在终端里直接按回车，不再清行重写，
    // 避免清空输出后光标/输入行状态错位导致残留命令被二次写入。
    if (previewLine === trimmed) {
      previewLine = '';
      void ptyWrite(ptyId.value, '\r');
      return;
    }
    // 兜底：输入行内容与目标不一致时，清掉旧输入再写入并回车。
    clearLineInput();
    void ptyWrite(ptyId.value, trimmed + '\r');
  },
  /// 中断当前正在运行的命令：发送 Ctrl+C 结束前台进程，保留终端会话
  interrupt() {
    if (!alive.value || status.value !== 'running') return;
    void ptyWrite(ptyId.value, '\x03');
    markStopped();
  },
  previewCommand(line: string) {
    const trimmed = line.trim();
    if (!alive.value || status.value !== 'ready') {
      pendingPreview = trimmed;
      return;
    }
    pendingPreview = '';
    clearLineInput();
    previewLine = trimmed;
    if (trimmed) void ptyWrite(ptyId.value, trimmed);
  },
  async restart() {
    if (restarting) return;
    restarting = true;
    try {
      if (alive.value) {
        alive.value = false;
        await ptyStop(ptyId.value);
      }
      promptStart?.dispose();
      promptStart = undefined;
      clinkSession = false;
      startupOutput = '';
      pendingAnsiChunk = '';
      previewLine = '';
      pendingPreview = '';
      if (readyTimer) { clearTimeout(readyTimer); readyTimer = null; }
      stopPolling();
      setStatus('ready');
      term.value?.reset();
      await ensureSession();
      term.value?.focus();
    } catch (e) {
      ElMessage.error(`终端重启失败：${e}`);
    } finally {
      restarting = false;
    }
  },
  clear: clearOutput,
  focus() {
    term.value?.focus();
  },
});

onMounted(() => void init());

onUnmounted(() => {
  disposed = true;
  resizeObserver?.disconnect();
  themeObserver?.disconnect();
  if (readyTimer) clearTimeout(readyTimer);
  stopPolling();
  if (alive.value) void ptyStop(ptyId.value);
  term.value?.dispose();
  term.value = null;
  fit.value = null;
});
</script>

<template>
  <div ref="hostRef" class="term-host" @click="focusTerminalOnClick"></div>
</template>

<style scoped>
.term-host {
  position: relative;
  flex: 1;
  width: 100%;
  height: 100%;
  min-height: 0;
  overflow: hidden;
}

.term-host :deep(.xterm) {
  padding: 8px 0 8px 12px;
  height: 100%;
  box-sizing: border-box;
  background-color: transparent;
}

/* 隐藏浏览器/WebView2 原生滚动条，由右侧悬浮滑块接管 */
.term-host :deep(.xterm-viewport) {
  background-color: transparent !important;
  overflow-y: hidden !important;
  scrollbar-width: none !important;
  -ms-overflow-style: none !important;
}
/* xterm 的实际滚动条由 scrollable-element 绘制，保留整条轨道的点击区域。 */
.term-host :deep(.xterm-scrollable-element > .scrollbar.vertical) {
  width: 8px !important;
  right: 0 !important;
  background: transparent !important;
}
.term-host :deep(.xterm-scrollable-element > .scrollbar.vertical > .slider) {
  left: 2px !important;
  width: 4px !important;
  border-radius: 999px !important;
  background: rgba(100, 116, 139, 0.42) !important;
  box-shadow: none !important;
}
.term-host :deep(.xterm-scrollable-element > .scrollbar.vertical:hover > .slider) {
  background: rgba(71, 85, 105, 0.66) !important;
}
:global(html.dark) .term-host :deep(.xterm-scrollable-element > .scrollbar.vertical > .slider) {
  background: rgba(148, 163, 184, 0.4) !important;
}
:global(html.dark) .term-host :deep(.xterm-scrollable-element > .scrollbar.vertical:hover > .slider) {
  background: rgba(203, 213, 225, 0.65) !important;
}

.term-host :deep(.xterm-viewport)::-webkit-scrollbar,
.term-host :deep(.xterm-viewport)::-webkit-scrollbar-track,
.term-host :deep(.xterm-viewport)::-webkit-scrollbar-thumb,
.term-host :deep(.xterm-viewport)::-webkit-scrollbar-corner {
  width: 0 !important;
  height: 0 !important;
  display: none !important;
  background: transparent !important;
}

/* 光标位置微调 */
.term-host :deep(.xterm-rows .xterm-cursor:is(.xterm-cursor-bar, .xterm-cursor-block, .xterm-cursor-outline)) {
  height: calc(100% - 4px);
  margin-block: 2px;
  line-height: calc(1lh - 4px);
}
/* 竖线光标与命令末字符之间留出一点水平间隙 */
.term-host :deep(.xterm-rows .xterm-cursor.xterm-cursor-bar) {
  margin-inline-start: 4px;
}
.term-host :deep(.xterm-rows .xterm-cursor.xterm-cursor-underline) {
  box-sizing: content-box;
  height: calc(100% - 2px) !important;
  border-bottom-width: 2px !important;
  padding-inline: 2px;
  margin-inline: -2px;
}
</style>
