<script setup lang="ts">
import { ref, computed, watchEffect } from "vue";
import type { GrowthReport, ReviewCard } from "../../api/growth";
import { useGameDataStore } from "../../stores/gameData";
import { formatDuration } from "../../utils/format";
import { pct, signed, rate } from "./format";

const props = defineProps<{ report: GrowthReport; game: ReviewCard; scope: string }>();
const gd = useGameDataStore();
const modes = ["单局", "近七天", "全部样本"] as const;
const mode = ref<typeof modes[number]>("单局");
const stats = computed(() => mode.value === "近七天" ? props.report.weekly : props.report.overall);
const canvas = ref<HTMLCanvasElement>();
const url = ref("");
const message = ref("");
const empty = computed(() => mode.value !== "单局" && !stats.value.n);

watchEffect(() => {
  const board = canvas.value;
  const ctx = board?.getContext("2d");
  message.value = "";
  url.value = "";
  if (!ctx || !board || empty.value) return;
  const single = mode.value === "单局";
  const g = props.game;
  const s = stats.value;
  const gold = "#f9ca75";
  const light = "#fff5e5";
  const muted = "#adb6ca";
  const text = (value: string, x: number, y: number, size: number, color: string, weight = 500) => {
    ctx.font = weight + " " + size + "px 'Segoe UI', 'Microsoft YaHei', sans-serif";
    ctx.fillStyle = color;
    ctx.fillText(value, x, y);
  };
  const fill = ctx.createLinearGradient(0, 0, 960, 680);
  fill.addColorStop(0, "#322737");
  fill.addColorStop(.48, "#171927");
  fill.addColorStop(1, "#0e2436");
  ctx.fillStyle = fill;
  ctx.fillRect(0, 0, 960, 680);
  ctx.strokeStyle = "#f9ca7540";
  ctx.strokeRect(22, 22, 916, 636);
  for (let i = 0; i < 9; i++) {
    ctx.beginPath();
    ctx.arc(804, 206, 82 + i * 22, Math.PI * .77, Math.PI * 1.87);
    ctx.strokeStyle = "#f9ca751c";
    ctx.stroke();
  }
  text("✦   L U M I N A", 70, 92, 26, gold, 700);
  text(props.scope, 70, 153, 24, muted);
  text(single ? gd.championName(g.hero) : mode.value + "战报", 70, 258, 68, light, 700);
  text(single ? g.win ? "胜利" : "败北" : rate(s), 70, 359, 72, single && !g.win ? "#fda4af" : gold, 700);
  text(single ? formatDuration(g.seconds) + "   ·   " + (g.lp === null ? "未记录胜点" : signed(g.lp) + " LP") :
    s.wins + " 胜 " + (s.n-s.wins) + " 负   ·   " + (s.lpN ? signed(s.lp) + " LP (" + s.lpN + " 场)" : "未记录胜点"), 70, 411, 26, muted);
  const metrics = single
    ? [["K / D / A",g.kda.join(" / ")],["补刀", String(g.cs)],["参团率", pct(g.kp)]]
    : [["分均补刀",s.cs.toFixed(1)],["阵亡 / 10 分",s.deaths.toFixed(1)],["平均参团率",pct(s.kp)]];
  metrics.forEach(([name, value],i) => {
    text(name, 70 + i * 290, 506, 22, muted);
    text(value, 70 + i * 290, 566, 37, light, 600);
  });
  text((single ? new Date(g.at) : new Date()).toLocaleDateString("zh-CN"), 70, 627, 20, muted);
  text("LUMINA    /    排位战报", 653, 627, 20, muted);
  url.value = board.toDataURL("image/png");
});
async function copy() {
  try {
    const blob = await new Promise<Blob | null>(resolve => canvas.value!.toBlob(resolve));
    if (!blob) throw new Error();
    await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
    message.value = "已复制战报图片";
  } catch { message.value = "无法复制，请使用保存 PNG"; }
}
</script>
<template>
  <div class="card flex flex-wrap items-start gap-5 p-4">
    <canvas v-show="!empty" ref="canvas" width="960" height="680" aria-label="匿名战报预览" class="w-full min-w-72 flex-1 rounded-xl"></canvas>
    <p v-if="empty" class="empty-state flex-1">近七天尚无可分享的记录。</p>
    <div class="space-y-4">
      <h3>导出战报</h3>
      <div class="segmented">
        <button v-for="m in modes" :key="m" class="segment" :class="m === mode && 'segment-active'" @click="mode = m">{{ m }}</button>
      </div>
      <p class="hint">单局使用复盘页选中的比赛。<br />图片不包含玩家 ID，仅在本地生成。</p>
      <div v-if="url" class="flex gap-2">
        <a class="btn btn-primary text-xs" :href="url" :download="'Lumina-' + mode + '.png'">保存 PNG</a>
        <button class="btn btn-secondary text-xs" @click="copy">复制图片</button>
      </div>
      <p role="status" class="hint">{{ message }}</p>
    </div>
  </div>
</template>
