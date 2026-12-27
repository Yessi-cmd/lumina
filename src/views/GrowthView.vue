<script setup lang="ts">
import { computed, onUnmounted, ref, shallowRef, watch } from "vue";
import { useRoute } from "vue-router";
import { growth, type GrowthAction, type GrowthReport } from "../api/growth";
import { useLcuStore } from "../stores/lcu";
import { useGameDataStore } from "../stores/gameData";
import { lanes, rate, signed, tone } from "../components/growth/format";
import ReviewPanel from "../components/growth/ReviewPanel.vue";
import CheckupPanel from "../components/growth/CheckupPanel.vue";
import ScoutingPanel from "../components/growth/ScoutingPanel.vue";
import PatchPanel from "../components/growth/PatchPanel.vue";
import ShareCard from "../components/growth/ShareCard.vue";

const route = useRoute();
const lcu = useLcuStore();
const gd = useGameDataStore();
const queue = ref(420);
const lane = ref("");
const tabs = ["复盘", "上分体检", "对线档案", "搭档", "版本", "分享"] as const;
const tab = ref<typeof tabs[number]>("复盘");
const report = shallowRef<GrowthReport>();
const loading = ref<GrowthAction>();
const reviewTarget = ref(0);
const busy = computed(() => !!loading.value);
const progress = computed(() => {
  if (loading.value === "timelines") return "正在补齐时间线…";
  if (loading.value === "review") return reviewTarget.value === game.value?.id ? "正在读取本局时间线…" : "正在读取其他对局的时间线…";
  if (loading.value === "older") return "正在同步更早战绩…";
  return "正在读取排位记录…";
});
const error = ref("");
const id = ref(0);
const game = computed(() => id.value
  ? report.value?.games.find(g => g.id === id.value)
  : report.value?.games[0]);
const queueName = computed(() => queue.value === 420 ? "单双排" : "灵活排位");
const account = computed(() => lcu.connected && lcu.snapshot.summoner?.puuid
  ? [lcu.snapshot.client?.platformId, lcu.snapshot.client?.pid, lcu.snapshot.summoner.puuid].join(":") : "");
let generation = 0;
let goalRevision = 0;
function goalSaved(goal: GrowthReport["goal"]) {
  if (!report.value) return;
  goalRevision++;
  report.value = { ...report.value, goal };
}

async function load(action: GrowthAction = "read", target = 0) {
  const current = ++generation;
  const revision = goalRevision;
  // A response captured before a goal edit can still contain useful timeline data.
  function display(result: GrowthReport) {
    if (current !== generation) return;
    report.value = revision !== goalRevision && report.value
      ? { ...result, goal: report.value.goal }
      : result;
  }
  if (!account.value) { loading.value = undefined; return; }
  loading.value = action;
  reviewTarget.value = target;
  error.value = "";
  try {
    if (action === "refresh" && !report.value) {
      const cached = await growth.report(queue.value, lane.value);
      if (current !== generation) return;
      if (cached.total) display(cached);
    }
    const result = await growth.report(queue.value, lane.value, action, target);
    if (current !== generation) return;
    display(result);
    if (action === "review" && game.value?.id === target && !result.warning && !game.value.review) {
      error.value = "本局时间线仍不可用，已保留结算数据";
    }

    // Render the summaries before fetching the (much slower) timeline batch.
    if ((action === "refresh" || action === "older") && result.pendingTimelines > 0) {
      loading.value = "timelines";
      const updated = await growth.report(queue.value, lane.value, "timelines");
      if (current !== generation) return;
      display({ ...updated, warning: [result.warning, updated.warning].filter(Boolean).join(" · ") });
    }
  } catch (e) {
    if (current === generation) error.value = String(e);
  } finally {
    if (current === generation) loading.value = undefined;
  }
}

watch([account, () => route.fullPath], () => {
  queue.value = route.query.queue === "440" ? 440 : 420;
  lane.value = "";
  const target = Number(route.query.game);
  id.value = Number.isSafeInteger(target) && target > 0 ? target : 0;
  report.value = undefined;
  error.value = "";
  tab.value = "复盘";
  void load(id.value ? "read" : "refresh", id.value);
}, { immediate: true });
onUnmounted(() => { generation++; });
function filter(sync: boolean) {
  id.value = 0;
  report.value = undefined;
  void load(sync ? "refresh" : "read");
}
function openGame(gameId: number) {
  id.value = gameId;
  tab.value = "复盘";
}
</script>

<template>
  <section class="growth flex max-w-6xl flex-col gap-4 text-sm tabular-nums">
    <article v-if="!account" class="card space-y-3 p-5" role="status">
      <h3>排位成长档案</h3>
      <p class="text-amber-200">{{ lcu.snapshot.needsAdmin ? "需要管理员权限才能连接客户端"
        : lcu.connected ? "正在读取当前召唤师…" : lcu.snapshot.status === "connecting"
          ? "正在连接英雄联盟客户端…" : "请启动英雄联盟并登录到大厅" }}</p>
      <p class="hint">连接英雄联盟客户端后，自动读取当前账号和大区的排位记录。无需开始新对局。</p>
      <p class="hint">你可以查看单局复盘、对位和搭档表现，设置训练目标，或导出匿名战报。</p>
      <RouterLink v-if="lcu.snapshot.needsAdmin" to="/" class="btn btn-secondary text-xs">前往概览查看连接状态</RouterLink>
    </article>
    <header v-else class="flex flex-wrap items-center gap-2">
      <div class="segmented">
        <button v-for="q in [420, 440]" :key="q" class="segment" :class="{ 'segment-active': queue === q }"
          :disabled="q === queue" @click="queue = q; filter(true)">{{ q === 420 ? "单双排" : "灵活排位" }}</button>
      </div>
      <select v-model="lane" aria-label="筛选分路" class="field text-xs" :disabled="busy" @change="filter(false)">
        <option value="">全部分路</option>
        <option v-for="(name, key) in lanes" :key="key" :value="key">{{ name }}</option>
      </select>
      <div class="ml-auto text-xs text-zinc-500">{{ report ? "本地已存 " + report.total + " / 600 场" : "" }}</div>
      <button v-if="report && report.total < 600" class="btn btn-ghost text-xs" :disabled="busy" @click="load('older')">同步更早战绩</button>
      <button class="btn btn-secondary text-xs" :disabled="!account || busy" @click="load('refresh')">{{ busy ? "同步中…" : "刷新档案" }}</button>
    </header>
    <p v-if="error || report?.warning" role="alert" class="text-xs text-amber-300">{{ [error, report?.warning].filter(Boolean).join(" · ") }}</p>
    <p v-if="busy" :class="report ? 'text-xs text-sky-300' : 'empty-state'" role="status">{{ progress }}</p>
    <template v-if="report">
      <div class="card grid grid-cols-4 items-center gap-4 bg-linear-to-r from-amber-400/[0.06] to-transparent px-5 py-4">
        <div>
          <span class="eyebrow">已筛选 · {{ report.overall.n }} 场</span>
          <div class="mt-1 text-2xl font-semibold text-amber-200">{{ rate(report.overall) }} <span class="text-xs font-normal text-zinc-400">胜率</span></div>
        </div>
        <div>
          <span class="eyebrow">胜点 · 已记录 {{ report.overall.lpN }} 场</span>
          <div class="mt-1 text-2xl font-semibold" :class="tone(report.overall.lp)">{{ report.overall.lpN ? signed(report.overall.lp) : "—" }}</div>
        </div>
        <div>
          <span class="eyebrow">10 分钟经济差 · {{ report.overall.lanes }} 场</span>
          <div class="mt-1 text-2xl font-semibold" :class="tone(report.overall.delta ?? 0)">{{ signed(report.overall.delta) }}</div>
        </div>
        <div v-if="report.heroes.length" class="flex items-center gap-2">
          <img class="size-10 rounded-lg" :src="gd.championIcon(report.heroes[0][0])" alt="" />
          <div><span class="eyebrow">最常用 · {{ report.heroes[0][1].n }} 场</span><div>{{ gd.championName(report.heroes[0][0]) }}</div></div>
        </div>
      </div>
      <div class="flex flex-wrap gap-1 border-b border-white/8">
        <button v-for="t in tabs" :key="t" class="cursor-pointer border-b-2 px-3 pb-2 transition-colors"
          :aria-pressed="t === tab" :class="t === tab ? 'border-amber-300 text-amber-200' : 'border-transparent text-zinc-400 hover:text-zinc-100'"
          @click="tab = t">{{ t }}</button>
      </div>
      <div v-if="!game && id" class="empty-state">
        该场对局不在当前档案中。
        <button v-if="report.games.length" class="btn btn-secondary text-xs" @click="id = 0">查看最近一局</button>
      </div>
      <div v-else-if="!game" class="empty-state">当前条件下没有可用对局。可以切换队列或分路，或同步更早战绩。</div>
      <ReviewPanel v-else-if="tab === '复盘'" :games="report.games" :game="game" :busy="busy"
        :timelines-available="report.timelinesAvailable" :reading="loading === 'review' && game.id === reviewTarget"
        @select="openGame" @retry="load('review', game.id)" @share="tab = '分享'" />
      <CheckupPanel v-else-if="tab === '上分体检'" :report="report" :queue="queue" :lane="lane" @goal-saved="goalSaved" />
      <ScoutingPanel v-else-if="tab === '对线档案' || tab === '搭档'" :report="report" :partners="tab === '搭档'" :lane="lane" @select="openGame" />
      <PatchPanel v-else-if="tab === '版本'" :report="report" :queue="queue" :lane="lane" />
      <ShareCard v-else :game="game" :report="report" :scope="queueName + ' · ' + (lanes[lane] ?? '全部分路')" />
      <div v-if="report.pendingTimelines" class="flex items-center gap-2 text-xs text-zinc-400">
        {{ report.pendingTimelines }} 场待补时间线
        <button class="btn btn-secondary text-xs" :disabled="busy" @click="load('timelines')">补齐下一批</button>
      </div>
      <p class="text-[11px] leading-relaxed text-zinc-500">只统计已决胜负的排位。每次刷新同步最近 50 场，最多补齐 8 场时间线。缺失数据用 — 标记，历史记录可能跨版本。</p>
    </template>
  </section>
</template>

<style scoped>
.growth :deep(h3) { font-size: 14px; font-weight: 600; color: var(--color-zinc-100); }
.growth :deep(table) { width: 100%; text-align: left; font-size: 12px; }
.growth :deep(th) { font-weight: 400; color: var(--color-zinc-500); }
.growth :deep(td), .growth :deep(th) { padding: 9px 6px; }
.growth :deep(td) { border-top: 1px solid rgb(255 255 255 / 0.06); }
.growth :deep(.hint) { color: var(--color-zinc-400); font-size: 12px; line-height: 1.7; }
</style>
