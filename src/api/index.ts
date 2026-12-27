import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface AppInfo {
  name: string;
  version: string;
}

export type ConnectionStatus = "disconnected" | "connecting" | "connected";

export interface ClientInfo {
  pid: number;
  port: number;
  platformId: string | null;
  source: "commandLine" | "lockfile";
  /** SGP server name, e.g. 艾欧尼亚; null means match history comes from LCU only. */
  sgpServer: string | null;
}

export interface Summoner {
  puuid: string;
  summonerId: number;
  gameName: string;
  tagLine: string;
  displayName: string;
  summonerLevel: number;
  profileIconId: number;
}

/** `/lol-gameflow/v1/gameflow-phase`, e.g. `None`, `Lobby`, `ChampSelect`, `InProgress`. */
export type GameflowPhase = string;

export interface LcuSnapshot {
  status: ConnectionStatus;
  client: ClientInfo | null;
  summoner: Summoner | null;
  gameflowPhase: GameflowPhase;
  lastError: string | null;
  /** A client is running but only an elevated Lumina can read its credentials. */
  needsAdmin: boolean;
}

export interface PhaseChange {
  phase: GameflowPhase;
  previous: GameflowPhase;
}

export type DataSource = "sgp" | "lcu";
export type GameResult = "win" | "loss" | "remake" | "abort";

/** One game from the queried player's point of view. */
export interface GameSummary {
  patch: string;
  gameId: number;
  queueId: number;
  gameMode: string;
  /** Unix milliseconds. */
  createdAt: number;
  /** Seconds. */
  duration: number;
  result: GameResult;
  championId: number;
  champLevel: number;
  kills: number;
  deaths: number;
  assists: number;
  spells: [number, number];
  items: number[];
  cs: number;
  gold: number;
  damageToChampions: number;
  position: string;
  teamId: number;
  visionScore: number;
  /** Keystone rune and secondary tree; 0 when unknown. */
  keystone: number;
  subStyle: number;
  /** 2 = double kill ... 5 = penta kill. */
  largestMultiKill: number;
  /** Team-relative figures; only SGP lists every participant, so LCU pages have none. */
  metrics: GameMetrics | null;
  participants: { puuid: string; teamId: number; championId: number }[];
  /** Against the other players of the game (SGP only); `opponent` is the same position. */
  comparison: { me: Rates; peers: Rates; opponent: Rates | null } | null;
  /** Best of the winning (MVP) or losing (SVP) team; SGP only, not in Arena. */
  badge: "mvp" | "svp" | null;
  /** Arena and ARAM: Mayhem augments in pick order. */
  augments: number[];
}

/** Shares are fractions of the team total (0.25 = 25%). */
export interface GameMetrics {
  teamSize: number;
  damageShare: number;
  damageTakenShare: number;
  goldShare: number;
  csShare: number;
  visionShare: number;
  killShare: number;
  killParticipation: number;
  healRatio: number;
  soloKills: number;
  enemyMissingPings: number;
}

export interface MatchHistoryPage {
  puuid: string;
  start: number;
  count: number;
  source: DataSource;
  /** Why SGP was not used when the page came from LCU. */
  sgpError: string | null;
  games: GameSummary[];
}

/** Icon values are LCU asset paths; pass them through `assetUrl`. */
export interface GameData {
  champions: Record<string, { name: string; icon: string; alias: string }>;
  itemIcons: Record<string, string>;
  spellIcons: Record<string, string>;
  queueNames: Record<string, string>;
  /** Runes, rune trees and stat shards. */
  perkIcons: Record<string, string>;
  perkNames: Record<string, string>;
  /** Hover text, plain. `price` is 0 for spells. */
  items: Record<string, Described>;
  spells: Record<string, Described>;
  perkDescriptions: Record<string, string>;
  /** Arena and ARAM: Mayhem augments; empty when the client does not ship them. */
  augments: Record<string, { name: string; icon: string; rarity: string }>;
}

export interface Described {
  name: string;
  description: string;
  price: number;
}

/** Per-minute performance; `killParticipation` is a fraction, `deaths` per 10 minutes. */
export interface Rates {
  damage: number;
  damageTaken: number;
  gold: number;
  cs: number;
  vision: number;
  killParticipation: number;
  deaths: number;
}

export type CareerRange = "recent" | "season" | "career";

export interface Career {
  games: number;
  wins: number;
  avgKills: number;
  avgDeaths: number;
  avgAssists: number;
  avgMinutes: number;
  firstGameAt: number;
  lastGameAt: number;
  truncated: boolean;
  comparedGames: number;
  me: Rates;
  peers: Rates;
  opponents: Rates | null;
  reference: "opponent" | "peers";
  radar: { key: string; label: string; score: number; me: number; reference: number }[];
  champions: {
    championId: number;
    games: number;
    wins: number;
    avgKills: number;
    avgDeaths: number;
    avgAssists: number;
    damage: number;
    masteryPoints: number | null;
  }[];
  positions: { position: string; games: number; wins: number }[];
  ranked: {
    queue: "solo" | "flex";
    tier: string;
    division: string;
    leaguePoints: number;
    wins: number;
    losses: number;
    highestTier: string;
    highestDivision: string;
    previousTier: string;
    previousDivision: string;
  }[];
  mastery: { championId: number; championLevel: number; championPoints: number }[];
  trend: { result: GameResult; kda: number; createdAt: number }[];
}

export type PoolPreference = "familiar" | "practice" | "excluded";
export interface PoolEntry {
  championId: number;
  preference: PoolPreference;
}
export interface PersonalCandidate {
  championId: number;
  label: string;
  games: number;
  wins: number;
  reasons: string[];
  matchups: Matchup[];
}
export interface RecommendationReport {
  ban: number | null;
  poolGaps: string[];
  candidates: PersonalCandidate[];
  warnings: string[];
  sampleGames: number;
  queueId: number;
}

export interface TierEntry {
  championId: number;
  rank: number;
  tier: string;
  /** Percentages, e.g. 52.3. */
  winRate: number;
  pickRate: number;
  banRate: number;
  games: number;
  owned: boolean;
}

export interface RunePage {
  primaryStyle: number;
  subStyle: number;
  /** Four primary runes, two secondary runes, three stat shards. */
  perks: number[];
}

export interface BuildVariant {
  label: string;
  runeWinRate: number;
  runeGames: number;
  runes: RunePage;
  spells: number[];
  skillPriority: string;
  skillOrder: string;
  startItems: number[];
  coreItems: number[];
}

export type Verdict = "counters" | "countered" | "even" | "tooFewGames";

export interface Matchup {
  /** The opponent. */
  championId: number;
  /** Percent. */
  winRate: number;
  games: number;
  /** Win-rate points beyond what both champions' overall strength predicts. */
  advantage: number;
  /** Half-width of the 95% confidence interval, in points. */
  margin: number;
  verdict: Verdict;
  /** The opponent's most played position; another lane than ours hints at a flex pick. */
  usualPosition: string;
}

export interface MatchupReport {
  tier: string;
  againstPicks: Matchup[];
  best: Matchup[];
  worst: Matchup[];
  /** Every opponent with data, most common first. */
  all: Matchup[];
}

export interface ChampionBuild {
  championId: number;
  position: string;
  tier: string;
  rank: number;
  rankTotal: number;
  winRate: number;
  pickRate: number;
  banRate: number;
  games: number;
  variants: BuildVariant[];
}

export type RosterStage = "lobby" | "champSelect" | "inGame";

export interface RosterPlayer {
  puuid: string;
  /** Locked or hovered champion; 0 when none yet. */
  championId: number;
  /** TOP / JUNGLE / MIDDLE / BOTTOM / UTILITY; empty outside role queues. */
  position: string;
  isSelf: boolean;
}

export interface AnonymousPlayer {
  /** Locked or hovered champion; 0 when none yet. */
  championId: number;
  position: string;
}

export interface Roster {
  stage: RosterStage;
  gameId: number;
  /** 0 when unknown (champ select does not say). */
  queueId: number;
  allies: RosterPlayer[];
  /** Hidden teammates whose obfuscated PUUID is absent or cannot be resolved. */
  anonymousAllies: AnonymousPlayer[];
  enemies: RosterPlayer[];
  /** Opponents the client does not identify; during champ select that is all of them. */
  hiddenEnemies: number;
  /** Champions the opponents have locked, even when their identities are hidden. */
  enemyChampions: number[];
}

export interface PlayerLine {
  puuid: string;
  gameName: string;
  tagLine: string;
  championId: number;
  champLevel: number;
  kills: number;
  deaths: number;
  assists: number;
  spells: [number, number];
  items: number[];
  runes: GameRunes;
  cs: number;
  gold: number;
  damageToChampions: number;
  physicalDamage: number;
  magicDamage: number;
  trueDamage: number;
  damageTaken: number;
  damageMitigated: number;
  healing: number;
  shielding: number;
  buildingDamage: number;
  visionScore: number;
  wardsPlaced: number;
  wardsKilled: number;
  controlWards: number;
  ccSeconds: number;
  /** Double, triple, quadra and penta kills. */
  multiKills: number[];
  firstBlood: boolean;
  position: string;
  /** Arena and ARAM: Mayhem augments in pick order. */
  augments: number[];
}

export interface GameRunes {
  primaryStyle: number;
  subStyle: number;
  /** Four primary runes (keystone first), then two secondary runes. */
  perks: number[];
  /** Offense, flex and defense stat shards. */
  shards: number[];
}

export interface TeamObjectives {
  baron: number;
  dragon: number;
  herald: number;
  grubs: number;
  atakhan: number;
  tower: number;
  inhibitor: number;
}

export interface TeamDetail {
  teamId: number;
  win: boolean;
  kills: number;
  gold: number;
  bans: number[];
  objectives: TeamObjectives;
  players: PlayerLine[];
}

export interface PlayerBuild {
  puuid: string;
  /** Purchases in order; `at` is seconds into the game. */
  items: { itemId: number; at: number }[];
  /** Skill slot per level: 1 = Q, 2 = W, 3 = E, 4 = R. */
  skills: number[];
}

export interface GameDetail {
  gameId: number;
  queueId: number;
  gameMode: string;
  createdAt: number;
  duration: number;
  source: DataSource;
  /** Blue side (100) first. */
  teams: TeamDetail[];
}

export type TagTone = "positive" | "negative" | "warning" | "neutral";

export interface PlayerTag {
  id: string;
  label: string;
  tone: TagTone;
  /** Evidence and sample size, shown on hover. */
  detail: string;
  lowConfidence: boolean;
  /** Higher shows first. */
  priority: number;
}

export type SampleScope = "ranked" | "sameQueue" | "all";

export interface PlayerProfile {
  puuid: string;
  source: DataSource;
  scope: SampleScope;
  sampleGames: number;
  wins: number;
  winRate: number;
  avgKills: number;
  avgDeaths: number;
  avgAssists: number;
  avgKda: number;
  team: {
    games: number;
    damageShare: number;
    damageTakenShare: number;
    goldShare: number;
    killParticipation: number;
    csPerMinute: number;
    visionPerMinute: number;
    damagePerGold: number;
  } | null;
  akariScore: { total: number; max: number; games: number; outstanding: boolean; extraordinary: boolean } | null;
  recent: GameResult[];
  /** Solo/duo and flex only. */
  recentRanked: GameResult[];
  /** Solo/duo and flex record of the last 7 days. */
  week: { games: number; wins: number } | null;
  topChampions: { championId: number; games: number; wins: number }[];
  position: string;
  tags: PlayerTag[];
}

export interface PlayerPower {
  /** 0–100, 50 = average. */
  power: number;
  tier: "top" | "bottom" | null;
  ally: boolean;
  /** How the index was built. */
  breakdown: string;
}

export interface Advice {
  tone: TagTone;
  /** Player the advice is about. */
  puuid: string;
  title: string;
  detail: string;
}

export interface RosterInsights {
  warnings: string[];
  premades: { name: string; members: string[]; allies: boolean; sharedGames: number }[];
  /** Roster-wide tags (premade, met, gank, lane, horses) per puuid. */
  tags: Record<string, PlayerTag[]>;
  powers: Record<string, PlayerPower>;
  lanes: { position: string; ally: string; enemy: string; allyPower: number; enemyPower: number }[];
  advice: Advice[];
}

export interface Settings {
  championPools: Record<string, Record<string, PoolEntry[]>>;
  autoAccept: boolean;
  /** 0–10 seconds before accepting, leaving time to decline by hand. */
  autoAcceptDelaySecs: number;
  /** Bring the window forward when champ select starts and when the game loads. */
  autoShowPanel: boolean;
  /** lolalytics rank filter: all / platinum_plus / emerald_plus / diamond_plus. */
  statsTier: string;
  /** Rank filter for matchups: emerald_plus / diamond_plus / master_plus. */
  matchupTier: string;
  /** Overlays beside the client during champ select. */
  champSelectOverlay: boolean;
  /** Warn after this many ranked losses in a row; 0 is off. */
  tiltStreak: number;
  /** Honor a random teammate when the vote screen appears. */
  autoHonor: boolean;
  /** COOL / SHOTCALLER / HEART. */
  honorCategory: string;
  /** off / bark / serverchan. */
  pushProvider: string;
  /** Bark device key or self-hosted address, or the Server酱 SendKey. */
  pushKey: string;
  pushMatchFound: boolean;
  pushChampSelect: boolean;
  pushTilt: boolean;
  autoSelect: AutoSelect;
}

/** Champions to ban and pick for one position, best first. */
export interface Preset {
  picks: number[];
  bans: number[];
}

/** Automatic ban and pick in champ select. */
export interface AutoSelect {
  ban: boolean;
  pick: boolean;
  /** Seconds between hovering a champion and locking it in. */
  delaySecs: number;
  /** Keyed by TOP / JUNGLE / MIDDLE / BOTTOM / UTILITY; ANY backs up every position. */
  presets: Record<string, Preset>;
}

/** chat = online, away, dnd = in game, offline = invisible, mobile. */
export interface ChatStatus {
  availability: string;
  statusMessage: string;
}

export interface Skin {
  id: number;
  name: string;
  owned: boolean;
  /** LCU asset path of the tile; empty when the client gives none. */
  tilePath: string;
}

/** A run of ranked losses worth a break. */
export interface TiltWarning {
  losses: number;
  /** LP lost over the run, zero or negative. */
  lp: number;
}

/** A teammate's most played champions in recent solo/duo games. */
export interface RankedChampions {
  games: number;
  wins: number;
  avgKills: number;
  avgDeaths: number;
  avgAssists: number;
  champions: {
    championId: number;
    games: number;
    wins: number;
    avgKills: number;
    avgDeaths: number;
    avgAssists: number;
  }[];
}

export interface CounterPick {
  championId: number;
  /** The counter's win rate against the enemy champion, percent. */
  winRate: number;
  games: number;
  /** Beyond the 95% margin of error. */
  significant: boolean;
}

export type DraftAdvice =
  | { kind: "waiting" }
  | { kind: "loading" }
  | { kind: "noPicksLeft" }
  | { kind: "allyLocked"; allyChampionId: number; winRate: number | null; games: number }
  | { kind: "counters"; allyFloor: number | null; picks: CounterPick[] }
  | { kind: "unavailable"; reason: string };

export interface EnemySlot {
  /** Pick order within the enemy team, from 1. */
  floor: number;
  /** 0 until locked in. */
  championId: number;
  bans: number[];
  /** Every lane with its probability, most likely first. */
  lanes: { position: string; probability: number }[];
  advice: DraftAdvice;
}

export interface Draft {
  gameId: number;
  enemies: EnemySlot[];
}

export interface PendingAccept {
  /** Unix milliseconds at which the match will be accepted. */
  acceptAt: number;
}

/** Newest GitHub release against the running version. */
export interface UpdateInfo {
  current: string;
  /** Without the leading `v`. */
  latest: string;
  available: boolean;
  /** Installed copy with an installer in the release: one-click update works. */
  installable: boolean;
  url: string;
  /** Release notes, Markdown. */
  notes: string;
}

export type RankQueue = "solo" | "flex";

/** One recorded change of a ranked queue; see `services/rank_history.rs`. */
export interface RankPoint {
  /** Unix milliseconds at which the change was noticed. */
  at: number;
  queue: RankQueue;
  tier: string;
  /** Empty for Master and above. */
  division: string;
  lp: number;
  wins: number;
  losses: number;
  /** LP gained or lost since the previous point of the queue; null for the first one. */
  delta: number | null;
  /** Known when exactly one game was played since the previous point. */
  outcome: "win" | "loss" | null;
  gameId: number | null;
  championId: number | null;
  /** Kills, deaths, assists. */
  kda: [number, number, number] | null;
}

export interface RankHistory {
  puuid: string;
  name: string;
  /** Oldest first, both queues. */
  points: RankPoint[];
}

export interface TeammateRecord {
  games: number;
  wins: number;
}

/** Who a player queues with, and the record with and without them. */
export interface Teammates {
  /** Games that list their players. */
  games: number;
  /** Most games together first; `name` is empty when it could not be looked up. */
  regulars: { puuid: string; name: string; games: number; wins: number }[];
  withRegulars: TeammateRecord;
  withoutRegulars: TeammateRecord;
}

/** Page size the backend prefetches for every player in the current game. */
export const PANEL_HISTORY_COUNT = 20;

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  lcuSnapshot: () => invoke<LcuSnapshot>("lcu_snapshot"),
  relaunchAsAdmin: () => invoke<void>("relaunch_as_admin"),
  lookupSummoner: (riotId: string) => invoke<Summoner>("lookup_summoner", { riotId }),
  summonerByPuuid: (puuid: string) => invoke<Summoner>("summoner_by_puuid", { puuid }),
  /** `queue` keeps only games from that queue. */
  matchHistory: (puuid: string, start: number, count: number, queue: number | null = null) =>
    invoke<MatchHistoryPage>("match_history", { puuid, start, count, queue }),
  gameData: () => invoke<GameData>("game_data"),
  gameDetail: (gameId: number) => invoke<GameDetail>("game_detail", { gameId }),
  gameBuilds: (gameId: number) => invoke<PlayerBuild[]>("game_builds", { gameId }),
  championTierList: (position: string) => invoke<TierEntry[]>("champion_tier_list", { position }),
  personalRecommendations: (position: string, opponentId: number) =>
    invoke<RecommendationReport>("personal_recommendations", { position, opponentId }),
  championBuild: (championId: number, position: string) =>
    invoke<ChampionBuild>("champion_build", { championId, position }),
  championMatchups: (championId: number, position: string, enemies: number[]) =>
    invoke<MatchupReport>("champion_matchups", { championId, position, enemies }),
  applyBuild: (title: string, variant: BuildVariant) =>
    invoke<void>("apply_build", { title, variant }),
  ongoingRoster: () => invoke<Roster | null>("ongoing_roster"),
  playerProfile: (puuid: string, championId: number, queueId: number, position: string) =>
    invoke<PlayerProfile>("player_profile", { puuid, championId, queueId, position }),
  rosterInsights: (detailed = true) => invoke<RosterInsights>("roster_insights", { detailed }),
  settings: () => invoke<Settings>("settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  autoAcceptState: () => invoke<PendingAccept | null>("auto_accept_state"),
  cancelAutoAccept: () => invoke<void>("cancel_auto_accept"),
  draftState: () => invoke<Draft | null>("draft_state"),
  /** `champion` narrows the analysis to games on that champion. */
  career: (puuid: string, queue: number | null, range: CareerRange, champion: number | null = null) =>
    invoke<Career>("career", { puuid, queue, range, champion }),
  /** Without `puuid`, the account seen last. */
  rankHistory: (puuid: string | null = null) => invoke<RankHistory | null>("rank_history", { puuid }),
  teammates: (puuid: string, queue: number | null, range: CareerRange) =>
    invoke<Teammates>("teammates", { puuid, queue, range }),
  chatStatus: () => invoke<ChatStatus>("chat_status"),
  /** chat / away / offline. */
  setChatAvailability: (status: string) => invoke<void>("set_chat_availability", { status }),
  setChatStatusMessage: (message: string) => invoke<void>("set_chat_status_message", { message }),
  championSkins: (championId: number) => invoke<Skin[]>("champion_skins", { championId }),
  profileBackground: () => invoke<number>("profile_background"),
  setProfileBackground: (skinId: number) => invoke<void>("set_profile_background", { skinId }),
  restartClient: () => invoke<void>("restart_client"),
  restartGame: () => invoke<void>("restart_game"),
  tiltState: () => invoke<TiltWarning | null>("tilt_state"),
  dismissTilt: () => invoke<void>("dismiss_tilt"),
  pushTest: () => invoke<void>("push_test"),
  rankedChampions: (puuid: string) => invoke<RankedChampions>("ranked_champions", { puuid }),
  logDir: () => invoke<string>("log_dir"),
  openLogDir: () => invoke<void>("open_log_dir"),
  checkUpdate: () => invoke<UpdateInfo>("check_update"),
  openRelease: (url: string) => invoke<void>("open_release", { url }),
  installUpdate: () => invoke<void>("install_update"),
  logFrontend: (level: "info" | "warn" | "error", message: string) =>
    invoke<void>("log_frontend", { level, message }),
};

/** LCU game-data images, proxied by the backend's `lcu-asset` protocol. */
export function assetUrl(lcuPath: string): string {
  return `http://lcu-asset.localhost${lcuPath}`;
}

export const events = {
  onLcuSnapshot: (cb: (s: LcuSnapshot) => void): Promise<UnlistenFn> =>
    listen<LcuSnapshot>("lcu://snapshot", (e) => cb(e.payload)),
  onRoster: (cb: (r: Roster | null) => void): Promise<UnlistenFn> =>
    listen<Roster | null>("ongoing://roster", (e) => cb(e.payload)),
  onAutoAccept: (cb: (p: PendingAccept | null) => void): Promise<UnlistenFn> =>
    listen<PendingAccept | null>("auto-accept://state", (e) => cb(e.payload)),
  onGameflowPhase: (cb: (c: PhaseChange) => void): Promise<UnlistenFn> =>
    listen<PhaseChange>("lcu://gameflow-phase", (e) => cb(e.payload)),
  onRankUpdated: (cb: () => void): Promise<UnlistenFn> => listen("rank://updated", () => cb()),
  onTilt: (cb: (w: TiltWarning | null) => void): Promise<UnlistenFn> =>
    listen<TiltWarning | null>("tilt://warning", (e) => cb(e.payload)),
  onDraft: (cb: (d: Draft | null) => void): Promise<UnlistenFn> =>
    listen<Draft | null>("overlay://draft", (e) => cb(e.payload)),
  onUpdateProgress: (cb: (p: { downloaded: number; total: number }) => void): Promise<UnlistenFn> =>
    listen<{ downloaded: number; total: number }>("update://progress", (e) => cb(e.payload)),
};
