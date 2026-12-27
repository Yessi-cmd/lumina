<script setup lang="ts">
import { ref, shallowRef, watch } from "vue";
import { growth, type GrowthReport, type Impact } from "../../api/growth";
import { useGameDataStore } from "../../stores/gameData";
import StatsTable from "./StatsTable.vue";
const props = defineProps<{ report: GrowthReport; queue: number; lane: string }>();
const gd = useGameDataStore();
const impact = shallowRef<Impact>();
const busy = ref(false);
const error = ref("");
const retry = ref(0);
const kinds = { hero: "使用", enemy: "对位", item: "结算装备" };
const sample = () => props.report.games.slice(0, 50).map(g => g.id).join(",");
watch([() => props.queue, () => props.lane, sample, retry], async (_, __, cleanup) => {
  let current = true;
  cleanup(() => { current = false; });
  busy.value = true;
  error.value = "";
  impact.value = undefined;
  try {
    const data = await growth.changes(props.queue, props.lane);
    if (current) impact.value = data;
  } catch (e) {
    if (current) error.value = String(e);
  } finally {
    if (current) busy.value = false;
  }
}, { immediate: true });
</script>
<template>
  <section class="space-y-4">
    <article class="card space-y-3 p-4">
      <h3>版本数据改动 <span v-if="impact" class="ml-2 text-amber-200">{{ impact.from }} → {{ impact.to }}</span></h3>
      <p class="hint">对比 Riot Data Dragon 最近两个不同小版本的基础属性、技能冷却与消耗、装备价格和部分属性。未覆盖全部改动，国服上线时间可能不同。</p>
      <div v-if="busy" class="hint" role="status">正在读取两版英雄与装备数据…</div>
      <p v-else-if="error" role="alert" class="text-xs text-amber-300">{{ error }} <button class="btn btn-ghost" @click="retry++">重试</button></p>
      <template v-else-if="impact">
        <p v-if="impact.stale" role="alert" class="text-xs text-amber-300">
          刷新失败，正在显示上次缓存的版本数据。
          <button class="btn btn-ghost" @click="retry++">重试</button>
        </p>
        <p class="text-xs">最近 {{ impact.sample }} 场中，{{ impact.covered }} 场使用或遇到有改动的英雄，或带有改动装备。</p>
        <div v-for="r in impact.rows" :key="r.kind + r.id" class="flex items-start gap-3 border-t border-white/8 pt-3">
          <img class="size-9 rounded-lg" :src="r.kind === 'item' ? gd.itemIcon(r.id) : gd.championIcon(r.id)" alt="" />
          <div class="flex-1">
            <span>{{ r.kind === 'item' ? (gd.itemTip(r.id)?.title || '装备 ' + r.id) : gd.championName(r.id) }}</span>
            <span class="hint ml-2">{{ kinds[r.kind] }} · {{ r.count }} 场</span>
            <p v-for="field in r.details" :key="field" class="hint">{{ field }}</p>
          </div>
        </div>
      </template>
    </article>
    <article class="card space-y-2 p-4">
      <h3>个人版本表现</h3>
      <StatsTable v-if="report.patches.length" :rows="report.patches" />
      <p v-else class="hint">战绩暂未返回版本号。</p>
      <p class="hint">来自战绩中的游戏版本。场次与英雄选择会影响表现，不直接归因于改动。</p>
    </article>
  </section>
</template>
