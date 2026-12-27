<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { ReviewCard } from "../../api/growth";
import { useGameDataStore } from "../../stores/gameData";
import { formatDuration as clock } from "../../utils/format";
import { signed, tone, dateTime, pct, lanes } from "./format";

const props = defineProps<{ games: ReviewCard[]; game: ReviewCard; busy: boolean; reading: boolean; timelinesAvailable: boolean }>();
const emit = defineEmits<{ select: [id: number]; retry: []; share: [] }>();
const gd = useGameDataStore();
const query = ref("");
const list = computed(() => props.games.filter(g => [gd.championName(g.hero), g.enemy ? gd.championName(g.enemy) : ""]
  .some(name => name.toLowerCase().includes(query.value.trim().toLowerCase()))));
const review = computed(() => props.game.review);
const curve = computed(() => review.value?.curve ?? []);
const swing = computed(() => review.value?.swing);
const max = computed(() => Math.max(100, ...curve.value.map(p => Math.abs(p[1]))));
const x = (time: number) => 100 * time / Math.max(props.game.seconds, curve.value[curve.value.length - 1]?.[0] ?? 1);
const y = (gold: number) => 50 - 46 * gold / max.value;
const points = computed(() => curve.value.map(([time, gold]) => x(time) + "," + y(gold)).join(" "));
const hover = ref<number | null>(null);
const active = computed(() => hover.value === null ? null : curve.value[hover.value]);
watch(() => props.game.id, () => { hover.value = null; });
function inspect(e: PointerEvent) {
  const bounds = (e.currentTarget as Element).getBoundingClientRect();
  const pos = (e.clientX - bounds.left) / bounds.width * 100;
  hover.value = curve.value.reduce((best, p, i) =>
    Math.abs(x(p[0]) - pos) < Math.abs(x(curve.value[best][0]) - pos) ? i : best, 0);
}
</script>

<template>
  <div class="grid grid-cols-[minmax(175px,25%)_1fr] items-start gap-4">
    <aside class="flex flex-col gap-2">
      <input v-model="query" placeholder="搜索自己或对位英雄" aria-label="筛选复盘" class="field w-full text-xs" />
      <div class="flex max-h-[62vh] flex-col gap-1 overflow-auto pr-1">
        <button v-for="g in list" :key="g.id" class="flex cursor-pointer items-center gap-2 rounded-lg border p-2 text-left transition"
          :aria-pressed="g.id === game.id" @click="emit('select',g.id)"
          :class="g.id === game.id ? 'border-amber-300/25 bg-amber-400/8' : 'border-transparent hover:bg-white/5'">
          <img loading="lazy" class="size-8 rounded-lg" :src="gd.championIcon(g.hero)" :alt="gd.championName(g.hero)" />
          <div class="min-w-0 flex-1">
            <div class="flex gap-2 text-xs">
              <b :class="tone(g.win ? 1 : -1)">{{ g.win ? "胜" : "负" }}</b>
              {{ g.kda.join(" / ") }}
            </div>
            <span class="text-[11px] text-zinc-500">{{ dateTime(g.at) }}</span>
          </div>
          <span v-if="g.review" class="size-1.5 rounded-full bg-sky-300/60" title="已有时间线"></span>
        </button>
        <p v-if="!list.length" class="hint px-2">没有匹配的对局</p>
      </div>
    </aside>

    <div class="flex min-w-0 flex-col gap-3">
      <article class="card space-y-3 p-4">
        <div class="flex items-center gap-3">
          <img class="size-12 rounded-xl" :src="gd.championIcon(game.hero)" alt="" />
          <div>
            <div class="flex items-center gap-2 text-base font-semibold">
              <b :class="tone(game.win ? 1 : -1)">{{ game.win ? "胜利" : "败北" }}</b>
              {{ gd.championName(game.hero) }}
              <span v-if="game.lp !== null" :class="tone(game.lp)" class="text-xs">{{ signed(game.lp) }} LP</span>
            </div>
            <p class="hint">{{ dateTime(game.at) }} · {{ clock(game.seconds) }} · {{ lanes[game.lane] ?? "未知分路" }} {{ game.patch && " · " + game.patch }}</p>
          </div>
          <button class="btn btn-secondary ml-auto text-xs" @click="emit('share')">生成战报</button>
        </div>
        <div class="flex flex-wrap gap-x-5 gap-y-1 text-xs">
          <span>KDA　{{ game.kda.join(" / ") }}</span><span>补刀　{{ game.cs }}</span><span>参团　{{ pct(game.kp) }}</span>
          <span v-if="game.recommended !== null">{{ game.recommended ? "采用 BP 候选" : "使用候选外英雄" }}</span>
        </div>
        <div v-if="game.notes.length" class="space-y-1 border-t border-white/8 pt-3">
          <p v-for="note in game.notes" :key="note" class="text-xs leading-relaxed text-zinc-300">{{ note }}</p>
        </div>
      </article>
      <template v-if="review">
        <article class="card space-y-2 p-4">
          <div class="flex items-center justify-between">
            <h3>团队经济差</h3>
            <span class="text-xs text-amber-200">{{ active ? clock(active[0]) + "　" + signed(active[1]) : "我方 − 敌方" }}</span>
          </div>
          <div v-if="curve.length > 1" class="relative">
            <svg viewBox="0 0 100 100" preserveAspectRatio="none" class="h-32 w-full cursor-crosshair overflow-visible"
              role="img" aria-label="双方团队经济差，金色区域为短时变化最大区间" @pointermove="inspect" @pointerleave="hover = null">
              <rect v-if="swing" :x="x(swing[0])" :width="x(swing[1])-x(swing[0])" height="100" fill="#fbbf2422" />
              <path d="M0 50H100" stroke="#ffffff40" stroke-dasharray="4 4" vector-effect="non-scaling-stroke" />
              <polyline :points="points" stroke="#7dd3fc" stroke-width="2" fill="none" vector-effect="non-scaling-stroke" />
              <line v-for="(death,i) in review.deaths" :key="i" :x1="x(death)" :x2="x(death)" y1="94" y2="100" stroke="#fb7185" stroke-width="2" vector-effect="non-scaling-stroke" />
              <line v-if="active" :x1="x(active[0])" :x2="x(active[0])" y1="0" y2="100" stroke="#fde68a" vector-effect="non-scaling-stroke" />
            </svg>
            <div class="mt-1 flex justify-between text-[11px] text-zinc-500"><span>0:00</span><span>纵轴 ±{{ max }} 金 · 红线为个人阵亡</span><span>{{ clock(game.seconds) }}</span></div>
          </div>
          <p v-if="swing" class="text-xs text-amber-200">
            两分钟内最大波动　
            {{ clock(swing[0]) }} – {{ clock(swing[1]) }}　{{ signed(swing[2]) }} → {{ signed(swing[3]) }} 金，变化 {{ signed(swing[3]-swing[2]) }} 金
          </p>
          <p v-else class="hint">{{ curve.length > 1 ? "未发现两分钟内达到 1,000 金的波动" : "双方完整经济帧不足" }}</p>
          <p v-if="review.context?.length" class="hint">{{ review.context.join(" · ") }}</p>
          <p class="hint">个人阵亡　{{ review.deaths.map(clock).join("　") || "未记录到阵亡事件" }}</p>
          <p v-if="review.deaths.length !== game.kda[1]" class="hint">时间线与结算阵亡数不一致，事件可能不完整。</p>
        </article>
        <article class="card p-4">
          <h3>同位置对比 {{ game.enemy ? "· " + gd.championName(game.enemy) : "" }}</h3>
          <table v-if="review.lane.length">
            <thead><tr><th>节点</th><th>经济差</th><th>补刀差</th><th>经验差</th></tr></thead>
            <tbody>
              <tr v-for="[min,gold,cs,xp] in review.lane" :key="min">
                <td>{{ min }} 分钟</td><td :class="tone(gold)">{{ signed(gold) }}</td>
                <td :class="tone(cs)">{{ signed(cs) }}</td><td :class="tone(xp)">{{ signed(xp) }}</td>
              </tr>
            </tbody>
          </table>
          <p v-else class="hint mt-2">对位不唯一或缺少对应时间帧。</p>
        </article>
      </template>
      <div v-else class="empty-state">
        <p v-if="!timelinesAvailable">当前连接无法获取 SGP 时间线，仍可查看结算数据。</p>
        <template v-else>
          <p>尚无完整时间线，保留结算数据。</p>
          <button class="btn btn-secondary mt-3 text-xs" :disabled="busy" @click="emit('retry')">{{ reading ? "读取中…" : "读取这局时间线" }}</button>
        </template>
      </div>
    </div>
  </div>
</template>
