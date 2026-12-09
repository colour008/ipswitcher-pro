<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Cpu } from '@element-plus/icons-vue';
import { getSystemStatus } from '@/api/ipc';
import type { DiskUsage, SystemStatus } from '@/types';

/// 网络监控关闭时，卡片向下扩展占满剩余空间
const props = defineProps<{ expand?: boolean; active?: boolean; animate?: boolean }>();

const status = ref<SystemStatus | null>(null);
let timer: number | undefined;

async function refresh() {
  if (props.active === false) return;
  try {
    status.value = await getSystemStatus();
  } catch {
    // 采样失败保持上一次快照，不清空界面
  }
}

function stopTimer() {
  if (timer != null) {
    window.clearInterval(timer);
    timer = undefined;
  }
}

function startTimer() {
  stopTimer();
  timer = window.setInterval(refresh, 2000);
}

function fmtBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let v = bytes;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
}

function pct(used: number, total: number): number {
  if (!total) return 0;
  return Math.min(100, Math.round((used / total) * 100));
}

/// 语义色：≥90 红，≥70 黄，否则绿
function toneClass(value: number): string {
  if (value >= 90) return 'danger';
  if (value >= 70) return 'warning';
  return '';
}

const memPct = () => pct(status.value?.mem_used ?? 0, status.value?.mem_total ?? 0);
const cpuPct = () => Math.round(Math.min(100, Math.max(0, status.value?.cpu_usage ?? 0)));
const gpuPct = () => Math.round(Math.min(100, Math.max(0, status.value?.gpu_usage ?? 0)));
const diskPct = (d: DiskUsage) => pct(d.used, d.total);

// 圆环几何参数
const R = 26;
const CIRC = 2 * Math.PI * R;
function ringOffset(value: number): number {
  const p = Math.min(100, Math.max(0, value));
  return CIRC * (1 - p / 100);
}

const motionActive = computed(() => props.animate && props.active !== false);
const diskMarquee = ref<HTMLElement | null>(null);
const diskTrack = ref<HTMLElement | null>(null);
const diskOverflow = ref(false);
const diskScrolling = computed(() => props.active !== false && diskOverflow.value);

watch([diskMarquee, diskTrack], ([marquee, track], _, onCleanup) => {
  const content = track?.firstElementChild;
  if (!marquee || !content) {
    diskOverflow.value = false;
    return;
  }
  const observer = new ResizeObserver(() => {
    // 只量第一组，避免滚动所用的副本影响判断。
    diskOverflow.value = content.getBoundingClientRect().width > marquee.clientWidth + 1;
  });
  observer.observe(marquee);
  observer.observe(content);
  onCleanup(() => observer.disconnect());
}, { flush: 'post' });

/// 表盘副标题（CPU / GPU 型号、内存用量）是否溢出本格宽度，溢出才循环滚动
const cpuSub = ref<HTMLElement | null>(null);
const gpuSub = ref<HTMLElement | null>(null);
const memSub = ref<HTMLElement | null>(null);
const cpuOverflow = ref(false);
const gpuOverflow = ref(false);
const memOverflow = ref(false);

function hasOverflow(container: HTMLElement | null) {
  const text = container?.querySelector<HTMLElement>('.sub-text');
  return !!(container && text && text.scrollWidth > container.clientWidth + 1);
}

watch([cpuSub, gpuSub, memSub], ([cpu, gpu, mem], _, onCleanup) => {
  const items = [[cpu, cpuOverflow], [gpu, gpuOverflow], [mem, memOverflow]] as const;
  const observer = new ResizeObserver(() => {
    for (const [container, overflow] of items) {
      if (container) overflow.value = hasOverflow(container);
    }
  });
  for (const [container] of items) {
    if (!container) continue;
    observer.observe(container);
  }
  onCleanup(() => observer.disconnect());
}, { flush: 'post' });

onMounted(() => {
  if (props.active !== false) {
    void refresh();
    startTimer();
  }
});

onBeforeUnmount(stopTimer);

watch(() => props.active, (active) => {
  if (active !== false) {
    void refresh();
    startTimer();
  } else {
    stopTimer();
  }
});
</script>

<template>
  <section class="sys-status" :class="{ 'is-expanded': props.expand, 'has-motion': motionActive }">
    <header class="sys-head">
      <span class="sys-title">
        本机状态<template v-if="status?.host_name">（{{ status.host_name }}）</template>
      </span>
      <span class="sys-live" title="每 2 秒刷新">
        <span class="sys-live__dot" />
        LIVE
      </span>
    </header>

    <div v-if="status" class="sys-body">
      <!-- 系统 -->
      <div class="metric-row sys-os">
        <span class="metric-icon icon-os">
          <svg v-if="status.os_family === 'win11'" viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
            <rect x="1.2" y="1.2" width="5.6" height="5.6" rx="1.4" fill="currentColor" />
            <rect x="8.8" y="1.2" width="6" height="6" rx="1.6" fill="currentColor" />
            <rect x="1.2" y="8.8" width="6" height="6" rx="1.6" fill="currentColor" />
            <rect x="8.8" y="8.8" width="5.6" height="5.6" rx="1.4" fill="currentColor" />
          </svg>
          <svg v-else viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
            <rect x="1.5" y="1.5" width="5.5" height="5.5" rx="0.8" fill="currentColor" />
            <rect x="9" y="1.5" width="5.5" height="5.5" rx="0.8" fill="currentColor" />
            <rect x="1.5" y="9" width="5.5" height="5.5" rx="0.8" fill="currentColor" />
            <rect x="9" y="9" width="5.5" height="5.5" rx="0.8" fill="currentColor" />
          </svg>
        </span>
        <span class="metric-label">系统</span>
        <span class="metric-value" :title="status.os_name">{{ status.os_name || '—' }}</span>
      </div>

      <!-- CPU / 内存 环形表盘 -->
      <div class="gauges">
        <div class="gauge">
          <div class="gauge-ring">
            <svg viewBox="0 0 64 64" width="64" height="64" aria-hidden="true">
              <circle class="ring-track" :cx="32" :cy="32" :r="R" />
              <circle
                class="ring-value"
                :class="toneClass(cpuPct())"
                :cx="32" :cy="32" :r="R"
                :stroke-dasharray="CIRC"
                :stroke-dashoffset="ringOffset(cpuPct())"
                transform="rotate(-90 32 32)"
              />
            </svg>
            <span class="gauge-center">{{ cpuPct() }}%</span>
          </div>
          <div class="gauge-caption">
            <span class="caption-head">
              <span class="metric-icon icon-cpu"><el-icon><Cpu /></el-icon></span>
              <span class="gauge-label">CPU</span>
            </span>
            <div
              ref="cpuSub"
              class="gauge-sub"
              :class="{ 'is-scroll': cpuOverflow }"
              :title="status.cpu_name"
              :tabindex="motionActive && cpuOverflow ? 0 : undefined">
              <div class="sub-track">
                <span class="sub-text">{{ status.cpu_name || '—' }}</span>
                <span v-if="motionActive && cpuOverflow" class="sub-text" aria-hidden="true">{{ status.cpu_name || '—' }}</span>
              </div>
            </div>
          </div>
        </div>

        <div class="gauge">
          <div class="gauge-ring">
            <svg viewBox="0 0 64 64" width="64" height="64" aria-hidden="true">
              <circle class="ring-track" :cx="32" :cy="32" :r="R" />
              <circle
                class="ring-value"
                :class="toneClass(gpuPct())"
                :cx="32" :cy="32" :r="R"
                :stroke-dasharray="CIRC"
                :stroke-dashoffset="ringOffset(gpuPct())"
                transform="rotate(-90 32 32)"
              />
            </svg>
            <span class="gauge-center">{{ gpuPct() }}%</span>
          </div>
          <div class="gauge-caption">
            <span class="caption-head">
              <span class="metric-icon icon-gpu">
                <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
                  <rect x="3" y="3" width="10" height="10" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.3" />
                  <rect x="6" y="6" width="4" height="4" rx="0.8" fill="currentColor" />
                  <line x1="5" y1="1.5" x2="5" y2="3" stroke="currentColor" stroke-width="1" />
                  <line x1="8" y1="1.5" x2="8" y2="3" stroke="currentColor" stroke-width="1" />
                  <line x1="11" y1="1.5" x2="11" y2="3" stroke="currentColor" stroke-width="1" />
                  <line x1="5" y1="13" x2="5" y2="14.5" stroke="currentColor" stroke-width="1" />
                  <line x1="8" y1="13" x2="8" y2="14.5" stroke="currentColor" stroke-width="1" />
                  <line x1="11" y1="13" x2="11" y2="14.5" stroke="currentColor" stroke-width="1" />
                </svg>
              </span>
              <span class="gauge-label">GPU</span>
            </span>
            <div
              ref="gpuSub"
              class="gauge-sub"
              :class="{ 'is-scroll': gpuOverflow }"
              :title="status.gpu_name"
              :tabindex="motionActive && gpuOverflow ? 0 : undefined">
              <div class="sub-track">
                <span class="sub-text">{{ status.gpu_name || '—' }}</span>
                <span v-if="motionActive && gpuOverflow" class="sub-text" aria-hidden="true">{{ status.gpu_name || '—' }}</span>
              </div>
            </div>
          </div>
        </div>

        <div class="gauge">
          <div class="gauge-ring">
            <svg viewBox="0 0 64 64" width="64" height="64" aria-hidden="true">
              <circle class="ring-track" :cx="32" :cy="32" :r="R" />
              <circle
                class="ring-value"
                :class="toneClass(memPct())"
                :cx="32" :cy="32" :r="R"
                :stroke-dasharray="CIRC"
                :stroke-dashoffset="ringOffset(memPct())"
                transform="rotate(-90 32 32)"
              />
            </svg>
            <span class="gauge-center">{{ memPct() }}%</span>
          </div>
          <div class="gauge-caption">
            <span class="caption-head">
              <span class="metric-icon icon-mem">
                <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
                  <rect x="1.5" y="4" width="13" height="8" rx="1.2" fill="none" stroke="currentColor" stroke-width="1.3" />
                  <line x1="5" y1="4" x2="5" y2="12" stroke="currentColor" stroke-width="1" />
                  <line x1="8" y1="4" x2="8" y2="12" stroke="currentColor" stroke-width="1" />
                  <line x1="11" y1="4" x2="11" y2="12" stroke="currentColor" stroke-width="1" />
                </svg>
              </span>
              <span class="gauge-label">内存</span>
            </span>
            <div ref="memSub" class="gauge-sub" :class="{ 'is-scroll': memOverflow }" :tabindex="motionActive && memOverflow ? 0 : undefined">
              <div class="sub-track">
                <span class="sub-text">{{ fmtBytes(status.mem_used) }} / {{ fmtBytes(status.mem_total) }}</span>
                <span v-if="motionActive && memOverflow" class="sub-text" aria-hidden="true">{{ fmtBytes(status.mem_used) }} / {{ fmtBytes(status.mem_total) }}</span>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- 磁盘：单行，溢出时循环滚动 -->
      <div class="metric-row sys-disk">
        <span class="metric-icon icon-disk">
          <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
            <rect x="1.5" y="3.5" width="13" height="9" rx="1.4" fill="none" stroke="currentColor" stroke-width="1.3" />
            <circle cx="4.6" cy="8" r="1.25" fill="currentColor" />
            <line x1="8" y1="6.5" x2="13" y2="6.5" stroke="currentColor" stroke-width="1" />
            <line x1="8" y1="9.5" x2="13" y2="9.5" stroke="currentColor" stroke-width="1" />
          </svg>
        </span>
        <span class="metric-label">磁盘</span>
        <div ref="diskMarquee" class="disk-marquee" :class="{ 'is-scrolling': diskScrolling }"
             :tabindex="diskOverflow ? 0 : undefined" role="region" aria-label="磁盘使用情况">
          <div ref="diskTrack" class="disk-track">
            <div v-for="copy in (diskScrolling ? [0, 1] : [0])" :key="copy" class="disk-group" :aria-hidden="copy === 1">
              <div
                v-for="d in status.disks"
                :key="`${copy}-${d.name}`"
                class="disk-item"
              >
                <span class="disk-name">{{ d.name }}</span>
                <span class="disk-size">{{ fmtBytes(d.used) }} / {{ fmtBytes(d.total) }}</span>
                <span class="disk-pct" :class="toneClass(diskPct(d))">{{ diskPct(d) }}%</span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
    <div v-else class="sys-placeholder">正在采集系统指标…</div>
  </section>
</template>

<style scoped>
.sys-status {
  flex: none;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  border-radius: var(--radius);
  background: var(--panel-glass);
}

.sys-status.is-expanded {
  flex: 1;
}

.sys-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.sys-title {
  min-width: 0;
  font-size: 13px;
  font-weight: 650;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sys-live {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.08em;
  color: var(--text-secondary);
}

.sys-live__dot {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--success);
}

.sys-body {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}

.metric-row {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.metric-icon {
  flex: none;
  display: inline-flex;
  align-items: center;
}

.metric-icon :deep(.el-icon) {
  font-size: 15px;
}

.metric-label {
  flex: none;
  font-size: 11px;
  color: var(--text-secondary);
}

.metric-value {
  flex: 1;
  min-width: 0;
  text-align: right;
  font-size: 11px;
  font-weight: 500;
  color: var(--text-secondary);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

/* 图标分色 */
.icon-os {
  color: #0f6cbd;
}

.icon-cpu {
  color: #7c3aed;
}

.icon-gpu {
  color: #db2777;
}

.icon-mem {
  color: #0891b2;
}

.icon-disk {
  color: #ea580c;
}

:global(html.dark) .icon-os {
  color: #4cc2ff;
}

:global(html.dark) .icon-cpu {
  color: #a78bfa;
}

:global(html.dark) .icon-gpu {
  color: #f472b6;
}

:global(html.dark) .icon-mem {
  color: #22d3ee;
}

:global(html.dark) .icon-disk {
  color: #fb923c;
}

/* 环形表盘 */
.gauges {
  display: flex;
  gap: 10px;
  padding: 2px 0;
}

.gauge {
  flex: 1 1 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.gauge-ring {
  position: relative;
  width: 64px;
  height: 64px;
}

.gauge-ring svg {
  display: block;
}

.ring-track {
  fill: none;
  stroke: var(--list-hover-bg);
  stroke-width: 5;
}

html:not(.dark) .ring-track {
  stroke: color-mix(in srgb, var(--list-hover-bg), var(--panel-border) 45%);
}

.ring-value {
  fill: none;
  stroke: var(--success);
  stroke-width: 5;
  stroke-linecap: round;
}
.has-motion .ring-value {
  transition: stroke-dashoffset 0.24s ease-out, stroke 0.2s ease;
}

.ring-value.warning {
  stroke: #d97706;
}

.ring-value.danger {
  stroke: var(--danger);
}

html.dark .ring-value.warning {
  stroke: #fbbf24;
}

.gauge-center {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 13px;
  font-weight: 650;
  color: var(--text-primary);
  font-variant-numeric: tabular-nums;
}

.gauge-caption {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 3px;
  width: 100%;
  min-width: 0;
  font-size: 11px;
  color: var(--text-secondary);
}

.caption-head {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}

.gauge-label {
  flex: none;
}

.gauge-sub {
  width: 100%;
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-align: center;
  font-size: 10px;
  font-variant-numeric: tabular-nums;
}

.sub-track {
  display: block;
}

.sub-text {
  display: block;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.sub-text[aria-hidden="true"] {
  display: none;
}

.has-motion .gauge-sub.is-scroll:is(:hover, :focus-visible) .sub-track {
  display: inline-flex;
  width: max-content;
  animation: sub-scroll 10s linear infinite;
}

.has-motion .gauge-sub.is-scroll:is(:hover, :focus-visible) .sub-text {
  display: block;
  margin-right: 12px;
}

@keyframes sub-scroll {
  to {
    transform: translateX(-50%);
  }
}

/* 磁盘单行滚动 */
.sys-disk {
  gap: 6px;
}

.disk-marquee {
  flex: 1;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
}

.disk-track {
  --disk-gap: 18px;
  display: inline-flex;
  width: max-content;
  gap: var(--disk-gap);
}

.disk-group {
  display: flex;
  flex: none;
  gap: var(--disk-gap);
}

.disk-group[aria-hidden="true"] {
  display: none;
}

@media (prefers-reduced-motion: no-preference) {
  .disk-marquee.is-scrolling {
    overflow: clip;
  }

  .disk-marquee.is-scrolling .disk-group[aria-hidden="true"] {
    display: flex;
  }

  .disk-marquee.is-scrolling .disk-track {
    animation: disk-scroll 18s linear infinite;
  }
}

.disk-item {
  display: inline-flex;
  align-items: baseline;
  gap: 5px;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}

.disk-name {
  font-size: 11px;
  font-weight: 600;
  color: var(--text-primary);
}

.disk-size {
  font-size: 11px;
  color: var(--text-secondary);
}

.disk-pct {
  font-size: 11px;
  font-weight: 550;
  color: var(--success);
}

.disk-pct.warning {
  color: #d97706;
}

.disk-pct.danger {
  color: var(--danger);
}

:global(html.dark) .disk-pct.warning {
  color: #fbbf24;
}

@keyframes disk-scroll {
  to {
    transform: translateX(calc(-50% - var(--disk-gap) / 2));
  }
}

.sys-placeholder {
  padding: 2px 0 6px;
  font-size: 11px;
  color: var(--text-secondary);
}
</style>
