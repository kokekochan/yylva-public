//! Native quotas store used units and a cap. Omarchy's widget takes a
//! fraction. Keep the distinction at this boundary, including cached v10
//! records that predate normalization.
use super::{UsageLimit, UsageSnapshot, timestamp_ms};
use serde_json::{Value, json};

fn measure(v: &Value, key: &str) -> Option<f64> {
    let value = v.get(key)?;
    let n = value.as_f64().or_else(|| {
        let s = value.as_str()?.trim();
        if s.starts_with(['+', '-']) {
            return None;
        }
        s.parse::<f64>().ok()
    })?;
    (n.is_finite() && n >= 0.0).then_some(n)
}

fn points(n: f64) -> f64 {
    if n <= 1.0 { n * 100.0 } else { n }
}

pub(super) fn parse(item: &Value) -> UsageLimit {
    let fraction = measure(item, "percent");
    let used = measure(item, "used");
    let cap = measure(item, "limit").filter(|n| *n > 0.0);
    // A percentage can stand alone. It cannot supply a missing request count
    // or replace the real cap, which is often reported separately.
    let (value, limit, unit) = match (used, cap, fraction) {
        (None, None, Some(n)) => (points(n), 100.0, "percent"),
        (value, bound, _) => (
            value.unwrap_or_default(),
            bound.unwrap_or_default(),
            item["unit"].as_str().unwrap_or_default().trim(),
        ),
    };
    UsageLimit {
        name: ["label", "name", "title"]
            .into_iter()
            .filter_map(|k| item[k].as_str())
            .find(|s| !s.trim().is_empty())
            .unwrap_or("Usage")
            .to_owned(),
        used: value,
        limit,
        unit: unit.to_owned(),
        resets_at: timestamp_ms(item.get("resetsAt").or_else(|| item.get("resets_at"))),
    }
}

pub(super) fn import(snapshot: &mut UsageSnapshot, items: &[Value]) {
    snapshot.limits = items.iter().map(parse).collect();
    // v10 has a non-optional used field. Retain the presence of individual
    // measurements across cache writes without copying arbitrary extra keys.
    // Existing cached legacy rows already carry the original observations.
    if snapshot.metadata["legacy"]["limits"].is_array()
        || !items.iter().any(|v| {
            measure(v, "used").is_none() || v.get("percent").is_some() || v.get("title").is_some()
        })
    {
        return;
    }
    let rows = snapshot
        .limits
        .iter()
        .zip(items)
        .map(|(limit, raw)| display(limit, Some(raw)))
        .collect();
    if !snapshot.metadata.is_object() {
        snapshot.metadata = json!({});
    }
    if !snapshot.metadata["legacy"].is_object() {
        snapshot.metadata["legacy"] = json!({});
    }
    snapshot.metadata["legacy"]["limits"] = Value::Array(rows);
}

fn fraction(limit: &UsageLimit) -> Option<f64> {
    if !limit.used.is_finite() || limit.used < 0.0 {
        return None;
    }
    let denominator = if limit.limit > 0.0 {
        limit.limit
    } else {
        match limit.unit.to_ascii_lowercase().as_str() {
            "percent" | "percentage" | "%" => 100.0,
            "ratio" | "fraction" => 1.0,
            _ => return None,
        }
    };
    let ratio = limit.used / denominator;
    ratio.is_finite().then_some(ratio)
}

pub(super) fn display(native: &UsageLimit, original: Option<&Value>) -> Value {
    // Reinterpret legacy percentages from their original record. Old caches
    // stored both 0.42 and 42 as "used out of 100".
    let raw = original.filter(|r| r.is_object());
    let from_legacy = raw.map(parse);
    let limit = from_legacy.as_ref().unwrap_or(native);
    let mut entry = json!({
        "label": limit.name,
        "unit": limit.unit,
        "resetsAt": limit.resets_at
    });
    if let Some(title) = raw
        .and_then(|v| v["title"].as_str())
        .filter(|s| !s.is_empty())
    {
        entry["title"] = json!(title);
    }
    if limit.limit.is_finite() && limit.limit > 0.0 {
        entry["limit"] = json!(limit.limit);
    }
    let measured = raw.is_none_or(|v| {
        measure(v, "used").is_some()
            || (measure(v, "percent").is_some() && measure(v, "limit").unwrap_or_default() == 0.0)
    });
    if measured && limit.used.is_finite() && limit.used >= 0.0 {
        entry["used"] = json!(limit.used);
    }
    let ratio = measured.then(|| fraction(limit)).flatten().or_else(|| {
        let n = measure(raw?, "percent")?;
        Some(if n > 1.0 { n / 100.0 } else { n })
    });
    if let Some(value) = ratio {
        entry["percent"] = json!(value);
    }
    entry
}

pub(super) fn accounts(accounts: &Value) -> Value {
    let mut result = accounts.clone();
    if let Some(rows) = result.as_array_mut() {
        for account in rows {
            if let Some(limits) = account.get_mut("limits").and_then(Value::as_array_mut) {
                for item in limits {
                    *item = display(&parse(item), Some(item));
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{legacy_record, parse_records};

    #[test]
    fn native_caps_native_percent_and_uncapped_counters_are_distinct() {
        let data = json!({"source":"native","provider_id":"sample","collected_at":100,
        "limits":[
            {"name":"Weekly","used":42,"limit":100,"unit":"percent"},
            {"name":"Hour","used":105,"limit":100,"unit":"requests"},
            {"name":"Lifetime","used":5400,"unit":"tokens"},
            {"name":"Day","used":23,"unit":"percent"}
        ]});
        let record = legacy_record(&parse_records(&data, "file")[0]);
        let rows = &record["limits"];
        assert_eq!(rows[0]["percent"], 0.42);
        assert!(rows[0].get("title").is_none());
        assert_eq!(rows[1]["percent"], 1.05);
        assert_eq!(rows[2]["used"], 5400.0);
        assert!(rows[2].get("percent").is_none());
        assert_eq!(rows[3]["percent"], 0.23);
    }

    #[test]
    fn missing_counts_remain_unknown_across_native_legacy_and_cache_reads() {
        let limits = json!([
            {"name":"Missing","limit":2000,"secret":"omit"},
            {"name":"Empty","used":0,"limit":"2000"},
            {"name":"Partial","limit":2000,"percent":42,"unit":"requests"},
            {"name":"No cap","used":"4","percent":"0.4","unit":"calls"},
            {"name":"Share","percent":"42","unit":"tokens"},
            {"name":"Labeled","used":"5.5","unit":" Percentage "},
            {"name":"Counted","used":2,"limit":8,"percent":44},
            {"name":"Reset","resets_at":"2027-01-15T09:00:00.500+01:00"}
        ]);
        for data in [
            json!({"source":"native","provider_id":"sample","collected_at":1800000000000_i64,
                "limits":limits,"metadata":{"stats":{"todayPrompts":1}}}),
            json!({"providerId":"sample","limits":limits,"todayPrompts":1}),
        ] {
            let snapshot = parse_records(&data, "file").remove(0);
            let cache = serde_json::to_value(snapshot).unwrap();
            assert!(!cache.to_string().contains("omit"));
            let restored = parse_records(&cache, "file");
            let record = legacy_record(&restored[0]);
            assert_eq!(record["todayPrompts"], 1);
            let rows = &record["limits"];
            assert_eq!(rows[0]["limit"], 2000.0);
            assert!(rows[0].get("percent").is_none());
            assert!(rows[0].get("used").is_none());
            assert_eq!(rows[1]["percent"], 0.0);
            assert_eq!(rows[2]["percent"], 0.42);
            assert_eq!(rows[2]["limit"], 2000.0);
            assert!(rows[2].get("used").is_none());
            assert_eq!(rows[3]["percent"], 0.4);
            assert_eq!(rows[3]["used"], 4.0);
            assert!(rows[3].get("limit").is_none());
            assert_eq!(rows[4]["unit"], "percent");
            assert_eq!(rows[4]["percent"], 0.42);
            assert_eq!(rows[5]["percent"], 0.055);
            assert_eq!(rows[6]["percent"], 0.25);
            assert_eq!(rows[7]["resetsAt"], 1800000000500_i64);
        }
    }

    #[test]
    fn legacy_exports_with_a_source_and_snake_case_id_keep_their_stats() {
        let value = json!({"source":"cached","provider_id":"sample",
            "fetchedAt":"1800000000000","todayPrompts":3,
            "limits":[{"label":"Day","limit":200}]});
        let record = legacy_record(&parse_records(&value, "file")[0]);
        assert_eq!(record["fetchedAt"], 1800000000000_i64);
        assert_eq!(record["todayPrompts"], 3);
        assert!(record["limits"][0].get("percent").is_none());
    }

    #[test]
    fn malformed_counts_are_not_measurements() {
        for used in [
            json!(false),
            json!(null),
            json!(""),
            json!(" "),
            json!("-2"),
            json!(-2),
            json!("NaN"),
            json!("inf"),
            json!("1e500"),
        ] {
            let item = json!({"name":"Day","used":used,"limit":"4e2"});
            let row = display(&parse(&item), Some(&item));
            assert_eq!(row["limit"], 400.0);
            assert!(row.get("used").is_none());
            assert!(row.get("percent").is_none());
        }
    }

    #[test]
    fn legacy_accounts_fractions_percent_points_and_titles_survive_two_passes() {
        let data = json!({"providerId":"claude", "name":"Claude", "ready":true, "limits":[
            {"label":"Weekly","percent":0.42},{"title":"Fable Weekly","percent":42},
            {"label":"Missing","percent":null},{"label":"Daily","used":120,"limit":100}
        ],"accounts":[{"id":"one","limits":[{"label":"Session","percent":0.12},
            {"label":"Weekly","used":45,"limit":60,"unit":"calls"}]}]});
        let mut snapshots = parse_records(&data, "file");
        let s = &mut snapshots[0];
        s.limits[0].used = 0.42; // old cached shape
        let first = legacy_record(s);
        let second = legacy_record(&parse_records(&first, "file")[0]);
        for record in [first, second] {
            assert_eq!(record["source"], "file");
            assert_eq!(record["name"], "Claude");
            assert_eq!(record["limits"][0]["percent"], 0.42);
            assert_eq!(record["limits"][1]["percent"], 0.42);
            assert_eq!(record["limits"][1]["title"], "Fable Weekly");
            assert!(record["limits"][2].get("percent").is_none());
            assert_eq!(record["limits"][3]["percent"], 1.2);
            assert_eq!(record["accounts"][0]["limits"][0]["percent"], 0.12);
            assert_eq!(record["accounts"][0]["limits"][1]["percent"], 0.75);
        }
    }
}
