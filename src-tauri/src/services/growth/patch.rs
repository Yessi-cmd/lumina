//! Compare two public Data Dragon snapshots locally. No player identifiers leave the app.
use super::{identity, Game};
use crate::{
    error::{AppError, Result},
    state::AppState,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const BASE: &str = "https://ddragon.leagueoflegends.com";
type Fields = BTreeMap<String, String>;
type Catalog = BTreeMap<i64, Fields>;
struct Snapshot {
    version: String,
    champions: Catalog,
    items: Catalog,
}
struct Cache {
    expires_at: Instant,
    old: Snapshot,
    new: Snapshot,
}
static CACHE: Mutex<Option<Cache>> = Mutex::const_new(None);

#[derive(Serialize)]
pub struct Impact {
    from: String,
    to: String,
    stale: bool,
    covered: usize,
    sample: usize,
    rows: Vec<Change>,
}
#[derive(Serialize)]
struct Change {
    kind: &'static str,
    id: i64,
    count: usize,
    details: Vec<String>,
}
fn unavailable() -> AppError {
    AppError::Message("版本数据不完整，请稍后重试".into())
}

async fn load(http: &reqwest::Client, url: String) -> Result<Value> {
    // Retry only the failed public GET. Keep the other snapshots already in flight.
    let get = || http.get(&url).send();
    let response = match get().await.and_then(reqwest::Response::error_for_status) {
        Err(e) if e.is_connect() || e.status().is_some_and(|s| s.is_server_error()) => {
            tokio::time::sleep(Duration::from_millis(350)).await;
            get().await?.error_for_status()?
        }
        result => result?,
    };
    Ok(response.json().await?)
}

fn catalog(data: &Value, items: bool) -> Result<Catalog> {
    let mut catalog = Catalog::new();
    for (key, v) in data["data"].as_object().ok_or_else(unavailable)? {
        let Some(id) = (if items {
            Some(key.as_str())
        } else {
            v["key"].as_str()
        })
        .and_then(|s| s.parse().ok()) else {
            continue;
        };
        let mut fields = Fields::new();
        for (key, title) in [
            ("hp", "生命值"),
            ("hpperlevel", "成长生命"),
            ("mp", "法力值"),
            ("mpperlevel", "成长法力"),
            ("armor", "护甲"),
            ("armorperlevel", "成长护甲"),
            ("spellblock", "魔抗"),
            ("spellblockperlevel", "成长魔抗"),
            ("attackdamage", "攻击力"),
            ("attackdamageperlevel", "成长攻击"),
            ("attackspeed", "攻速"),
            ("attackspeedperlevel", "成长攻速"),
            ("attackrange", "攻击距离"),
            ("movespeed", "移动速度"),
            ("hpregen", "生命回复"),
            ("mpregen", "法力回复"),
            ("FlatPhysicalDamageMod", "攻击力"),
            ("FlatMagicDamageMod", "法强"),
            ("FlatHPPoolMod", "生命值"),
            ("FlatArmorMod", "护甲"),
            ("FlatSpellBlockMod", "魔抗"),
            ("PercentAttackSpeedMod", "攻速比例"),
            ("PercentCritChanceMod", "暴击比例"),
            ("FlatMovementSpeedMod", "移速"),
            ("FlatMPPoolMod", "法力值"),
        ] {
            if v["stats"][key].is_number() {
                fields.insert(title.into(), v["stats"][key].to_string());
            }
        }
        if items {
            if v["gold"]["total"].is_number() {
                fields.insert("总价".into(), v["gold"]["total"].to_string());
            }
        } else {
            for (i, slot) in ["Q", "W", "E", "R"].iter().enumerate() {
                for (field, title) in [("cooldownBurn", "冷却"), ("costBurn", "消耗")] {
                    if let Some(value) = v["spells"][i][field].as_str() {
                        fields.insert(format!("{slot} {title}"), value.into());
                    }
                }
            }
        }
        catalog.insert(id, fields);
    }
    if catalog.is_empty() {
        return Err(unavailable());
    }
    Ok(catalog)
}
async fn snapshot(http: &reqwest::Client, version: String) -> Result<Snapshot> {
    let path = format!("{BASE}/cdn/{version}/data/zh_CN");
    let (champs, items) = tokio::try_join!(
        load(http, format!("{path}/championFull.json")),
        load(http, format!("{path}/item.json"))
    )?;
    Ok(Snapshot {
        version,
        champions: catalog(&champs, false)?,
        items: catalog(&items, true)?,
    })
}
async fn fetch() -> Result<Cache> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(16))
        .build()?;
    let versions = load(&http, format!("{BASE}/api/versions.json")).await?;
    let mut versions = versions
        .as_array()
        .ok_or_else(unavailable)?
        .iter()
        .filter_map(Value::as_str)
        .filter(|v| v.split('.').count() == 3 && v.split('.').all(|n| n.parse::<u32>().is_ok()));
    let new = versions.next().ok_or_else(unavailable)?;
    let old = versions
        .find(|v| v.rsplit_once('.').map(|x| x.0) != new.rsplit_once('.').map(|x| x.0))
        .ok_or_else(unavailable)?;
    let (new, old) = tokio::try_join!(snapshot(&http, new.into()), snapshot(&http, old.into()))?;
    Ok(Cache {
        expires_at: Instant::now() + CACHE_TTL,
        old,
        new,
    })
}
fn diff(a: &Catalog, b: &Catalog, id: i64) -> Vec<String> {
    match (a.get(&id), b.get(&id)) {
        (Some(a), Some(b)) => a
            .keys()
            .chain(b.keys())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|k| a.get(*k) != b.get(*k))
            .map(|k| {
                format!(
                    "{k} {} → {}",
                    a.get(k).map_or("—", String::as_str),
                    b.get(k).map_or("—", String::as_str)
                )
            })
            .collect(),
        (Some(_), None) => vec!["新数据表未收录".into()],
        (None, Some(_)) => vec!["新数据表新增".into()],
        _ => vec![],
    }
}
fn personalize(data: &Cache, games: &[&Game]) -> Impact {
    let mut covered = HashSet::new();
    let mut rows = vec![];
    for kind in ["hero", "enemy", "item"] {
        let mut seen = BTreeMap::<i64, HashSet<i64>>::new();
        for g in games {
            let ids: &[i64] = match kind {
                "hero" => std::slice::from_ref(&g.hero),
                "enemy" => g.enemy.as_slice(),
                _ => &g.items,
            };
            for &id in ids.iter().filter(|&&i| i > 0) {
                seen.entry(id).or_default().insert(g.id);
            }
        }
        for (id, matches) in seen {
            let details = if kind == "item" {
                diff(&data.old.items, &data.new.items, id)
            } else {
                diff(&data.old.champions, &data.new.champions, id)
            };
            if !details.is_empty() {
                covered.extend(matches.iter().copied());
                rows.push(Change {
                    kind,
                    id,
                    count: matches.len(),
                    details,
                });
            }
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.count));
    Impact {
        from: data.old.version.clone(),
        to: data.new.version.clone(),
        sample: games.len(),
        stale: Instant::now() >= data.expires_at,
        covered: covered.len(),
        rows,
    }
}
const CACHE_TTL: Duration = Duration::from_secs(6 * 3600);

pub async fn changes(state: &AppState, queue: i64, lane: String) -> Result<Impact> {
    let session = state.session()?;
    let (account, _) = identity(state, queue)?;
    let mut guard = CACHE.lock().await;
    if guard
        .as_ref()
        .is_none_or(|c| Instant::now() >= c.expires_at)
    {
        let refresh = tokio::time::timeout(Duration::from_secs(25), fetch())
            .await
            .unwrap_or(Err(AppError::Timeout("版本数据请求")));
        match refresh {
            Ok(data) => *guard = Some(data),
            Err(e) if guard.is_none() => return Err(e),
            Err(e) => log::warn!("Using cached version data after refresh failed: {e}"),
        }
    }
    state.ensure_current_session(&session)?;
    if identity(state, queue)?.0 != account {
        return Err(AppError::NotConnected);
    }
    let games = state.growth.read(&account, queue)?;
    let sample = games
        .iter()
        .filter(|g| lane.is_empty() || lane == g.lane)
        .take(50)
        .collect::<Vec<_>>();
    Ok(personalize(
        guard.as_ref().ok_or_else(unavailable)?,
        &sample,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the live Riot CDN"]
    fn live_catalog() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let cache = runtime.block_on(fetch()).unwrap();
        for snapshot in [&cache.new, &cache.old] {
            assert!(snapshot.champions.contains_key(&103));
            assert!(snapshot.items.contains_key(&1001));
            assert!(snapshot.champions[&103].contains_key("Q 冷却"));
        }
    }

    #[test]
    fn only_counts_changed_games_once() {
        let old = catalog(
            &serde_json::json!({"data":{"Ahri":{"key":"103","stats":{"hp":580}}}}),
            false,
        )
        .unwrap();
        let new = catalog(
            &serde_json::json!({"data":{"Ahri":{"key":"103","stats":{"hp":590}}}}),
            false,
        )
        .unwrap();
        let snap = |champions| Snapshot {
            champions,
            items: Catalog::new(),
            version: String::new(),
        };
        let cache = Cache {
            expires_at: Instant::now() + CACHE_TTL,
            old: snap(old),
            new: snap(new),
        };
        let game = Game {
            hero: 103,
            enemy: Some(103),
            ..Game::default()
        };
        let impact = personalize(&cache, &[&game]);
        assert!(!impact.stale);
        let expired = Cache {
            expires_at: Instant::now(),
            ..cache
        };
        assert!(personalize(&expired, &[&game]).stale);
        assert_eq!(impact.covered, 1);
        assert_eq!(impact.rows.len(), 2);
        assert_eq!(impact.rows[0].details, ["生命值 580 → 590"]);
    }
}
