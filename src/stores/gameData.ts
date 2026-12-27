import { defineStore } from "pinia";
import { shallowRef, watch } from "vue";
import { api, assetUrl, type GameData } from "../api";
import type { TipContent } from "../components/common/tooltip";
import { useLcuStore } from "./lcu";

/** Champion/item/spell/queue tables, loaded once per client connection. */
export const useGameDataStore = defineStore("gameData", () => {
  const data = shallowRef<GameData | null>(null);
  const lcu = useLcuStore();
  watch(
    () => lcu.connected ? [lcu.snapshot.client?.pid, lcu.snapshot.client?.platformId].join(":") : null,
    async (connection, _, cleanup) => {
      data.value = null;
      if (connection === null) return;
      // An old client's outstanding request must neither block nor overwrite a reconnect.
      let current = true;
      cleanup(() => { current = false; });
      try {
        const tables = await api.gameData();
        if (current) data.value = tables;
      } catch (err) {
        if (current) console.warn("Failed to load game data", err);
      }
    },
    { immediate: true },
  );

  function championName(id: number): string {
    return data.value?.champions[id]?.name ?? `英雄 ${id}`;
  }

  function championIcon(id: number): string {
    const path = data.value?.champions[id]?.icon || `/lol-game-data/assets/v1/champion-icons/${id}.png`;
    return assetUrl(path);
  }

  /** Empty string for empty slots or unknown ids. */
  function itemIcon(id: number): string {
    const path = id > 0 ? data.value?.itemIcons[id] : undefined;
    return path ? assetUrl(path) : "";
  }

  function spellIcon(id: number): string {
    const path = data.value?.spellIcons[id];
    return path ? assetUrl(path) : "";
  }

  function perkIcon(id: number): string {
    const path = data.value?.perkIcons[id];
    return path ? assetUrl(path) : "";
  }

  function perkName(id: number): string {
    return data.value?.perkNames[id] ?? String(id);
  }

  function itemTip(id: number): TipContent | null {
    const item = id > 0 ? data.value?.items?.[id] : undefined;
    if (!item) return null;
    const price = item.price > 0 ? `${item.price} 金币` : undefined;
    return { title: item.name, subtitle: price, body: item.description || undefined };
  }

  function spellTip(id: number): TipContent | null {
    const spell = data.value?.spells?.[id];
    return spell ? { title: spell.name, body: spell.description || undefined } : null;
  }

  function perkTip(id: number): TipContent | null {
    const name = data.value?.perkNames[id];
    if (!name) return null;
    return { title: name, body: data.value?.perkDescriptions?.[id] || undefined };
  }

  function augmentIcon(id: number): string {
    const path = data.value?.augments?.[id]?.icon;
    return path ? assetUrl(path) : "";
  }

  function augmentTip(id: number): TipContent {
    const augment = data.value?.augments?.[id];
    if (!augment) return { title: `海克斯 ${id}` };
    return { title: augment.name, subtitle: AUGMENT_RARITY[augment.rarity] };
  }

  function queueName(queueId: number, gameMode: string): string {
    return data.value?.queueNames[queueId] || gameMode || `队列 ${queueId}`;
  }

  return {
    data,
    championName,
    championIcon,
    itemIcon,
    spellIcon,
    perkIcon,
    perkName,
    queueName,
    itemTip,
    spellTip,
    perkTip,
    augmentIcon,
    augmentTip,
  };
});

const AUGMENT_RARITY: Record<string, string> = {
  prismatic: "棱彩",
  gold: "金色",
  silver: "银色",
};

export function profileIconUrl(iconId: number): string {
  return assetUrl(`/lol-game-data/assets/v1/profile-icons/${iconId}.jpg`);
}
