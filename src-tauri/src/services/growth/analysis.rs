use super::Game;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    n: usize,
    wins: usize,
    cs: f64,
    deaths: f64,
    kp: Option<f64>,
    mid: Option<f64>,
    mid_n: usize,
    leads: usize,
    converted: usize,
    behind: usize,
    comebacks: usize,
    lanes: usize,
    delta: Option<f64>,
    lp: i64,
    lp_n: usize,
}
fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = values.fold((0., 0), |(s, n), x| (s + x, n + 1));
    if n == 0 {
        return None;
    }
    Some(sum / n as f64)
}
fn stats(gs: &[&Game]) -> Stats {
    let mut s = Stats {
        n: gs.len(),
        ..Default::default()
    };
    s.kp = mean(gs.iter().filter_map(|g| g.kp));
    s.mid = mean(gs.iter().filter(|g| g.seconds >= 1200).filter_map(|g| {
        g.review
            .as_ref()
            .filter(|r| r.deaths.len() == g.kda[1] as usize)
            .map(|r| {
                s.mid_n += 1;
                r.mid as f64
            })
    }));
    s.delta = mean(gs.iter().filter_map(|g| {
        let (d, _) = g.review.as_ref()?.at(10)?;
        s.lanes += 1;
        if d >= 300 {
            s.leads += 1;
            s.converted += usize::from(g.win)
        }
        if d <= -300 {
            s.behind += 1;
            s.comebacks += usize::from(g.win)
        }
        Some(d as f64)
    }));
    for g in gs {
        s.wins += usize::from(g.win);
        if let Some(lp) = g.lp {
            s.lp += lp;
            s.lp_n += 1
        }
        s.cs += 60. * g.cs as f64 / g.seconds.max(1) as f64 / s.n as f64;
        s.deaths += 600. * g.kda[1] as f64 / g.seconds.max(1) as f64 / s.n as f64;
    }
    s
}

#[derive(Default, Serialize, Clone)]
pub struct Pair {
    pub hero: i64,
    pub enemy: i64,
    pub lane: String,
    pub n: usize,
    pub wins: usize,
    pub samples: usize,
    pub gold: i64,
    pub cs: i64,
}
pub(super) fn pairs(gs: &[&Game]) -> Vec<Pair> {
    let mut rows = BTreeMap::new();
    for g in gs {
        let Some(enemy) = g.enemy else { continue };
        let row = rows
            .entry((g.hero, enemy, &g.lane))
            .or_insert_with(|| Pair {
                hero: g.hero,
                enemy,
                lane: g.lane.clone(),
                ..Default::default()
            });
        row.n += 1;
        row.wins += usize::from(g.win);
        if let Some((gold, cs)) = g.review.as_ref().and_then(|r| r.at(10)) {
            row.gold += gold;
            row.cs += cs;
            row.samples += 1;
        }
    }
    let mut rows: Vec<_> = rows.into_values().collect();
    for row in &mut rows {
        if row.samples > 0 {
            row.gold /= row.samples as i64;
            row.cs /= row.samples as i64;
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.n));
    rows
}
pub fn ban(rows: &[Pair]) -> Option<i64> {
    let mut by_enemy = BTreeMap::new();
    for p in rows {
        let (n, w) = by_enemy.entry(p.enemy).or_insert((0usize, 0usize));
        *n += p.n;
        *w += p.wins;
    }
    by_enemy
        .into_iter()
        .filter(|(_, (n, w))| *n >= 5 && w * 2 < *n)
        .max_by_key(|(_, (n, w))| n - 2 * w)
        .map(|(id, _)| id)
}

#[derive(Serialize)]
struct Partner {
    key: String,
    together: Stats,
    apart: Stats,
    combos: Vec<(i64, i64, usize, usize)>,
    suggestion: Option<(i64, i64, usize, usize)>,
}
fn partners(gs: &[&Game]) -> Vec<Partner> {
    let valid: Vec<_> = gs.iter().copied().filter(|g| g.has_team()).collect();
    let mut groups: HashMap<&str, Vec<(&Game, i64)>> = HashMap::new();
    for &g in &valid {
        for (key, id) in &g.mates {
            groups.entry(key).or_default().push((g, *id));
        }
    }
    let mut groups: Vec<_> = groups.into_iter().filter(|(_, v)| v.len() >= 3).collect();
    groups.sort_by_key(|(k, v)| (std::cmp::Reverse(v.len()), *k));
    groups
        .into_iter()
        .take(10)
        .map(|(key, v)| {
            let mut counts = BTreeMap::new();
            for (g, id) in &v {
                let (n, w) = counts.entry((g.hero, *id)).or_insert((0, 0));
                *n += 1;
                *w += usize::from(g.win);
            }
            let mut combos: Vec<_> = counts
                .into_iter()
                .map(|((a, b), (n, w))| (a, b, n, w))
                .collect();
            combos.sort_by_key(|c| std::cmp::Reverse((c.2, c.3)));
            let apart = valid
                .iter()
                .copied()
                .filter(|g| !g.mates.iter().any(|(k, _)| k == key))
                .collect::<Vec<_>>();
            Partner {
                key: key.into(),
                together: stats(&v.iter().map(|x| x.0).collect::<Vec<_>>()),
                apart: stats(&apart),
                // Compare only repeated combinations. Shrink small samples toward 50%.
                suggestion: combos
                    .iter()
                    .copied()
                    .filter(|&(_, _, n, w)| n >= 5 && w * 2 > n)
                    .max_by_key(|&(_, _, n, w)| (w + 4) * 10000 / (n + 8)),
                combos,
            }
        })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    games: Vec<ReviewCard>,
    trend: Vec<Stats>,
    advice: Vec<String>,
    session_start: Option<i64>,
    session_end: Option<i64>,
    pub(super) goal: Option<super::goal::Progress>,
    total: usize,
    pub(super) pending_timelines: usize,
    pub(super) timelines_available: bool,
    pub(super) warning: String,
    overall: Stats,
    recent: Stats,
    previous: Stats,
    pairs: Vec<Pair>,
    ban: Option<i64>,
    partners: Vec<Partner>,
    styles: Vec<String>,
    session: Stats,
    first: Stats,
    later: Stats,
    by_order: Vec<Stats>,
    patches: Vec<(String, Stats)>,
    followed: Stats,
    other: Stats,
    heroes: Vec<(i64, Stats)>,
    weekly: Stats,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReviewCard {
    id: i64,
    at: i64,
    seconds: i64,
    hero: i64,
    lane: String,
    enemy: Option<i64>,
    patch: String,
    win: bool,
    kda: [i64; 3],
    cs: i64,
    kp: Option<f64>,
    lp: Option<i64>,
    recommended: Option<bool>,
    review: Option<super::review::Review>,
    notes: Vec<String>,
}
fn card(g: &Game, older: &[&Game]) -> ReviewCard {
    let mut notes = Vec::new();
    let history = older
        .iter()
        .copied()
        .filter(|p| p.hero == g.hero && p.lane == g.lane && !g.lane.is_empty())
        .take(20)
        .collect::<Vec<_>>();
    if let Some(r) = &g.review {
        if let Some((delta, cs)) = r.at(10) {
            let prior = history
                .iter()
                .filter_map(|g| g.review.as_ref()?.at(10).map(|p| p.0))
                .collect::<Vec<_>>();
            let mut note = format!("10 分钟经济差 {delta:+}，补刀差 {cs:+}");
            if prior.len() >= 3 {
                let better = prior.iter().filter(|&&d| d < delta).count();
                note.push_str(&format!(
                    "。经济差高于此前同英雄同路 {} 场中的 {better} 场",
                    prior.len()
                ));
            }
            notes.push(note);
            if let Some((later, _)) = r.at(20) {
                if delta >= 300 && later < 0 {
                    notes.push(
                        "个人经济从领先转为落后，建议回看 10 至 20 分钟的发育和阵亡节点".into(),
                    );
                }
                if delta <= -300 && later > 0 {
                    notes.push("20 分钟时已反超对位，可以回看这段时间的发育节奏".into());
                }
            }
        }
        if g.seconds >= 1200 && r.mid >= 2 && r.deaths.len() == g.kda[1] as usize {
            notes.push(format!(
                "10 至 20 分钟阵亡 {} 次，下局尝试控制在 1 次以内",
                r.mid
            ));
        }
    }
    if history.len() >= 3 {
        let s = stats(&history);
        let d = g.kda[1] as f64 * 600. / g.seconds.max(1) as f64;
        notes.push(format!(
            "本局每 10 分钟阵亡 {d:.1} 次，此前同英雄同路 {} 场均值 {:.1} 次",
            s.n, s.deaths
        ));
    }
    if notes.is_empty() {
        if let Some(kp) = g.kp {
            notes.push(format!("本局参与了团队 {:.0}% 的击杀", kp * 100.));
        }
    }
    ReviewCard {
        id: g.id,
        at: g.at,
        seconds: g.seconds,
        hero: g.hero,
        lane: g.lane.clone(),
        enemy: g.enemy,
        patch: g.patch.clone(),
        win: g.win,
        kda: g.kda,
        cs: g.cs,
        kp: g.kp,
        lp: g.lp,
        recommended: g.recommended,
        review: g.review.clone(),
        notes,
    }
}
const SESSION_GAP_MS: i64 = 45 * 60 * 1000;

// Split before filtering by lane so a role swap never resets a session.
fn by_order(all: &[Game], lane: &str) -> Vec<Stats> {
    let mut buckets: [Vec<&Game>; 4] = Default::default();
    let mut previous_end = None;
    let mut index = 0;
    for game in all.iter().rev() {
        if previous_end.is_none_or(|end| game.at - end > SESSION_GAP_MS) {
            index = 0;
        }
        if lane.is_empty() || game.lane == lane {
            buckets[index.min(3)].push(game);
        }
        index += 1;
        previous_end = Some(game.at + game.seconds * 1000);
    }
    buckets.iter().map(|b| stats(b)).collect()
}

fn latest_session<'a>(all: &'a [Game], lane: &str) -> &'a [Game] {
    // Keep the original game order, even when only the fourth game matches.
    all.chunk_by(|newer, older| newer.at - (older.at + older.seconds * 1000) <= SESSION_GAP_MS)
        .find(|session| lane.is_empty() || session.iter().any(|g| g.lane == lane))
        .unwrap_or_default()
}
pub(super) fn build(all: &[Game], lane: &str, warning: String) -> Report {
    let gs = all
        .iter()
        .filter(|g| lane.is_empty() || g.lane == lane)
        .collect::<Vec<_>>();
    let overall = stats(&gs);
    let mut styles = Vec::new();
    if overall.n >= 8 {
        if overall.kp.is_some_and(|k| k >= 0.65)
            && gs.iter().filter(|g| g.kp.is_some()).count() >= 8
        {
            styles.push("团队参与型 · 平均参团率 ≥ 65%".into())
        }
        if overall.deaths <= 1.2 {
            styles.push("稳健生存型 · 每 10 分钟死亡 ≤ 1.2 次".into())
        }
        if overall.deaths >= 2.5 {
            styles.push("高风险型 · 每 10 分钟死亡 ≥ 2.5 次".into())
        }
        if overall.lanes >= 8 && overall.leads * 2 >= overall.lanes {
            styles.push("前期压制型 · 至少半数对位在 10 分钟领先 300 金".into())
        }
    }
    let mut heroes = BTreeMap::new();
    let mut versions = vec![];
    for &g in &gs {
        heroes.entry(g.hero).or_insert_with(Vec::new).push(g);
        if !g.patch.is_empty() && !versions.contains(&g.patch) {
            versions.push(g.patch.clone())
        }
    }
    let mut heroes: Vec<_> = heroes.into_iter().map(|(id, v)| (id, stats(&v))).collect();
    heroes.sort_by_key(|(_, s)| std::cmp::Reverse(s.n));
    if heroes
        .first()
        .is_some_and(|(_, s)| overall.n >= 8 && s.n * 2 >= overall.n)
    {
        styles.push("英雄专精型 · 单英雄占比 ≥ 50%".into())
    }
    let patches = versions
        .into_iter()
        .map(|p| {
            let s = stats(
                &gs.iter()
                    .copied()
                    .filter(|g| g.patch == p)
                    .collect::<Vec<_>>(),
            );
            (p, s)
        })
        .collect();
    let pairs = pairs(&gs);
    let session = latest_session(all, lane);
    let subset = |v: &[Game]| {
        stats(
            &v.iter()
                .filter(|g| lane.is_empty() || g.lane == lane)
                .collect::<Vec<_>>(),
        )
    };
    let now = super::super::roster_relations::now_ms();
    let weekly = stats(
        &gs.iter()
            .copied()
            .filter(|g| g.at >= now - 604800000)
            .collect::<Vec<_>>(),
    );
    let split = session.len().saturating_sub(3);
    let sample = |flag| {
        stats(
            &gs.iter()
                .copied()
                .filter(|g| g.recommended == Some(flag))
                .collect::<Vec<_>>(),
        )
    };
    let recent = stats(&gs[..gs.len().min(10)]);
    let previous = stats(&gs[gs.len().min(10)..gs.len().min(20)]);
    let mut advice = vec![];
    if recent.mid_n >= 5 && recent.mid.is_some_and(|d| d >= 2.) {
        advice.push("最近有时间线的完整中期场均阵亡至少两次，建议优先练习中期生存".into());
    }
    if recent.lanes >= 5 && recent.delta.is_some_and(|d| d < -300.) {
        advice.push("近期 10 分钟平均落后超过 300 金，去对线档案找出重复出现的困难对位".into());
    }
    if previous.n >= 5 && recent.deaths > previous.deaths + 0.5 {
        advice.push(
            "与上一组相比，近期每 10 分钟阵亡增加超过 0.5 次，建议对比两组的首次阵亡时间".into(),
        );
    }
    if overall.leads >= 5 && overall.converted * 2 < overall.leads {
        advice.push("个人前期明显领先的对局中，获胜不足一半。可以先看领先后告负的比赛".into());
    }
    let first = subset(&session[split..]);
    let later = subset(&session[..split]);
    if first.n >= 3 && later.n >= 3 && later.deaths > first.deaths + 0.5 {
        advice.push("最近一次连续游戏中，后几局的阵亡频率高于前三局，可以休息一下再排".into());
    }
    Report {
        recent,
        previous,
        advice,
        first,
        later,
        goal: None,
        by_order: by_order(all, lane),
        trend: gs.chunks(10).take(12).map(stats).collect(),
        session_start: session.last().map(|g| g.at),
        session_end: session.first().map(|g| g.at + g.seconds * 1000),
        total: all.len(),
        timelines_available: false,
        pending_timelines: gs
            .iter()
            .filter(|g| g.review.is_none() && g.has_team())
            .count(),
        warning,
        overall,
        weekly,
        heroes,
        styles,
        patches,
        ban: (!lane.is_empty()).then(|| ban(&pairs)).flatten(),
        pairs,
        partners: partners(&gs),
        session: subset(session),
        followed: sample(true),
        other: sample(false),
        games: gs
            .iter()
            .enumerate()
            .map(|(i, g)| card(g, &gs[i + 1..]))
            .collect(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sessions_count_queue_order_before_filtering() {
        let game = |at, lane: &str| Game {
            at,
            seconds: 1200,
            lane: lane.into(),
            ..Default::default()
        };
        let gs = [
            game(9_000_000, "TOP"),
            game(2_000_000, "TOP"),
            game(0, "MIDDLE"),
        ];
        let report = build(&gs, "TOP", String::new());
        assert_eq!(report.by_order[0].n, 1);
        assert_eq!(report.by_order[1].n, 1);
        assert_eq!(report.session.n, 1);
        assert_eq!(report.overall.n, 2);
    }

    #[test]
    fn filtered_session_skips_unrelated_days_but_keeps_queue_order() {
        let games = [
            ("TOP", 14),
            ("MIDDLE", 7),
            ("TOP", 5),
            ("TOP", 3),
            ("TOP", 1),
        ]
        .map(|(lane, start)| Game {
            at: start * 1_000_000,
            seconds: 1200,
            lane: lane.into(),
            ..Default::default()
        });
        let report = build(&games, "MIDDLE", String::new());
        assert_eq!(report.session_start, Some(1_000_000));
        assert_eq!(report.session_end, Some(8_200_000));
        assert_eq!(
            (report.session.n, report.first.n, report.later.n),
            (1, 0, 1)
        );
        assert_eq!(build(&games, "UTILITY", String::new()).session_start, None);
    }

    #[test]
    fn masked_or_duplicate_teammates_do_not_inflate_partnerships() {
        for key in ["00000000-0000-0000-0000-000000000000", "a", ""] {
            let game = Game {
                mates: ["a", "b", "c", key].map(|name| (name.into(), 1)).to_vec(),
                ..Default::default()
            };
            let report = build(&vec![game; 3], "", String::new());
            assert!(report.partners.is_empty());
            assert_eq!(report.pending_timelines, 0);
            assert_eq!(report.overall.n, 3);
        }
    }

    #[test]
    fn partners_and_combos_only_compare_full_teams() {
        let mut games: Vec<_> = (0..6)
            .map(|i| Game {
                hero: 10,
                win: i < 4,
                seconds: 1300,
                mates: vec![
                    (if i == 5 { "other" } else { "duo" }.into(), 12),
                    (format!("a{i}"), 1),
                    (format!("b{i}"), 2),
                    (format!("c{i}"), 3),
                ],
                ..Default::default()
            })
            .collect();
        games.push(Game::default());
        let r = build(&games, "", String::new());
        assert_eq!(r.partners.len(), 1);
        let p = &r.partners[0];
        assert_eq!((p.together.n, p.apart.n), (5, 1));
        assert_eq!(p.suggestion, Some((10, 12, 5, 4)));
    }

    #[test]
    fn partial_timeline_is_excluded_from_midgame_average() {
        let g = Game {
            seconds: 1800,
            kda: [1, 4, 1],
            review: Some(super::super::review::Review::default()),
            ..Default::default()
        };
        assert_eq!(stats(&[&g]).mid, None);
    }

    #[test]
    fn sparse_data_is_not_zero() {
        let g = Game {
            hero: 1,
            enemy: Some(2),
            win: true,
            ..Default::default()
        };
        let r = build(&[g], "", String::new());
        assert_eq!(r.overall.mid, None);
        assert_eq!(r.overall.lanes, 0);
        assert_eq!(r.pairs[0].samples, 0);
        assert_eq!(r.overall.kp, None);
    }
    #[test]
    fn ban_needs_evidence() {
        let mut p = Pair {
            enemy: 4,
            n: 4,
            ..Default::default()
        };
        assert_eq!(ban(&[p.clone()]), None);
        p.n = 5;
        assert_eq!(ban(&[p]), Some(4));
    }
}
