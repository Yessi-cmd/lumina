<script setup lang="ts">
import type { Stats } from "../../api/growth";
import { pct, rate, signed, tone } from "./format";
defineProps<{ rows: [string, Stats][] }>();
</script>

<template>
  <div class="overflow-auto">
    <table>
      <thead>
        <tr><th>样本</th><th>场次</th><th>胜率</th><th>分均补刀</th><th>阵亡 / 10 分</th><th>参团</th><th>10 分钟经济差</th></tr>
      </thead>
      <tbody>
        <tr v-for="[name,s] in rows" :key="name">
          <td class="whitespace-nowrap">{{ name }}</td><td>{{ s.n }}</td><td>{{ rate(s) }}</td>
          <td>{{ s.n ? s.cs.toFixed(1) : "—" }}</td><td>{{ s.n ? s.deaths.toFixed(1) : "—" }}</td><td>{{ pct(s.kp) }}</td>
          <td :class="tone(s.delta ?? 0)">{{ signed(s.delta) }} <span v-if="s.lanes" class="text-zinc-500">· {{ s.lanes }} 场</span></td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
