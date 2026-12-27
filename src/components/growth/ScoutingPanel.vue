<script setup lang="ts">
import { computed, ref, shallowRef, watch } from "vue";
import { api } from "../../api";
import type { GrowthReport, Pair } from "../../api/growth";
import { useGameDataStore } from "../../stores/gameData";
import StatsTable from "./StatsTable.vue";
import { lanes, rate, signed, tone, dateTime } from "./format";
const props = defineProps<{ report: GrowthReport; partners: boolean; lane: string }>();
const emit = defineEmits<{ select: [id: number] }>();
const gd = useGameDataStore();
const names = ref<Record<string,string>>({});
const hero = ref(0);
const enemy = ref("");
const selected = shallowRef<Pair>();
const regular = ref(0);
const partner = computed(() => props.report.partners[regular.value]);
const rows = computed(() => props.report.pairs.filter(p =>
  (!hero.value || p.hero === hero.value) && gd.championName(p.enemy).toLowerCase().includes(enemy.value.trim().toLowerCase())));
const matches = computed(() => props.report.games.filter(g => selected.value && g.lane === selected.value.lane
  && g.hero === selected.value.hero && g.enemy === selected.value.enemy));
watch([hero, enemy], () => { selected.value = undefined; });
watch(() => props.report, (next, previous) => {
  const pick = selected.value;
  selected.value = pick && next.pairs.find(p =>
    p.hero === pick.hero && p.enemy === pick.enemy && p.lane === pick.lane);
  const key = previous.partners[regular.value]?.key;
  regular.value = Math.max(0, next.partners.findIndex(p => p.key === key));
});
watch(() => props.partners && props.report.partners, async (list, _, cleanup) => {
  if (!list) return;
  let active = true;
  cleanup(() => { active = false; });
  for (const { key } of list) {
    if (!active) return;
    if (names.value[key]) continue;
    try {
      const s = await api.summonerByPuuid(key);
      if (active) names.value[key] = (s.gameName || s.displayName) + (s.tagLine ? "#" + s.tagLine : "");
    } catch { /* Use a local ordinal when a player cannot be resolved. */ }
  }
}, { immediate: true });
</script>

<template>
  <section v-if="partners" class="space-y-4">
    <p class="hint">同队至少 3 场的常见队友，按共同场次排序。共同出现不代表预组队，仅比较名单完整的比赛。</p>
    <p v-if="!partner" class="empty-state">还没有同队至少 3 场的搭档，可同步更早战绩。</p>
    <template v-else>
      <div class="flex flex-wrap gap-2">
        <button v-for="(p,i) in report.partners" :key="p.key" class="btn text-xs"
          :class="i === regular ? 'btn-primary' : 'btn-secondary'" @click="regular = i">
          {{ names[p.key] || "搭档 " + (i+1) }} · {{ p.together.n }} 场
        </button>
      </div>
      <article class="card space-y-2 p-4">
        <div class="flex items-center justify-between">
          <h3>一起玩时的表现</h3>
          <span v-if="partner.together.lpN" class="text-xs text-amber-200">共同对局个人胜点 {{ signed(partner.together.lp) }} LP · 已记录 {{ partner.together.lpN }} 场</span>
        </div>
        <StatsTable :rows="[['一起玩',partner.together],['其他对局',partner.apart]]" />
      </article>
      <article class="card space-y-2 p-4">
        <h3>常用组合</h3>
        <p v-if="partner.suggestion" class="text-xs text-amber-200">
          可优先尝试 {{ gd.championName(partner.suggestion[0]) }} + {{ gd.championName(partner.suggestion[1]) }}
          · {{ partner.suggestion[2] }} 场 {{ partner.suggestion[3] }} 胜。仅从至少 5 场且胜率过半的组合中推荐，小样本降低权重。
        </p>
        <table>
          <thead><tr><th>我</th><th>搭档</th><th>共同场次</th><th>胜负</th><th>胜率</th></tr></thead>
          <tbody><tr v-for="[mine,theirs,n,wins] in partner.combos" :key="mine + '-' + theirs">
            <td v-for="(id,i) of [mine,theirs]" :key="i">
              <span class="flex items-center gap-2"><img :src="gd.championIcon(id)" class="size-7 rounded-lg" alt="" />{{ gd.championName(id) }}</span>
            </td>
            <td>{{ n }}</td><td>{{ wins }} 胜 {{ n-wins }} 负</td><td>{{ rate({n,wins}) }} <span v-if="n<5" class="text-zinc-500">样本少</span></td>
          </tr></tbody>
        </table>
      </article>
    </template>
  </section>
  <section v-else class="space-y-3">
    <div class="flex items-center gap-2">
      <select v-model="hero" class="field text-xs" aria-label="我的英雄">
        <option :value="0">我的全部英雄</option>
        <option v-for="[id,s] in report.heroes" :key="id" :value="id">{{ gd.championName(id) }} · {{ s.n }} 场</option>
      </select>
      <input v-model="enemy" class="field min-w-0 text-xs" placeholder="搜索对位英雄" aria-label="对位英雄" />
      <span class="ml-auto text-xs text-zinc-500">{{ rows.length }} 组对位</span>
    </div>
    <p v-if="report.ban" class="text-xs text-amber-200">本路可考虑禁用 {{ gd.championName(report.ban) }} · 本路所有英雄合计，对位至少 5 场且净负最多</p>
    <p v-else class="hint">{{ lane ? "没有满足条件的禁用建议" : "选择一个分路可查看个人禁用建议" }} · 点击对位展开历史场次。</p>
    <div v-if="rows.length" class="card px-3 pb-1">
      <table>
        <thead><tr><th>分路</th><th>我的英雄 / 对位</th><th>胜负</th><th>胜率</th><th>10 分钟经济差</th><th>补刀差</th><th>有效帧</th></tr></thead>
        <tbody>
          <template v-for="p in rows" :key="[p.lane,p.hero,p.enemy].join('-')">
            <tr class="cursor-pointer hover:bg-white/5" @click="selected = selected === p ? undefined : p">
              <td>{{ lanes[p.lane] }}</td>
              <td>
                <button class="flex cursor-pointer items-center gap-1.5" :aria-expanded="selected === p">
                  <img loading="lazy" :src="gd.championIcon(p.hero)" class="size-6 rounded" alt="" />{{ gd.championName(p.hero) }}
                  <span class="text-zinc-500">/</span>
                  <img loading="lazy" :src="gd.championIcon(p.enemy)" class="size-6 rounded" alt="" />{{ gd.championName(p.enemy) }}
                </button>
              </td>
              <td>{{ p.wins }} – {{ p.n-p.wins }}</td><td :class="p.n < 5 && 'text-zinc-500'">{{ rate(p) }}</td>
              <td :class="tone(p.gold)">{{ p.samples ? signed(p.gold) : "—" }}</td>
              <td :class="tone(p.cs)">{{ p.samples ? signed(p.cs) : "—" }}</td><td>{{ p.samples }} / {{ p.n }}</td>
            </tr>
            <tr v-if="selected === p"><td colspan="7">
              <div class="flex flex-wrap gap-2">
                <button v-for="g in matches" :key="g.id" class="btn btn-secondary text-xs" @click="emit('select',g.id)">
                  <b :class="tone(g.win ? 1 : -1)">{{ g.win ? "胜" : "负" }}</b>{{ dateTime(g.at) }} · {{ g.kda.join("/") }} ›
                </button>
              </div>
            </td></tr>
          </template>
        </tbody>
      </table>
    </div>
    <p v-else class="empty-state">尚无可确认的同位置对手，或没有匹配的对位。</p>
    <p class="hint">灰色胜率表示少于 5 场。经济差与补刀差只对有 10 分钟帧的场次取平均。分路由结算位置确定，可能包含换线。</p>
  </section>
</template>
