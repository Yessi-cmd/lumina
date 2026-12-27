//! Personal ranked history. Each account/region/queue owns a bounded local file.
mod analysis;
mod goal;
mod patch;
mod review;

use super::match_history::{entitlements_token, DataSource, GameResult, GameSummary};
use crate::{
    error::{AppError, Result},
    state::AppState,
};
pub use analysis::{ban, Pair, Report};
use futures_util::{stream, StreamExt};
pub use goal::{set_goal, GoalKind, Progress};
pub use patch::{changes, Impact};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Game {
    id: i64,
    at: i64,
    seconds: i64,
    patch: String,
    hero: i64,
    lane: String,
    enemy: Option<i64>,
    rival: Option<String>,
    win: bool,
    kda: [i64; 3],
    cs: i64,
    kp: Option<f64>,
    items: [i64; 7],
    mates: Vec<(String, i64)>,
    review: Option<review::Review>,
    #[serde(default)]
    attempts: u32,
    lp: Option<i64>,
    recommended: Option<bool>,
}

impl Game {
    /// A masked or repeated ID must not count as a recurring teammate.
    fn has_team(&self) -> bool {
        self.mates.len() == 4
            && self.mates.iter().enumerate().all(|(i, (key, hero))| {
                *hero > 0
                    && !key.is_empty()
                    && key != "00000000-0000-0000-0000-000000000000"
                    && !self.mates[..i].iter().any(|(other, _)| other == key)
            })
    }
}

fn summarize(g: &GameSummary, me: &str) -> Game {
    let mut rivals = g.participants.iter().filter(|p| {
        p.team_id != g.team_id
            && super::champion_assist::POSITIONS.contains(&g.position.as_str())
            && p.position == g.position
            && p.champion_id > 0
    });
    let opponent = rivals.next().filter(|_| {
        rivals.next().is_none()
            && g.participants
                .iter()
                .filter(|p| p.team_id == g.team_id && p.position == g.position)
                .count()
                == 1
    });
    let enemy = opponent.map(|p| p.champion_id);
    Game {
        id: g.game_id,
        at: g.created_at,
        seconds: g.duration,
        patch: g.patch.clone(),
        hero: g.champion_id,
        lane: g.position.clone(),
        enemy,
        rival: opponent
            .filter(|p| !p.puuid.is_empty())
            .map(|p| p.puuid.clone()),
        win: g.result == GameResult::Win,
        kda: [g.kills, g.deaths, g.assists],
        cs: g.cs,
        kp: g
            .metrics
            .as_ref()
            .filter(|m| m.team_size == 5)
            .map(|m| m.kill_participation),
        items: g.items,
        mates: g
            .participants
            .iter()
            .filter(|p| p.team_id == g.team_id && !p.puuid.is_empty() && p.puuid != me)
            .map(|p| (p.puuid.clone(), p.champion_id))
            .collect(),
        ..Default::default()
    }
}

/// The two sources don't share a page index. A remake, a different queue, or a
/// game without a participant still takes one slot in the upstream response.
#[derive(Default, Serialize, Deserialize)]
struct Cursor {
    head: Option<i64>,
    next: u32,
}
impl Cursor {
    fn advance(&mut self, start: u32, ids: &[i64]) {
        if ids.is_empty() {
            return;
        }
        let end = start.saturating_add(ids.len() as u32);
        if start == 0 {
            // Keep the existing frontier when new games are inserted at the head.
            // If the whole first page changed, restart rather than skipping a gap.
            self.next = self
                .head
                .and_then(|head| ids.iter().position(|&id| id == head))
                .map_or(end, |shift| end.max(self.next.saturating_add(shift as u32)));
            self.head = ids.first().copied().filter(|&id| id > 0);
        } else {
            self.next = end;
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct FileData {
    games: Vec<Game>,
    #[serde(default)]
    sgp: Cursor,
    #[serde(default)]
    lcu: Cursor,
}

impl FileData {
    fn decode(bytes: &[u8]) -> serde_json::Result<Self> {
        // Existing installs used a JSON array without paging metadata.
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'[') {
            Ok(Self {
                games: serde_json::from_slice(bytes)?,
                ..Default::default()
            })
        } else {
            serde_json::from_slice(bytes)
        }
    }
    fn offsets(&self, more: bool) -> (u32, u32) {
        if more {
            (self.sgp.next, self.lcu.next)
        } else {
            (0, 0)
        }
    }
    fn advance(&mut self, source: DataSource, start: u32, ids: &[i64]) {
        match source {
            DataSource::Sgp => self.sgp.advance(start, ids),
            DataSource::Lcu => self.lcu.advance(start, ids),
        }
    }
}

pub(super) struct DraftHistory {
    pub stats: HashMap<i64, (usize, usize)>,
    pub pairs: Vec<Pair>,
}

fn draft_history(games: &[Game], lane: &str) -> DraftHistory {
    // Familiarity is measured within 50 ranked games across all lanes.
    // Matchups are rarer, so use up to 100 games in this lane.
    let mut stats = HashMap::<i64, (usize, usize)>::new();
    for game in games.iter().take(50).filter(|g| g.lane == lane) {
        let row = stats.entry(game.hero).or_default();
        row.0 += 1;
        row.1 += usize::from(game.win);
    }
    let sample = games
        .iter()
        .filter(|g| g.lane == lane)
        .take(100)
        .collect::<Vec<_>>();
    DraftHistory {
        stats,
        pairs: analysis::pairs(&sample),
    }
}

pub struct Archive {
    dir: Option<PathBuf>,
    // A slow timeline batch must not block a refresh of the other queue.
    locks: [tokio::sync::Mutex<()>; 2],
    picks: Mutex<HashMap<(String, i64), Vec<i64>>>,
}
impl Archive {
    pub fn new(app: &AppHandle) -> Self {
        Self {
            dir: app.path().app_data_dir().ok().map(|d| d.join("growth")),
            locks: Default::default(),
            picks: Default::default(),
        }
    }
    pub fn remember(&self, account: &str, id: i64, heroes: Vec<i64>) {
        if id <= 0 || heroes.is_empty() {
            return;
        }
        let mut picks = self.picks.lock().unwrap_or_else(|e| e.into_inner());
        if picks.len() > 64 {
            picks.clear()
        }
        picks.insert((account.to_owned(), id), heroes);
    }
    fn path(&self, account: &str, queue: i64) -> Result<PathBuf> {
        let key = Sha256::digest(account.as_bytes());
        Ok(self
            .dir
            .as_ref()
            .ok_or_else(|| AppError::Message("无法访问成长档案目录".into()))?
            .join(format!("{key:x}-{queue}.json")))
    }
    fn read(&self, account: &str, queue: i64) -> Result<Vec<Game>> {
        Ok(self.load(account, queue)?.games)
    }
    fn load(&self, account: &str, queue: i64) -> Result<FileData> {
        match std::fs::read(self.path(account, queue)?) {
            Ok(data) => FileData::decode(&data)
                .map_err(|_| AppError::Message("成长档案格式异常，已保留原文件".into())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(FileData::default()),
            Err(e) => Err(e.into()),
        }
    }
    fn save(&self, account: &str, queue: i64, data: &FileData) -> Result<()> {
        let path = self.path(account, queue)?;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(
            &tmp,
            serde_json::to_vec(data).map_err(std::io::Error::other)?,
        )?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }
    pub(super) fn bp(
        &self,
        account: &str,
        queue: i64,
        lane: &str,
        fresh: &[GameSummary],
        me: &str,
    ) -> DraftHistory {
        let mut games = self.read(account, queue).unwrap_or_default();
        merge(&mut games, fresh, queue, me);
        draft_history(&games, lane)
    }
}
/// Preserve enriched rows across overlapping pages, partial client fallbacks and delayed LP.
fn merge(games: &mut Vec<Game>, incoming: &[GameSummary], queue: i64, me: &str) {
    for g in incoming.iter().filter(|g| {
        g.queue_id == queue
            && g.game_id > 0
            && g.champion_id > 0
            && g.duration > 0
            && matches!(g.result, GameResult::Win | GameResult::Loss)
    }) {
        let mut row = summarize(g, me);
        if let Some(old) = games.iter_mut().find(|r| r.id == row.id) {
            if row.has_team() {
                if row.rival == old.rival && row.lane == old.lane {
                    row.review = old.review.take();
                    row.attempts = old.attempts;
                }
                row.recommended = old.recommended;
                row.lp = old.lp;
                *old = row;
            }
        } else {
            games.push(row)
        }
    }
    games.sort_by_key(|g| std::cmp::Reverse(g.at));
    games.truncate(600);
}

fn identity(state: &AppState, queue: i64) -> Result<(String, String)> {
    if !matches!(queue, 420 | 440) {
        return Err(AppError::Message("仅支持排位".into()));
    }
    let snap = state.lcu_snapshot();
    let me = snap.summoner.ok_or(AppError::NotConnected)?.puuid;
    if me.is_empty() {
        return Err(AppError::NotConnected);
    }
    let platform = snap.client.and_then(|c| c.platform_id).unwrap_or_default();
    Ok((format!("{platform}:{me}"), me))
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Read,
    Refresh,
    Older,
    Timelines,
    Review,
}

async fn sync(
    state: &AppState,
    queue: i64,
    action: Action,
    target: i64,
    lane: &str,
) -> Result<String> {
    if action == Action::Read {
        return Ok(String::new());
    }
    if action == Action::Review && target <= 0 {
        return Err(AppError::Message("无效对局".into()));
    }
    let session = state.session()?;
    let (account, me) = identity(state, queue)?;
    let a = &state.growth;
    let _guard = a.locks[usize::from(queue == 440)].lock().await;
    state.ensure_current_session(&session)?;
    let mut data = a.load(&account, queue)?;
    let mut note = String::new();
    let more = action == Action::Older;
    let need_page = match action {
        Action::Refresh | Action::Older => true,
        Action::Review => !data.games.iter().any(|g| g.id == target && g.has_team()),
        _ => false,
    };
    if need_page {
        let (sgp_start, lcu_start) = data.offsets(more);
        let (page, ids) = state
            .match_history
            .archive_page(&session, &me, queue, sgp_start, lcu_start)
            .await?;
        data.advance(page.source, page.start, &ids);
        let previous = data.games.len();
        merge(&mut data.games, &page.games, queue, &me);
        if page.source == DataSource::Lcu {
            note = "客户端回退数据可能缺少对位、搭档和时间线".into();
        }
        if more && previous == data.games.len() {
            let status = if ids.is_empty() {
                "当前数据源没有更早的战绩"
            } else {
                "本页没有新增排位，可继续向前同步"
            };
            if !note.is_empty() {
                note.push_str(" · ")
            }
            note.push_str(status);
        }
    }
    let games = &mut data.games;
    {
        let picks = a.picks.lock().unwrap_or_else(|e| e.into_inner());
        for g in games.iter_mut() {
            if let Some(ids) = picks.get(&(account.clone(), g.id)) {
                g.recommended = Some(ids.contains(&g.hero));
            }
        }
    }
    if matches!(action, Action::Timelines | Action::Review) {
        let message = fill_timelines(state, &session, &me, games, lane, target).await;
        if !message.is_empty() {
            note = message
        }
    }
    state.ensure_current_session(&session)?;
    if identity(state, queue)?.0 != account {
        return Err(AppError::NotConnected);
    }
    attach_lp(state, &me, queue, games);
    a.save(&account, queue, &data)?;
    Ok(note)
}

async fn fill_timelines(
    state: &AppState,
    session: &crate::state::session::LcuSession,
    me: &str,
    games: &mut [Game],
    lane: &str,
    target: i64,
) -> String {
    let mut note = String::new();
    if let Some(client) = session.sgp.as_ref() {
        let mut todo: Vec<_> = games
            .iter_mut()
            .filter(|g| {
                g.review.is_none()
                    && g.has_team()
                    && (target == 0 || target == g.id)
                    && (lane.is_empty() || lane == g.lane)
            })
            .collect();
        // Unavailable old timelines must not keep blocking the next batch.
        todo.sort_by_key(|g| g.attempts);
        todo.truncate(8);
        if !todo.is_empty() {
            if let Ok(token) = entitlements_token(session).await {
                let requested = todo.len();
                let batch = todo
                    .into_iter()
                    .map(|g| {
                        g.attempts = g.attempts.saturating_add(1);
                        g.clone()
                    })
                    .collect::<Vec<_>>();
                let loaded = stream::iter(batch.into_iter().map(|g| {
                    let token = &token;
                    async move {
                        state.ensure_current_session(session).ok()?;
                        let details = tokio::time::timeout(
                            std::time::Duration::from_secs(5),
                            client.game_details(token, g.id),
                        )
                        .await
                        .ok()?
                        .ok()?;

                        review::extract(&details.json, &g, me).map(|r| (g.id, r))
                    }
                }))
                .buffer_unordered(2)
                .collect::<Vec<_>>()
                .await;
                let missing = requested - loaded.iter().flatten().count();
                if missing > 0 {
                    note = format!("{missing} 场时间线暂不可用，可在复盘中单独重试");
                }
                for (id, r) in loaded.into_iter().flatten() {
                    if let Some(g) = games.iter_mut().find(|g| g.id == id) {
                        g.review = Some(r)
                    }
                }
            } else {
                note = "时间线暂不可用，已保留基础战绩".into()
            }
        }
    }

    note
}

fn attach_lp(state: &AppState, me: &str, queue: i64, games: &mut [Game]) {
    let key = if queue == 420 { "solo" } else { "flex" };
    if let Some(history) = state.ranks.history(Some(me)) {
        let deltas: HashMap<_, _> = history
            .points
            .iter()
            .filter(|p| p.queue == key)
            .filter_map(|p| Some((p.game_id?, p.delta?)))
            .collect();
        for g in games {
            if let Some(delta) = deltas.get(&g.id) {
                g.lp = Some(*delta);
            }
        }
    }
}

pub async fn report(
    state: &AppState,
    queue: i64,
    lane: String,
    action: Action,
    target: i64,
) -> Result<Report> {
    let session = state.session()?;
    let (account, me) = identity(state, queue)?;
    let warning = sync(state, queue, action, target, &lane)
        .await
        .unwrap_or_else(|e| format!("同步失败，显示本地记录 · {e}"));
    state.ensure_current_session(&session)?;
    if identity(state, queue)?.0 != account {
        return Err(AppError::NotConnected);
    }
    let mut games = state.growth.read(&account, queue)?;
    attach_lp(state, &me, queue, &mut games);
    let mut result = analysis::build(&games, &lane, warning);
    result.timelines_available = session.sgp.is_some();
    if session.sgp.is_none() {
        result.pending_timelines = 0;
    }
    match goal::progress(state, &account, queue, &lane, &games) {
        Ok(goal) => result.goal = goal,
        Err(_) => {
            if !result.warning.is_empty() {
                result.warning.push_str(" · ");
            }
            result
                .warning
                .push_str("训练目标读取失败，其他统计不受影响");
        }
    }
    Ok(result)
}

pub fn on_end(app: &AppHandle, queue: i64, id: i64) {
    if !matches!(queue, 420 | 440) || id <= 0 {
        return;
    }
    let Ok(session) = app.state::<AppState>().session() else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        for wait in [3, 10, 20] {
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
            if state.ensure_current_session(&session).is_err() {
                return;
            }
            if sync(&state, queue, Action::Review, id, "").await.is_err() {
                continue;
            }
            let Ok((key, _)) = identity(&state, queue) else {
                return;
            };
            let Ok(gs) = state.growth.read(&key, queue) else {
                continue;
            };
            if let Some(g) = gs.iter().find(|g| g.id == id) {
                if g.review.is_none() && session.sgp.is_some() && wait < 20 {
                    continue;
                }
                if state.is_current_session(&session) {
                    let _ = app.emit("growth://ready", (queue, id));
                }
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paging_survives_filtered_pages_source_changes_and_restarts() {
        let mut data = FileData::decode(b" []").unwrap();
        data.advance(DataSource::Sgp, 0, &[4, 3, 2, 1]);
        data.advance(DataSource::Lcu, 0, &[7, 6, 5, 4, 3]);
        assert_eq!(data.offsets(true), (4, 5));
        assert!(data.games.is_empty());
        data.advance(DataSource::Lcu, 5, &[2, 1]);
        data.advance(DataSource::Sgp, 4, &[9, 8]);
        let mut data = FileData::decode(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(data.offsets(true), (6, 7));
        assert_eq!(data.offsets(false), (0, 0));
        data.advance(DataSource::Sgp, 0, &[6, 5, 4, 3]);
        assert_eq!(data.offsets(true), (8, 7));
        data.advance(DataSource::Sgp, 0, &[16, 15, 14, 13]);
        assert_eq!(data.offsets(true), (4, 7));
    }

    #[test]
    fn draft_limits_familiarity_before_filtering_by_lane() {
        let games = (0..120)
            .map(|index| Game {
                hero: 103,
                enemy: Some(157),
                lane: if index < 10 { "TOP" } else { "MIDDLE" }.into(),
                win: index % 2 == 0,
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let history = draft_history(&games, "MIDDLE");
        assert_eq!(history.stats[&103], (40, 20));
        assert_eq!(history.pairs[0].n, 100);
    }

    #[test]
    fn archives_round_trip_and_stay_separate() {
        let dir = std::env::temp_dir().join(format!(
            "lumina-growth-test-{}-{}",
            std::process::id(),
            super::super::roster_relations::now_ms()
        ));
        std::fs::create_dir(&dir).unwrap();
        let archive = Archive {
            dir: Some(dir.clone()),
            locks: Default::default(),
            picks: Default::default(),
        };
        let mut game = Game {
            id: 12,
            hero: 103,
            enemy: Some(157),
            seconds: 1800,
            lane: "MIDDLE".into(),
            ..Default::default()
        };
        archive
            .save(
                "a:me",
                420,
                &FileData {
                    games: vec![game.clone()],
                    ..Default::default()
                },
            )
            .unwrap();
        game.review = Some(review::Review {
            lane: vec![(10, 510, 6, 100)],
            ..Default::default()
        });
        archive
            .save(
                "a:me",
                420,
                &FileData {
                    games: vec![game],
                    ..Default::default()
                },
            )
            .unwrap();
        let history = archive.bp("a:me", 420, "MIDDLE", &[], "me");
        assert_eq!(history.pairs[0].gold, 510);
        assert_eq!(history.stats[&103], (1, 0));
        assert!(archive.bp("a:me", 420, "TOP", &[], "me").pairs.is_empty());
        assert!(archive.read("a:me", 440).unwrap().is_empty());
        assert!(archive.read("a:other", 420).unwrap().is_empty());
        assert!(archive.read("b:me", 420).unwrap().is_empty());
        std::fs::remove_file(archive.path("a:me", 420).unwrap()).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
