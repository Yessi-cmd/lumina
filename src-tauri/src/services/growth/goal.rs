use super::{identity, Game};
use crate::{
    error::{AppError, Result},
    state::AppState,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum GoalKind {
    Cs,
    Deaths,
    Participation,
}

#[derive(Serialize, Deserialize)]
struct Goal {
    start: i64,
    kind: GoalKind,
    target: f64,
}
#[derive(Serialize)]
pub struct Progress {
    start: i64,
    kind: GoalKind,
    target: f64,
    played: usize,
    measured: usize,
    met: usize,
}

fn path(state: &AppState, account: &str, queue: i64, lane: &str) -> Result<PathBuf> {
    if !lane.is_empty() && !crate::services::champion_assist::POSITIONS.contains(&lane) {
        return Err(AppError::Message("无效分路".into()));
    }
    Ok(state
        .growth
        .path(account, queue)?
        .with_extension(format!("{lane}.goal.json")))
}
pub fn set_goal(
    state: &AppState,
    queue: i64,
    lane: String,
    kind: Option<GoalKind>,
    target: f64,
) -> Result<Option<Progress>> {
    let (account, _) = identity(state, queue)?;
    let file = path(state, &account, queue, &lane)?;
    let Some(kind) = kind else {
        return match fs::remove_file(file) {
            Ok(()) => Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        };
    };
    let max = match kind {
        GoalKind::Cs => 15.0,
        GoalKind::Deaths => 10.0,
        GoalKind::Participation => 100.0,
    };
    if !(0.0..=max).contains(&target) {
        return Err(AppError::Message("无效目标".into()));
    }
    let goal = Goal {
        start: super::super::roster_relations::now_ms(),
        kind,
        target,
    };
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("tmp");
    fs::write(
        &tmp,
        serde_json::to_vec(&goal).map_err(std::io::Error::other)?,
    )?;
    fs::rename(tmp, file)?;
    Ok(Some(measure(goal, &lane, &[])))
}

fn measure(goal: Goal, lane: &str, games: &[Game]) -> Progress {
    let mut progress = Progress {
        kind: goal.kind,
        target: goal.target,
        start: goal.start,
        played: 0,
        measured: 0,
        met: 0,
    };
    // The archive is newest first. Only the first ten starts after accepting the goal count.
    for g in games
        .iter()
        .rev()
        .filter(|g| g.at >= goal.start && (lane.is_empty() || g.lane == lane))
        .take(10)
    {
        progress.played += 1;
        let met = match goal.kind {
            GoalKind::Cs => g.cs as f64 * 60. / g.seconds as f64 >= goal.target,
            GoalKind::Deaths => g.kda[1] as f64 * 600. / g.seconds as f64 <= goal.target,
            GoalKind::Participation => {
                if let Some(kp) = g.kp {
                    kp * 100. >= goal.target
                } else {
                    continue;
                }
            }
        };
        progress.measured += 1;
        progress.met += usize::from(met);
    }
    progress
}
pub(super) fn progress(
    state: &AppState,
    account: &str,
    queue: i64,
    lane: &str,
    games: &[Game],
) -> Result<Option<Progress>> {
    let data = match fs::read(path(state, account, queue, lane)?) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let goal = serde_json::from_slice(&data).map_err(std::io::Error::other)?;
    Ok(Some(measure(goal, lane, games)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skips_missing_participation_and_stops_at_ten() {
        let games = (0..15)
            .rev()
            .map(|at| Game {
                at,
                kp: (at != 3).then_some(if at < 12 { 0.8 } else { 0.2 }),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let p = measure(
            Goal {
                start: 2,
                kind: GoalKind::Participation,
                target: 60.,
            },
            "",
            &games,
        );
        assert_eq!((p.played, p.measured, p.met), (10, 9, 9));
    }
}
