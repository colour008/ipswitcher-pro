<script setup lang="ts">
import { computed } from 'vue';
import type { AdapterInfo } from '@/types';

const props = defineProps<{ adapter: AdapterInfo | null }>();
const connected = computed(() => props.adapter?.status === 'connected' && props.adapter.ipv4.length > 0);
</script>

<template>
	<span v-if="adapter" class="adapter-status" :class="{ connected }">
		{{ connected ? 'IPv4 已连接' : adapter.status === 'connected' ? '无 IPv4 地址' : '未连接' }}
	</span>
</template>

<style scoped>
.adapter-status {
	flex: none;
	margin-inline-start: auto;
	padding: 3px 9px;
	border-radius: 999px;
	font-size: 11px;
	font-weight: 500;
	white-space: nowrap;
	color: var(--text-secondary);
	background: color-mix(in srgb, var(--text-secondary) 10%, transparent);
}
.adapter-status.connected {
	color: var(--success);
	background: color-mix(in srgb, var(--success) 13%, transparent);
}
</style>
