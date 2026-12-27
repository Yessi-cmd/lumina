import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface Stats {
  n: number;
  wins: number;
  cs: number;
  deaths: number;
  kp: number | null;
  mid: number | null;
  midN: number;
  leads: number;
  converted: number;
  behind: number;
  comebacks: number;
  lanes: number;
  delta: number | null;
  lp: number;
  lpN: number;
}

export interface ReviewCard {
  id: number;
  at: number;
  seconds: number;
  hero: number;
  lane: string;
  enemy: number | null;
  patch: string;
  win: boolean;
  kda: number[];
  cs: number;
  kp: number | null;
  lp: number | null;
  recommended: boolean | null;
  notes: string[];
  review: {
    curve: [number, number][];
    lane: [number, number, number, number][];
    deaths: number[];
    mid: number;
    context: string[];
    swing: [number, number, number, number] | null;
  } | null;
}

export interface Pair {
  hero: number;
  enemy: number;
  lane: string;
  n: number;
  wins: number;
  samples: number;
  gold: number;
  cs: number;
}

export interface Partner {
  key: string;
  together: Stats;
  apart: Stats;
  combos: [number, number, number, number][];
  suggestion: [number, number, number, number] | null;
}

export interface Impact {
  stale: boolean;
  from: string;
  to: string;
  sample: number;
  covered: number;
  rows: { kind: "hero" | "enemy" | "item"; id: number; count: number; details: string[] }[];
}

export type GoalKind = "cs" | "deaths" | "participation";
export interface GrowthReport {
  games: ReviewCard[];
  total: number;
  pendingTimelines: number;
  timelinesAvailable: boolean;
  warning: string;
  overall: Stats;
  weekly: Stats;
  recent: Stats;
  previous: Stats;
  trend: Stats[];
  styles: string[];
  advice: string[];
  pairs: Pair[];
  ban: number | null;
  partners: Partner[];
  first: Stats;
  later: Stats;
  byOrder: Stats[];
  session: Stats;
  sessionStart: number | null;
  sessionEnd: number | null;
  patches: [string, Stats][];
  heroes: [number, Stats][];
  followed: Stats;
  other: Stats;
  goal: { kind: GoalKind; start: number; target: number; played: number; measured: number; met: number } | null;
}

export type GrowthAction = "read" | "refresh" | "older" | "timelines" | "review";
export const growth = {
  report: (queue: number, lane: string, action: GrowthAction = "read", target = 0) =>
    invoke<GrowthReport>("growth_report", { queue, lane, action, target }),
  changes: (queue: number, lane: string) => invoke<Impact>("growth_changes", { queue, lane }),
  setGoal: (queue: number, lane: string, kind: GoalKind | null, target: number) =>
    invoke<GrowthReport["goal"]>("growth_goal", { queue, lane, kind, target }),
  onReady: (fn: (queue: number, id: number) => void) =>
    listen<[number, number]>("growth://ready", ({ payload }) => fn(...payload)),
};
