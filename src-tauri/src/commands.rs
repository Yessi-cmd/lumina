use serde::Serialize;
use tauri::{AppHandle, State};

use crate::clients::lcu::models::Summoner;
use crate::config::Settings;
use crate::error::Result;
use crate::logging;
use crate::services;
use crate::services::auto_accept::Pending;
use crate::services::career::{Career, Range};
use crate::services::champion_assist::{BuildVariant, ChampionBuild, MatchupReport, TierEntry};
use crate::services::client_tools::{ChatStatus, Skin};
use crate::services::draft::Draft;
use crate::services::game_data::GameData;
use crate::services::game_detail::{GameDetail, PlayerBuild};
use crate::services::match_history::MatchHistoryPage;
use crate::services::player_profile::{PlayerProfile, ProfileContext};
use crate::services::rank_history::RankHistory;
use crate::services::ranked_champions::RankedChampions;
use crate::services::roster_insights::RosterInsights;
use crate::services::teammates::Teammates;
use crate::services::tilt::TiltWarning;
use crate::services::update_check::UpdateInfo;
use crate::state::ongoing::Roster;
use crate::state::{AppState, LcuSnapshot};

#[derive(Serialize)]
pub struct AppInfo {
    name: &'static str,
    version: &'static str,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: env!("CARGO_PKG_NAME"),
        version: env!("CARGO_PKG_VERSION"),
    }
}

/// Current LCU state; later changes arrive as `lcu://snapshot` events.
#[tauri::command]
pub fn lcu_snapshot(state: State<'_, AppState>) -> LcuSnapshot {
    state.lcu_snapshot()
}

#[tauri::command]
pub async fn relaunch_as_admin(app: AppHandle) -> Result<()> {
    services::elevation::relaunch_as_admin(app).await
}

#[tauri::command]
pub async fn lookup_summoner(state: State<'_, AppState>, riot_id: String) -> Result<Summoner> {
    let session = state.session()?;
    services::summoner::by_riot_id(&session, &riot_id).await
}

#[tauri::command]
pub async fn summoner_by_puuid(state: State<'_, AppState>, puuid: String) -> Result<Summoner> {
    let session = state.session()?;
    services::summoner::by_puuid(&session, &puuid).await
}

#[tauri::command]
pub async fn match_history(
    state: State<'_, AppState>,
    puuid: String,
    start: u32,
    count: u32,
    queue: Option<i64>,
) -> Result<MatchHistoryPage> {
    let session = state.session()?;
    let page = state
        .match_history
        .get_queue(&session, &puuid, start, count, queue)
        .await?;
    state.ensure_current_session(&session)?;
    Ok(page)
}

#[tauri::command]
pub async fn game_data(state: State<'_, AppState>) -> Result<GameData> {
    let session = state.session()?;
    services::game_data::get(&session).await
}

/// Current game's players; later changes arrive as `ongoing://roster` events.
#[tauri::command]
pub fn ongoing_roster(state: State<'_, AppState>) -> Option<Roster> {
    state.roster()
}

/// Win/loss, averages and tags for one player, judged in the context of the current game.
#[tauri::command]
pub async fn player_profile(
    state: State<'_, AppState>,
    puuid: String,
    champion_id: i64,
    queue_id: i64,
    position: String,
) -> Result<PlayerProfile> {
    let session = state.session()?;
    let mut champion_points = None;
    if champion_id > 0 {
        let points = services::champion_mastery::points(&session, &puuid, champion_id);
        champion_points = points.await;
    }
    let ctx = ProfileContext {
        champion_id,
        queue_id,
        position,
        champion_points,
    };
    let profile =
        services::player_profile::load(&state.match_history, &session, &puuid, &ctx).await?;
    state.ensure_current_session(&session)?;
    Ok(profile)
}

/// Premades, "met before", early-game tags and the 上等马 / 下等马 comparison for the roster.
#[tauri::command]
pub async fn roster_insights(
    state: State<'_, AppState>,
    detailed: Option<bool>,
) -> Result<RosterInsights> {
    services::roster_insights::load(&state, detailed.unwrap_or(true)).await
}

#[tauri::command]
pub fn settings(state: State<'_, AppState>) -> Settings {
    state.settings()
}

/// Turning auto accept off also cancels an accept that is already counting down.
#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Result<Settings> {
    let previous = state.settings().auto_select;
    let saved = state.set_settings(settings)?;
    if saved.auto_select != previous {
        state.auto_select.clear();
    }
    if !saved.auto_accept {
        services::auto_accept::cancel(&app);
    }
    let phase = state.lcu_snapshot().gameflow_phase;
    services::draft::on_phase(&app, &phase);
    services::overlay_window::on_phase(&app, &phase);
    Ok(saved)
}

/// Enemy lanes and counter picks in the current champ select; later changes arrive as
/// `overlay://draft` events.
#[tauri::command]
pub fn draft_state() -> Option<Draft> {
    services::draft::latest()
}

/// Career analysis of one player; `queue` narrows it to one mode, `champion` to one
/// champion.
#[tauri::command]
pub async fn career(
    state: State<'_, AppState>,
    puuid: String,
    queue: Option<i64>,
    range: Range,
    champion: Option<i64>,
) -> Result<Career> {
    let session = state.session()?;
    let history = &state.match_history;
    services::career::load(history, &session, &puuid, queue, range, champion).await
}

/// The teammates a player queues with most, and the record with and without them.
#[tauri::command]
pub async fn teammates(
    state: State<'_, AppState>,
    puuid: String,
    queue: Option<i64>,
    range: Range,
) -> Result<Teammates> {
    let session = state.session()?;
    let history = &state.match_history;
    services::teammates::load(history, &session, &puuid, queue, range).await
}

/// Online, away or invisible, and the status message.
#[tauri::command]
pub async fn chat_status(state: State<'_, AppState>) -> Result<ChatStatus> {
    let session = state.session()?;
    services::client_tools::chat_status(&session).await
}

/// `chat` (online), `away` or `offline` (invisible).
#[tauri::command]
pub async fn set_chat_availability(state: State<'_, AppState>, status: String) -> Result<()> {
    let session = state.session()?;
    services::client_tools::set_availability(&session, &status).await
}

#[tauri::command]
pub async fn set_chat_status_message(state: State<'_, AppState>, message: String) -> Result<()> {
    let session = state.session()?;
    services::client_tools::set_status_message(&session, &message).await
}

/// The skins of a champion, with which ones the player owns.
#[tauri::command]
pub async fn champion_skins(state: State<'_, AppState>, champion_id: i64) -> Result<Vec<Skin>> {
    let session = state.session()?;
    let summoner_id = services::client_tools::own_summoner_id(&state)?;
    services::client_tools::champion_skins(&session, summoner_id, champion_id).await
}

/// Skin id of the current career background; 0 when there is none.
#[tauri::command]
pub async fn profile_background(state: State<'_, AppState>) -> Result<i64> {
    let session = state.session()?;
    services::client_tools::profile_background(&session).await
}

#[tauri::command]
pub async fn set_profile_background(state: State<'_, AppState>, skin_id: i64) -> Result<()> {
    let session = state.session()?;
    services::client_tools::set_profile_background(&session, skin_id).await
}

/// Restarts the client window; the game keeps running.
#[tauri::command]
pub async fn restart_client(state: State<'_, AppState>) -> Result<()> {
    let session = state.session()?;
    services::client_tools::restart_client(&session).await
}

/// Ends a stuck game and rejoins it through the client's reconnect.
#[tauri::command]
pub async fn restart_game(state: State<'_, AppState>) -> Result<()> {
    let session = state.session()?;
    services::client_tools::restart_game(&state, &session).await
}

/// Recorded rank changes of `puuid` (default: the account seen last); later changes
/// arrive as `rank://updated` events.
#[tauri::command]
pub fn rank_history(state: State<'_, AppState>, puuid: Option<String>) -> Option<RankHistory> {
    state.ranks.history(puuid.as_deref())
}

/// The ranked losing-streak warning shown now, if any; later changes arrive as
/// `tilt://warning` events.
#[tauri::command]
pub fn tilt_state(state: State<'_, AppState>) -> Option<TiltWarning> {
    state.tilt.current()
}

#[tauri::command]
pub fn dismiss_tilt(app: AppHandle) {
    services::tilt::dismiss(&app);
}

/// Sends one message through the saved push settings.
#[tauri::command]
pub async fn push_test(state: State<'_, AppState>) -> Result<()> {
    let settings = state.settings();
    services::push::test(&settings).await
}

/// A teammate's most played champions in recent solo/duo games.
#[tauri::command]
pub async fn ranked_champions(
    state: State<'_, AppState>,
    puuid: String,
) -> Result<RankedChampions> {
    let session = state.session()?;
    services::ranked_champions::load(&state.match_history, &session, &puuid).await
}

/// Pending auto accept; later changes arrive as `auto-accept://state` events.
#[tauri::command]
pub fn auto_accept_state(state: State<'_, AppState>) -> Option<Pending> {
    state.auto_accept.pending()
}

#[tauri::command]
pub fn cancel_auto_accept(app: AppHandle) {
    services::auto_accept::cancel(&app);
}

#[tauri::command]
pub fn log_dir(app: AppHandle) -> Result<String> {
    Ok(logging::dir(&app)?.display().to_string())
}

#[tauri::command]
pub fn open_log_dir(app: AppHandle) -> Result<()> {
    logging::open_dir(&app)
}

/// Writes a frontend message (uncaught error, console warning) into the log file.
#[tauri::command]
pub fn log_frontend(level: String, message: String) {
    logging::frontend(&level, &message);
}

/// Every player of one finished game, for the expandable match history rows.
#[tauri::command]
pub async fn game_detail(state: State<'_, AppState>, game_id: i64) -> Result<GameDetail> {
    let session = state.session()?;
    let detail = state.game_details.get(&session, game_id).await?;
    state.ensure_current_session(&session)?;
    Ok(detail)
}

/// Personal recommendations from the current account's pool and champ-select state.
#[tauri::command]
pub async fn personal_recommendations(
    state: State<'_, AppState>,
    position: String,
    opponent_id: i64,
) -> Result<services::personal_draft::RecommendationReport> {
    services::personal_draft::recommend(&state, &position, opponent_id).await
}

/// Champions ranked for a position, from lolalytics at the configured rank filter.
#[tauri::command]
pub async fn champion_tier_list(
    state: State<'_, AppState>,
    position: String,
) -> Result<Vec<TierEntry>> {
    let session = state.session()?;
    let tier = state.settings().stats_tier;
    let assist = &state.champion_assist;
    assist.tier_list(&session, &position, &tier).await
}

#[tauri::command]
pub async fn champion_build(
    state: State<'_, AppState>,
    champion_id: i64,
    position: String,
) -> Result<ChampionBuild> {
    let session = state.session()?;
    let tier = state.settings().stats_tier;
    let assist = &state.champion_assist;
    assist.build(&session, champion_id, &position, &tier).await
}

/// Writes a build's runes and summoner spells into the client.
#[tauri::command]
pub async fn apply_build(
    state: State<'_, AppState>,
    title: String,
    variant: BuildVariant,
) -> Result<()> {
    let session = state.session()?;
    services::champion_assist::apply(&session, &title, &variant).await
}

/// Same-lane matchups of a champion from high-rank games, including against the
/// opponents' locked picks.
#[tauri::command]
pub async fn champion_matchups(
    state: State<'_, AppState>,
    champion_id: i64,
    position: String,
    enemies: Vec<i64>,
) -> Result<MatchupReport> {
    let session = state.session()?;
    let tier = state.settings().matchup_tier;
    let assist = &state.champion_assist;
    assist
        .matchups(&session, champion_id, &position, &enemies, &tier)
        .await
}

/// Item purchase and skill order of every player in one game, from the SGP timeline.
#[tauri::command]
pub async fn game_builds(state: State<'_, AppState>, game_id: i64) -> Result<Vec<PlayerBuild>> {
    let session = state.session()?;
    let builds = state.game_details.builds(&session, game_id).await?;
    state.ensure_current_session(&session)?;
    Ok(builds)
}

/// Newest release on GitHub against the running version.
#[tauri::command]
pub async fn check_update() -> Result<UpdateInfo> {
    services::update_check::check().await
}

#[tauri::command]
pub fn open_release(url: String) -> Result<()> {
    services::update_check::open_release(&url)
}

/// Downloads and runs the newest installer, then quits; progress arrives as
/// `update://progress` events.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<()> {
    services::update_check::install(&app).await
}

#[tauri::command]
pub async fn growth_report(
    state: State<'_, AppState>,
    queue: i64,
    lane: String,
    action: services::growth::Action,
    target: i64,
) -> Result<services::growth::Report> {
    services::growth::report(&state, queue, lane, action, target).await
}

#[tauri::command]
pub async fn growth_changes(
    state: State<'_, AppState>,
    queue: i64,
    lane: String,
) -> Result<services::growth::Impact> {
    services::growth::changes(&state, queue, lane).await
}

#[tauri::command]
pub fn growth_goal(
    state: State<'_, AppState>,
    queue: i64,
    lane: String,
    kind: Option<services::growth::GoalKind>,
    target: f64,
) -> Result<Option<services::growth::Progress>> {
    services::growth::set_goal(&state, queue, lane, kind, target)
}
