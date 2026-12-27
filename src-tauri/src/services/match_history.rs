//! Match history for any player on the current server: SGP first, LCU as fallback.
//! Requests are capped at 5 in flight and pages are cached for 5 minutes, so the
//! champ-select panel (M4) can ask for 5–10 players at once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::Semaphore;

use crate::clients::lcu::models::{EntitlementsToken, LcuGame, LcuMatchHistory};
use crate::clients::sgp::http::SgpClient;
use crate::clients::sgp::models::{SgpGameJson, SgpParticipant};
use crate::error::Result;
use crate::state::session::LcuSession;

const MAX_CONCURRENT: usize = 5;
const CACHE_TTL: Duration = Duration::from_secs(5 * 60);
const CACHE_CAPACITY: usize = 256;
const MAX_PAGE_SIZE: u32 = 50;
const ENTITLEMENTS_TOKEN: &str = "/entitlements/v1/token";
const SMITE: i64 = 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DataSource {
    Sgp,
    Lcu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GameResult {
    Win,
    Loss,
    Remake,
    Abort,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchHistoryPage {
    pub puuid: String,
    pub start: u32,
    pub count: u32,
    pub source: DataSource,
    /// Why SGP was not used when the page came from LCU.
    pub sgp_error: Option<String>,
    pub games: Vec<GameSummary>,
}

/// One game from the queried player's point of view.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSummary {
    pub game_id: i64,
    pub queue_id: i64,
    pub game_mode: String,
    pub patch: String,
    /// Unix milliseconds.
    pub created_at: i64,
    /// Seconds.
    pub duration: i64,
    pub result: GameResult,
    pub champion_id: i64,
    pub champ_level: i64,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub spells: [i64; 2],
    pub items: [i64; 7],
    pub cs: i64,
    pub gold: i64,
    pub damage_to_champions: i64,
    /// `TOP`/`JUNGLE`/...; empty when the source does not say.
    pub position: String,
    pub team_id: i64,
    pub vision_score: i64,
    /// Keystone rune and secondary rune tree; 0 when unknown.
    pub keystone: i64,
    pub sub_style: i64,
    /// 2 = double kill ... 5 = penta kill.
    pub largest_multi_kill: i64,
    /// Team-relative figures. Only SGP lists every participant, so LCU pages have none.
    pub metrics: Option<GameMetrics>,
    /// Everyone in the game (SGP only), for premade and "met before" detection.
    pub participants: Vec<GameParticipant>,
    /// The player against the others in the same game (SGP only). Matchmaking puts
    /// players of similar rank together, so this doubles as a same-rank comparison.
    pub comparison: Option<Comparison>,
    /// Best of the winning (MVP) or losing (SVP) team; SGP only, not in Arena.
    pub badge: Option<Badge>,
    /// Arena and ARAM: Mayhem augments in pick order.
    pub augments: Vec<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Badge {
    Mvp,
    Svp,
}

/// Per-minute performance of one player, or an average over several.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rates {
    pub damage: f64,
    pub damage_taken: f64,
    pub gold: f64,
    pub cs: f64,
    pub vision: f64,
    /// Fraction of the team's kills the player took part in.
    pub kill_participation: f64,
    /// Deaths per 10 minutes.
    pub deaths: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub me: Rates,
    /// Average of the other players in the game.
    pub peers: Rates,
    /// The enemy on the same position, when positions are known.
    pub opponent: Option<Rates>,
}

/// Shares are fractions of the player's team total (0.25 = 25%).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameMetrics {
    pub team_size: usize,
    pub damage_share: f64,
    pub damage_taken_share: f64,
    pub gold_share: f64,
    pub cs_share: f64,
    pub vision_share: f64,
    pub kill_share: f64,
    pub kill_participation: f64,
    /// Own healing relative to the team's average damage taken (League Akari's definition).
    pub heal_ratio: f64,
    pub solo_kills: f64,
    pub enemy_missing_pings: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameParticipant {
    pub puuid: String,
    pub team_id: i64,
    pub champion_id: i64,
    /// `TOP`/`JUNGLE`/...; empty outside Summoner's Rift.
    pub position: String,
    /// Plays jungle (by position, or by carrying Smite).
    pub jungler: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PageRequest {
    session_id: u64,
    puuid: String,
    start: u32,
    count: u32,
    /// Only games from this queue.
    queue: Option<i64>,
}

impl PageRequest {
    fn page(
        &self,
        source: DataSource,
        sgp_error: Option<String>,
        games: Vec<GameSummary>,
    ) -> MatchHistoryPage {
        MatchHistoryPage {
            puuid: self.puuid.clone(),
            start: self.start,
            count: self.count,
            source,
            sgp_error,
            games,
        }
    }
}

pub struct MatchHistoryService {
    limiter: Semaphore,
    cache: Mutex<HashMap<PageRequest, (Instant, MatchHistoryPage)>>,
    in_flight: Mutex<HashMap<PageRequest, Weak<tokio::sync::Mutex<()>>>>,
}

impl Default for MatchHistoryService {
    fn default() -> Self {
        Self {
            limiter: Semaphore::new(MAX_CONCURRENT),
            cache: Mutex::default(),
            in_flight: Mutex::default(),
        }
    }
}

impl MatchHistoryService {
    pub async fn get(
        &self,
        session: &LcuSession,
        puuid: &str,
        start: u32,
        count: u32,
    ) -> Result<MatchHistoryPage> {
        self.get_queue(session, puuid, start, count, None).await
    }

    /// Like `get`, only games from `queue` when given. SGP filters on the server, so
    /// pages stay full; LCU pages are filtered afterwards and may come back short.
    pub async fn get_queue(
        &self,
        session: &LcuSession,
        puuid: &str,
        start: u32,
        count: u32,
        queue: Option<i64>,
    ) -> Result<MatchHistoryPage> {
        let req = PageRequest {
            session_id: session.id,
            puuid: puuid.to_owned(),
            start,
            count: count.clamp(1, MAX_PAGE_SIZE),
            queue,
        };
        if let Some(page) = self.cached(&req) {
            return Ok(page);
        }

        let flight = self.request_lock(&req);
        let _flight = flight.lock().await;
        if let Some(page) = self.cached(&req) {
            return Ok(page);
        }
        let permit = self.limiter.acquire().await;
        let _permit = permit.expect("semaphore is never closed");
        // Another caller may have fetched the same page while we waited.
        if let Some(page) = self.cached(&req) {
            return Ok(page);
        }

        let page = fetch(session, &req).await?;
        self.store(req, page.clone());
        Ok(page)
    }

    /// Like `get_queue`, but never answers from the cache: for a game that just ended,
    /// which a page fetched a minute ago does not list yet.
    pub async fn get_fresh(
        &self,
        session: &LcuSession,
        puuid: &str,
        start: u32,
        count: u32,
        queue: Option<i64>,
    ) -> Result<MatchHistoryPage> {
        let req = PageRequest {
            session_id: session.id,
            puuid: puuid.to_owned(),
            start,
            count: count.clamp(1, MAX_PAGE_SIZE),
            queue,
        };
        let flight = self.request_lock(&req);
        let _flight = flight.lock().await;
        let permit = self.limiter.acquire().await;
        let _permit = permit.expect("semaphore is never closed");
        let page = fetch(session, &req).await?;
        self.store(req, page.clone());
        Ok(page)
    }

    /// SGP counts only the requested queue. LCU counts every game before filtering.
    /// Return the raw IDs so consumers can advance even over a completely filtered page.
    pub async fn archive_page(
        &self,
        session: &LcuSession,
        puuid: &str,
        queue: i64,
        sgp_start: u32,
        lcu_start: u32,
    ) -> Result<(MatchHistoryPage, Vec<i64>)> {
        let req = PageRequest {
            session_id: session.id,
            puuid: puuid.to_owned(),
            start: sgp_start,
            count: MAX_PAGE_SIZE,
            queue: Some(queue),
        };
        let flight = self.request_lock(&req);
        let _flight = flight.lock().await;
        let _permit = self
            .limiter
            .acquire()
            .await
            .expect("semaphore is never closed");
        let (page, ids) = fetch_with_offsets(session, &req, lcu_start).await?;
        // Never poison the queue-filtered cache with a page from a different LCU offset.
        if page.source == DataSource::Sgp || sgp_start == lcu_start {
            self.store(req, page.clone());
        }
        Ok((page, ids))
    }

    fn request_lock(&self, req: &PageRequest) -> Arc<tokio::sync::Mutex<()>> {
        let mut flights = self
            .in_flight
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        flights.retain(|_, lock| lock.strong_count() > 0);
        if let Some(lock) = flights.get(req).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        flights.insert(req.clone(), Arc::downgrade(&lock));
        lock
    }

    fn cached(&self, req: &PageRequest) -> Option<MatchHistoryPage> {
        let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let (at, page) = cache.get(req)?;
        (at.elapsed() < CACHE_TTL).then(|| page.clone())
    }

    fn store(&self, req: PageRequest, page: MatchHistoryPage) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
        if cache.len() >= CACHE_CAPACITY {
            let oldest = cache
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                cache.remove(&oldest);
            }
        }
        cache.insert(req, (Instant::now(), page));
    }
}

async fn fetch(session: &LcuSession, req: &PageRequest) -> Result<MatchHistoryPage> {
    Ok(fetch_with_offsets(session, req, req.start).await?.0)
}

async fn fetch_with_offsets(
    session: &LcuSession,
    req: &PageRequest,
    lcu_start: u32,
) -> Result<(MatchHistoryPage, Vec<i64>)> {
    let mut sgp_error = None;
    if let Some(sgp) = &session.sgp {
        match fetch_sgp(session, sgp, req).await {
            Ok((games, ids)) => return Ok((req.page(DataSource::Sgp, None, games), ids)),
            Err(err) => {
                log::warn!("SGP match history failed, falling back to LCU: {err}");
                sgp_error = Some(err.to_string());
            }
        }
    }
    let (games, ids) = fetch_lcu(session, req, lcu_start).await?;
    let mut page = req.page(DataSource::Lcu, sgp_error, games);
    page.start = lcu_start;
    Ok((page, ids))
}

/// Current entitlements access token, which SGP match history accepts.
pub async fn entitlements_token(session: &LcuSession) -> Result<String> {
    let token: EntitlementsToken = session.http.get(ENTITLEMENTS_TOKEN).await?;
    Ok(token.access_token)
}

async fn fetch_sgp(
    session: &LcuSession,
    sgp: &SgpClient,
    req: &PageRequest,
) -> Result<(Vec<GameSummary>, Vec<i64>)> {
    let token = entitlements_token(session).await?;
    let history = sgp
        .match_history(&token, &req.puuid, req.start, req.count, req.queue)
        .await?;

    let ids = history.games.iter().map(|g| g.json.game_id).collect();
    let mut games = Vec::new();
    for game in history.games {
        games.extend(sgp_summary(game.json, &req.puuid));
    }
    Ok((games, ids))
}

async fn fetch_lcu(
    session: &LcuSession,
    req: &PageRequest,
    start: u32,
) -> Result<(Vec<GameSummary>, Vec<i64>)> {
    let puuid = &req.puuid;
    let end = start.saturating_add(req.count - 1);
    let query = format!("begIndex={start}&endIndex={end}");
    let path = format!("/lol-match-history/v1/products/lol/{puuid}/matches?{query}");
    let history: LcuMatchHistory = session.http.get(&path).await?;

    let ids = history.games.games.iter().map(|g| g.game_id).collect();
    let mut games = Vec::new();
    for game in history.games.games {
        games.extend(lcu_summary(game, puuid));
    }
    if let Some(queue) = req.queue {
        games.retain(|g| g.queue_id == queue);
    }
    games.sort_by_key(|g| std::cmp::Reverse(g.created_at));
    Ok((games, ids))
}

fn sgp_summary(game: SgpGameJson, puuid: &str) -> Option<GameSummary> {
    let all = &game.participants;
    let p = all.iter().find(|p| p.puuid == puuid)?;
    let result = game_result(
        &game.end_of_game_result,
        p.win,
        p.game_ended_in_early_surrender,
        p.team_early_surrendered,
    );
    // Arena groups players into subteams, which team shares do not describe.
    let arena = game.game_mode == "CHERRY";
    let metrics = if arena {
        None
    } else {
        Some(sgp_metrics(all, p))
    };
    let comparison = if arena {
        None
    } else {
        Some(comparison(all, p, game.game_duration))
    };
    let counted = matches!(result, GameResult::Win | GameResult::Loss);
    let badge = if arena || !counted {
        None
    } else {
        team_badge(all, p)
    };
    let participants = all
        .iter()
        .map(|p| GameParticipant {
            puuid: p.puuid.clone(),
            team_id: p.team_id,
            champion_id: p.champion_id,
            position: p.team_position.clone(),
            jungler: p.team_position == "JUNGLE" || [p.spell1_id, p.spell2_id].contains(&SMITE),
        })
        .collect();
    Some(GameSummary {
        game_id: game.game_id,
        queue_id: game.queue_id,
        game_mode: game.game_mode.clone(),
        patch: game
            .game_version
            .as_deref()
            .unwrap_or_default()
            .split('.')
            .take(2)
            .collect::<Vec<_>>()
            .join("."),
        created_at: game.game_creation,
        duration: game.game_duration,
        result,
        champion_id: p.champion_id,
        champ_level: p.champ_level,
        kills: p.kills,
        deaths: p.deaths,
        assists: p.assists,
        spells: [p.spell1_id, p.spell2_id],
        items: [
            p.item0, p.item1, p.item2, p.item3, p.item4, p.item5, p.item6,
        ],
        cs: p.total_minions_killed + p.neutral_minions_killed,
        gold: p.gold_earned,
        damage_to_champions: p.total_damage_dealt_to_champions,
        position: p.team_position.clone(),
        team_id: p.team_id,
        vision_score: p.vision_score,
        keystone: keystone(p),
        sub_style: p.perks.styles.get(1).map_or(0, |s| s.style),
        largest_multi_kill: p.largest_multi_kill,
        metrics,
        participants,
        comparison,
        badge,
        augments: p.augments(),
    })
}

/// MVP when `me` rates best on the winning team, SVP when best on the losing one.
fn team_badge(all: &[SgpParticipant], me: &SgpParticipant) -> Option<Badge> {
    let scores = performance_scores(all);
    let own = scores.iter().find(|(p, _)| p.puuid == me.puuid)?.1;
    let beaten = scores
        .iter()
        .filter(|(p, _)| p.team_id == me.team_id && p.puuid != me.puuid)
        .all(|(_, score)| own > *score);
    if !beaten {
        None
    } else if me.win {
        Some(Badge::Mvp)
    } else {
        Some(Badge::Svp)
    }
}

/// One number read off a participant.
type Stat = fn(&SgpParticipant) -> f64;

/// Everyone's rating in one game. Each stat is scaled by the game's best value, so
/// the weights (summing to 1) compare roles fairly: KDA 0.3, kill participation 0.2,
/// damage 0.2, damage taken and mitigated 0.1, gold 0.1, vision 0.1.
fn performance_scores(all: &[SgpParticipant]) -> Vec<(&SgpParticipant, f64)> {
    let mut team_kills: HashMap<i64, i64> = HashMap::new();
    for p in all {
        *team_kills.entry(p.team_id).or_default() += p.kills;
    }
    let scaled: [(f64, Stat); 5] = [
        (0.3, |p| {
            (p.kills + p.assists) as f64 / p.deaths.max(1) as f64
        }),
        (0.2, |p| p.total_damage_dealt_to_champions as f64),
        (0.1, |p| {
            (p.total_damage_taken + p.damage_self_mitigated) as f64
        }),
        (0.1, |p| p.gold_earned as f64),
        (0.1, |p| p.vision_score as f64),
    ];
    let mut tops = Vec::new();
    for (_, stat) in &scaled {
        tops.push(all.iter().map(stat).fold(0.0, f64::max));
    }

    let mut out = Vec::new();
    for p in all {
        let team = team_kills.get(&p.team_id).copied().unwrap_or(0);
        let mut score = 0.2 * ratio(p.kills + p.assists, team);
        for ((weight, stat), top) in scaled.iter().zip(&tops) {
            if *top > 0.0 {
                score += weight * stat(p) / top;
            }
        }
        out.push((p, score));
    }
    out
}

fn comparison(all: &[SgpParticipant], me: &SgpParticipant, duration: i64) -> Comparison {
    let minutes = (duration as f64 / 60.0).max(1.0);
    let rates = |p: &SgpParticipant| rates(all, p, minutes);
    let mut peers = Vec::new();
    for p in all {
        if p.puuid != me.puuid {
            peers.push(rates(p));
        }
    }
    let lane = &me.team_position;
    let opponent = all.iter().find(|p| {
        let enemy = p.team_id != me.team_id;
        enemy && !lane.is_empty() && p.team_position == *lane
    });
    Comparison {
        me: rates(me),
        peers: average_rates(&peers),
        opponent: opponent.map(rates),
    }
}

fn rates(all: &[SgpParticipant], p: &SgpParticipant, minutes: f64) -> Rates {
    let mut team_kills = 0;
    for other in all {
        if other.team_id == p.team_id {
            team_kills += other.kills;
        }
    }
    let cs = p.total_minions_killed + p.neutral_minions_killed;
    Rates {
        damage: p.total_damage_dealt_to_champions as f64 / minutes,
        damage_taken: p.total_damage_taken as f64 / minutes,
        gold: p.gold_earned as f64 / minutes,
        cs: cs as f64 / minutes,
        vision: p.vision_score as f64 / minutes,
        kill_participation: ratio(p.kills + p.assists, team_kills),
        deaths: p.deaths as f64 * 10.0 / minutes,
    }
}

/// Field-by-field mean; all zero for no input.
pub fn average_rates(all: &[Rates]) -> Rates {
    if all.is_empty() {
        return Rates::default();
    }
    let n = all.len() as f64;
    let mean = |f: fn(&Rates) -> f64| all.iter().map(f).sum::<f64>() / n;
    Rates {
        damage: mean(|r| r.damage),
        damage_taken: mean(|r| r.damage_taken),
        gold: mean(|r| r.gold),
        cs: mean(|r| r.cs),
        vision: mean(|r| r.vision),
        kill_participation: mean(|r| r.kill_participation),
        deaths: mean(|r| r.deaths),
    }
}

fn keystone(p: &SgpParticipant) -> i64 {
    let primary = p.perks.styles.first();
    let first = primary.and_then(|s| s.selections.first());
    first.map_or(0, |s| s.perk)
}

fn sgp_metrics(all: &[SgpParticipant], me: &SgpParticipant) -> GameMetrics {
    let team: Vec<&SgpParticipant> = all.iter().filter(|p| p.team_id == me.team_id).collect();
    let total = |f: fn(&SgpParticipant) -> i64| team_total(&team, f);
    let cs = |p: &SgpParticipant| p.total_minions_killed + p.neutral_minions_killed;

    let team_kills = total(|p| p.kills);
    let team_taken = total(|p| p.total_damage_taken);
    let avg_taken = team_taken as f64 / team.len().max(1) as f64;
    GameMetrics {
        team_size: team.len(),
        damage_share: ratio(
            me.total_damage_dealt_to_champions,
            total(|p| p.total_damage_dealt_to_champions),
        ),
        damage_taken_share: ratio(me.total_damage_taken, team_taken),
        gold_share: ratio(me.gold_earned, total(|p| p.gold_earned)),
        cs_share: ratio(cs(me), total(cs)),
        vision_share: ratio(me.vision_score, total(|p| p.vision_score)),
        kill_share: ratio(me.kills, team_kills),
        kill_participation: ratio(me.kills + me.assists, team_kills),
        heal_ratio: me.total_heal as f64 / avg_taken.max(1.0),
        solo_kills: me.challenges.solo_kills,
        enemy_missing_pings: me.enemy_missing_pings,
    }
}

fn team_total(team: &[&SgpParticipant], f: fn(&SgpParticipant) -> i64) -> i64 {
    team.iter().copied().map(f).sum()
}

fn ratio(part: i64, total: i64) -> f64 {
    if total <= 0 {
        0.0
    } else {
        part as f64 / total as f64
    }
}

/// LCU lists only the queried player's participant in each game.
fn lcu_summary(game: LcuGame, puuid: &str) -> Option<GameSummary> {
    let mut id = None;
    for identity in &game.participant_identities {
        if identity.player.puuid == puuid {
            id = Some(identity.participant_id);
        }
    }
    let mut participants = game.participants;
    let index = match id {
        Some(id) => participants.iter().position(|p| p.participant_id == id)?,
        None if participants.len() == 1 => 0,
        None => return None,
    };
    let p = participants.swap_remove(index);
    let s = p.stats;

    let result = game_result(
        &game.end_of_game_result,
        s.win,
        s.game_ended_in_early_surrender,
        s.team_early_surrendered,
    );
    Some(GameSummary {
        game_id: game.game_id,
        queue_id: game.queue_id,
        game_mode: game.game_mode,
        patch: String::new(),
        created_at: game.game_creation,
        duration: game.game_duration,
        result,
        champion_id: p.champion_id,
        champ_level: s.champ_level,
        kills: s.kills,
        deaths: s.deaths,
        assists: s.assists,
        spells: [p.spell1_id, p.spell2_id],
        items: [
            s.item0, s.item1, s.item2, s.item3, s.item4, s.item5, s.item6,
        ],
        cs: s.total_minions_killed + s.neutral_minions_killed,
        gold: s.gold_earned,
        damage_to_champions: s.total_damage_dealt_to_champions,
        position: String::new(),
        team_id: p.team_id,
        vision_score: s.vision_score,
        keystone: s.perk0,
        sub_style: s.perk_sub_style,
        largest_multi_kill: s.largest_multi_kill,
        metrics: None,
        participants: Vec::new(),
        comparison: None,
        badge: None,
        augments: s.augments(),
    })
}

/// Same rules as League Akari's `computeWinResult`.
fn game_result(
    end_of_game_result: &str,
    win: bool,
    remake: bool,
    team_surrendered_early: bool,
) -> GameResult {
    if end_of_game_result.starts_with("Abort_") {
        GameResult::Abort
    } else if remake {
        GameResult::Remake
    } else if win && !team_surrendered_early {
        GameResult::Win
    } else {
        GameResult::Loss
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn duplicate_pages_share_a_lock_but_connections_do_not() {
        let service = MatchHistoryService::default();
        let first = PageRequest {
            session_id: 1,
            puuid: "player".to_owned(),
            start: 0,
            count: 20,
            queue: None,
        };
        let mut other = first.clone();
        other.session_id = 2;
        let lock = service.request_lock(&first);
        let duplicate = service.request_lock(&first);
        assert!(Arc::ptr_eq(&lock, &duplicate));
        assert!(!Arc::ptr_eq(&lock, &service.request_lock(&other)));
        let guard = lock.lock().await;
        assert!(duplicate.try_lock().is_err());
        drop(guard);
        assert!(duplicate.try_lock().is_ok());
        service.store(first.clone(), first.page(DataSource::Sgp, None, Vec::new()));
        assert!(service.cached(&first).is_some());
        assert!(service.cached(&other).is_none());
    }
    use crate::clients::sgp::models::SgpMatchHistory;

    #[test]
    fn game_result_rules() {
        let cases = [
            ("Abort_Unexpected", true, false, false, GameResult::Abort),
            ("GameComplete", false, true, false, GameResult::Remake),
            ("GameComplete", true, false, true, GameResult::Loss),
            ("GameComplete", true, false, false, GameResult::Win),
            ("GameComplete", false, false, false, GameResult::Loss),
        ];
        for (eog, win, remake, early, expected) in cases {
            assert_eq!(game_result(eog, win, remake, early), expected);
        }
    }

    #[test]
    fn converts_sgp_game_for_the_queried_player() {
        let json = r#"{"games":[{"metadata":{},"json":{
            "gameId":7,"queueId":420,"gameMode":"CLASSIC","gameCreation":1000,"gameVersion":"16.12.34.56",
            "gameDuration":1800,"endOfGameResult":"GameComplete","participants":[
              {"puuid":"other","championId":1,"win":false},
              {"puuid":"me","championId":103,"kills":5,"deaths":2,"assists":9,"win":true,
               "spell1Id":4,"spell2Id":14,"item0":3157,"totalMinionsKilled":150,
               "neutralMinionsKilled":12,"teamPosition":"MIDDLE"}]}}]}"#;
        let history: SgpMatchHistory = serde_json::from_str(json).unwrap();
        let game = history.games.into_iter().next().unwrap().json;
        let s = sgp_summary(game, "me").unwrap();
        assert_eq!((s.game_id, s.champion_id), (7, 103));
        assert_eq!(s.patch, "16.12");
        assert_eq!((s.kills, s.cs), (5, 162));
        assert_eq!(s.spells, [4, 14]);
        assert_eq!(s.items[0], 3157);
        assert_eq!(s.result, GameResult::Win);
        assert_eq!(s.position, "MIDDLE");
    }

    #[test]
    fn badges_best_player_of_each_team() {
        let json = r#"{"games":[{"metadata":{},"json":{
            "gameId":9,"queueId":2400,"gameMode":"KIWI","gameDuration":1200,
            "endOfGameResult":"GameComplete","participants":[
              {"puuid":"carry","teamId":100,"win":true,"kills":12,"deaths":2,"assists":8,
               "totalDamageDealtToChampions":40000,"goldEarned":14000,
               "playerAugment1":1205,"playerAugment2":0,"playerAugment3":1301},
              {"puuid":"mate","teamId":100,"win":true,"kills":2,"deaths":6,"assists":5,
               "totalDamageDealtToChampions":12000,"goldEarned":9000},
              {"puuid":"ace","teamId":200,"win":false,"kills":7,"deaths":5,"assists":4,
               "totalDamageDealtToChampions":30000,"goldEarned":11000},
              {"puuid":"feeder","teamId":200,"win":false,"kills":0,"deaths":10,"assists":2,
               "totalDamageDealtToChampions":8000,"goldEarned":7000}]}}]}"#;
        let summary = |puuid: &str| {
            let history: SgpMatchHistory = serde_json::from_str(json).unwrap();
            let game = history.games.into_iter().next().unwrap().json;
            sgp_summary(game, puuid).unwrap()
        };
        assert_eq!(summary("carry").badge, Some(Badge::Mvp));
        assert_eq!(summary("mate").badge, None);
        assert_eq!(summary("ace").badge, Some(Badge::Svp));
        assert_eq!(summary("feeder").badge, None);
        assert_eq!(summary("carry").augments, vec![1205, 1301]);
    }

    #[test]
    fn converts_lcu_game() {
        let json = r#"{"games":{"games":[{
            "gameId":8,"queueId":450,"gameMode":"ARAM","gameCreation":2000,
            "gameDuration":900,"participantIdentities":[
              {"participantId":1,"player":{"puuid":"me"}}],
            "participants":[{"participantId":1,"championId":22,"spell1Id":32,
              "spell2Id":4,"stats":{"kills":1,"deaths":8,"win":false,
              "gameEndedInEarlySurrender":true}}]}]}}"#;
        let history: LcuMatchHistory = serde_json::from_str(json).unwrap();
        let game = history.games.games.into_iter().next().unwrap();
        let s = lcu_summary(game, "me").unwrap();
        assert_eq!((s.game_id, s.champion_id, s.deaths), (8, 22, 8));
        assert_eq!(s.result, GameResult::Remake);
    }
}
