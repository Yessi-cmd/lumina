<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { growth, type GoalKind, type GrowthReport, type Stats } from "../../api/growth";
import { useGameDataStore } from "../../stores/gameData";
import StatsTable from "./StatsTable.vue";
import { dateTime, pct, rate } from "./format";

const props = defineProps<{ report: GrowthReport; queue: number; lane: string }>();
const emit = defineEmits<{ goalSaved: [goal: GrowthReport["goal"]] }>();
const gd = useGameDataStore();
const s = computed(() => props.report.overall);
const goal = computed(() => props.report.goal);
const kind = ref<GoalKind>("deaths");
const target = ref(1.5);
const busy = ref(false);
const error = ref("");
const options = {
  deaths: { label: "每 10 分钟阵亡 ≤", initial: 1.5, max: 10 },
  cs: { label: "分均补刀 ≥", initial: 7, max: 15 },
  participation: { label: "参团率 (%) ≥", initial: 60, max: 100 },
};
watch(kind, k => { target.value = options[k].initial; });
const heroRows = computed(() => props.report.heroes.slice(0, 8).map(([id, stats]): [string, Stats] => [gd.championName(id), stats]));
const sessions = computed(() => props.report.byOrder.map((s,i): [string, Stats] => [["第 1 局", "第 2 局", "第 3 局", "第 4 局起"][i],s]));
async function update(cancel = false) {
  busy.value = true;
  error.value = "";
  try {
    const saved = await growth.setGoal(props.queue, props.lane, cancel ? null : kind.value, target.value);
    emit("goalSaved", saved);
  } catch (e) { error.value = String(e); }
  finally { busy.value = false; }
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <div class="grid gap-4 lg:grid-cols-2">
      <article class="card space-y-3 p-4">
        <h3>我的打法</h3>
        <p v-for="style in report.styles" :key="style" class="text-xs text-amber-200">{{ style }}</p>
        <p v-if="!report.styles.length" class="hint">{{ s.n < 8 ? "至少 8 场才生成风格标签" : "当前样本没有明显的风格倾向" }}</p>
        <div class="grid grid-cols-2 gap-4 border-t border-white/8 pt-3">
          <div><div class="hint">领先后获胜</div><b class="text-xl">{{ pct(s.leads ? s.converted / s.leads : null) }}</b> <span class="hint">{{ s.converted }}/{{ s.leads }} 场</span></div>
          <div><div class="hint">落后后翻盘</div><b class="text-xl">{{ pct(s.behind ? s.comebacks / s.behind : null) }}</b> <span class="hint">{{ s.comebacks }}/{{ s.behind }} 场</span></div>
        </div>
        <p class="hint">按 10 分钟个人经济领先或落后同位置对手至少 300 金分组。</p>
      </article>
      <article class="card space-y-3 p-4">
        <h3>接下来 10 场</h3>
        <template v-if="goal">
          <p class="text-amber-200">{{ options[goal.kind].label }} {{ goal.target }}</p>
          <div class="flex gap-1">
            <span v-for="i in 10" :key="i" class="h-2 flex-1 rounded-sm" :class="i <= goal.played ? 'bg-amber-300' : 'bg-white/10'"></span>
          </div>
          <p class="hint">{{ dateTime(goal.start) }} 起 · 已打 {{ goal.played }} / 10 场，{{ goal.measured }} 场可统计，{{ goal.met }} 场达标</p>
          <button class="btn btn-secondary text-xs" :disabled="busy" @click="update(true)">{{ goal.played === 10 ? "设置新目标" : "结束目标" }}</button>
        </template>
        <form v-else class="space-y-3" @submit.prevent="update()">
          <div class="flex gap-2">
            <select v-model="kind" class="field min-w-0 flex-1 text-xs" aria-label="训练指标">
              <option v-for="(option,key) in options" :key="key" :value="key">{{ option.label }}</option>
            </select>
            <input v-model.number="target" type="number" min="0" step="0.1" :max="options[kind].max" required class="field w-20 text-xs" aria-label="目标值" />
          </div>
          <p class="hint">从下一场开始，自动统计当前队列和分路下的达标次数。</p>
          <button class="btn btn-primary text-xs" :disabled="busy">开始训练</button>
        </form>
        <p v-if="error" role="alert" class="text-xs text-rose-300">{{ error }}</p>
      </article>
    </div>
    <section class="card space-y-3 p-4">
      <h3>近期变化</h3>
      <p v-for="note in report.advice" :key="note" class="rounded-lg bg-amber-300/5 px-3 py-2 text-xs text-amber-100">{{ note }}</p>
      <StatsTable :rows="[['最近 10 场',report.recent],['此前 10 场',report.previous]]" />
      <p class="hint">10 至 20 分钟场均阵亡　{{ report.recent.mid?.toFixed(1) ?? "—" }}（{{ report.recent.midN }} 场） · 前一组 {{ report.previous.mid?.toFixed(1) ?? "—" }}（{{ report.previous.midN }} 场）</p>
      <div v-if="report.trend.length > 1" class="border-t border-white/8 pt-3">
        <div class="hint">胜率趋势 · 每组最多 10 场，最右侧为最新</div>
        <div class="mt-2 flex gap-2">
          <div v-for="(r,i) in report.trend.slice().reverse()" :key="i" class="flex min-w-0 max-w-20 flex-1 flex-col gap-1 text-center text-[11px] text-zinc-400">
            <div class="flex h-16 items-end rounded-sm bg-white/5"><div class="w-full rounded-sm bg-linear-to-t from-amber-600/30 to-amber-300" :style="{height: rate(r)}"></div></div>
            <span>{{ rate(r) }}</span><span>{{ r.n }} 场</span>
          </div>
        </div>
      </div>
    </section>
    <section class="card space-y-2 p-4">
      <h3>{{ lane ? "最近一次包含该分路的连续游戏" : "最近一次连续游戏" }}</h3>
      <p v-if="report.sessionStart && report.sessionEnd" class="hint">{{ dateTime(report.sessionStart) }} — {{ dateTime(report.sessionEnd) }} · 同队列间隔超过 45 分钟分段，按本次局序对比</p>
      <StatsTable :rows="[['本次合计',report.session],['前 3 局',report.first],['第 4 局起',report.later]]" />
      <details>
        <summary class="cursor-pointer text-xs text-amber-200">查看所有连续游戏的局序表现</summary>
        <StatsTable :rows="sessions" />
      </details>
    </section>
    <section class="card space-y-2 p-4">
      <h3>常用英雄</h3>
      <StatsTable :rows="heroRows" />
      <h3 class="mt-3">个人 BP 回顾</h3>
      <StatsTable :rows="[['选用候选',report.followed],['候选之外',report.other]]" />
      <p class="hint">仅统计有推荐记录的排位，以选定前最后一组候选为准。表现差异受多方面影响。</p>
    </section>
  </div>
</template>
