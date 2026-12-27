export const lanes: Record<string, string> = {
  TOP: "上路", JUNGLE: "打野", MIDDLE: "中路", BOTTOM: "下路", UTILITY: "辅助",
};
export const signed = (value: number | null) =>
  value === null ? "—" : (Math.round(value) > 0 ? "+" : "") + Math.round(value);
export const pct = (ratio: number | null) => ratio === null ? "—" : Math.round(ratio * 100) + "%";
export const rate = (s: { n: number; wins: number }) => pct(s.n ? s.wins / s.n : null);
export const tone = (n: number) => n > 0 ? "text-emerald-300" : n < 0 ? "text-rose-300" : "text-zinc-400";
export const dateTime = (at: number) => new Date(at).toLocaleString("zh-CN", {
  month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit",
});
