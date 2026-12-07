<script setup lang="ts">
import type { AdapterInfo } from '@/types';
import AdapterKindIcon from './AdapterKindIcon.vue';
import CompactTooltip from './CompactTooltip.vue';

defineProps<{ adapter: AdapterInfo | null }>();
</script>

<template>
	<div class="adapter-identity">
		<AdapterKindIcon :adapter="adapter" />
		<span class="adapter-identity-name">{{ adapter?.name || '未选择网卡' }}</span>
		<CompactTooltip v-if="adapter?.description" :text="adapter.description">
			<span class="adapter-identity-description">（{{ adapter.description }}）</span>
		</CompactTooltip>
		<slot />
	</div>
</template>

<style scoped>
.adapter-identity {
	display: flex;
	align-items: center;
	gap: 8px;
	min-width: 0;
	color: var(--text-primary);
	font-size: 14px;
	font-weight: 650;
}
.adapter-identity-name,
.adapter-identity-description {
	min-width: 0;
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
}
.adapter-identity-description {
	max-width: 62%;
	color: var(--text-secondary);
	font-size: 12px;
	font-weight: 400;
}
</style>
