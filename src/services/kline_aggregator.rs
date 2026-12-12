use std::fmt;
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChartTimeframe {
    #[serde(rename = "1m")]
    M1,
    #[serde(rename = "3m")]
    M3,
    #[serde(rename = "5m")]
    M5,
    #[serde(rename = "15m")]
    M15,
    #[serde(rename = "30m")]
    M30,
    #[serde(rename = "1h")]
    H1,
    #[serde(rename = "2h")]
    H2,
    #[serde(rename = "4h")]
    H4,
    #[serde(rename = "1d")]
    D1,
    #[serde(rename = "1w")]
    W1,
}

pub const WEEK_EPOCH_OFFSET: i64 = 345_600; // 1970-01-05T00:00:00Z (Monday)

impl ChartTimeframe {
    pub const ALL: [ChartTimeframe; 10] = [
        Self::M1,
        Self::M3,
        Self::M5,
        Self::M15,
        Self::M30,
        Self::H1,
        Self::H2,
        Self::H4,
        Self::D1,
        Self::W1,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::M1 => "1m",
            Self::M3 => "3m",
            Self::M5 => "5m",
            Self::M15 => "15m",
            Self::M30 => "30m",
            Self::H1 => "1h",
            Self::H2 => "2h",
            Self::H4 => "4h",
            Self::D1 => "1d",
            Self::W1 => "1w",
        }
    }

    pub const fn seconds(self) -> i64 {
        match self {
            Self::M1 => 60,
            Self::M3 => 180,
            Self::M5 => 300,
            Self::M15 => 900,
            Self::M30 => 1_800,
            Self::H1 => 3_600,
            Self::H2 => 7_200,
            Self::H4 => 14_400,
            Self::D1 => 86_400,
            Self::W1 => 604_800,
        }
    }

    pub const fn bucket_start(self, timestamp_secs: i64) -> i64 {
        let tf_secs = self.seconds();
        match self {
            Self::W1 => timestamp_secs
                .saturating_sub(WEEK_EPOCH_OFFSET)
                .div_euclid(tf_secs)
                .saturating_mul(tf_secs)
                .saturating_add(WEEK_EPOCH_OFFSET),
            _ => timestamp_secs.div_euclid(tf_secs).saturating_mul(tf_secs),
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::M1 => 0,
            Self::M3 => 1,
            Self::M5 => 2,
            Self::M15 => 3,
            Self::M30 => 4,
            Self::H1 => 5,
            Self::H2 => 6,
            Self::H4 => 7,
            Self::D1 => 8,
            Self::W1 => 9,
        }
    }
}

impl fmt::Display for ChartTimeframe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unsupported chart timeframe: {0}")]
pub struct ParseTimeframeError(String);

impl FromStr for ChartTimeframe {
    type Err = ParseTimeframeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "1m" => Ok(Self::M1),
            "3m" => Ok(Self::M3),
            "5m" => Ok(Self::M5),
            "15m" => Ok(Self::M15),
            "30m" => Ok(Self::M30),
            "1h" => Ok(Self::H1),
            "2h" => Ok(Self::H2),
            "4h" => Ok(Self::H4),
            "1d" => Ok(Self::D1),
            "1w" => Ok(Self::W1),
            other => Err(ParseTimeframeError(other.to_string())),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandleBar {
    pub time: i64,
    #[serde(with = "rust_decimal::serde::str")]
    pub open: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub high: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub low: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub close: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub volume: Decimal,
    pub is_closed: bool,
}

#[derive(Clone, Debug, Default)]
struct TimeframeState {
    current_bucket: Option<i64>,
    base: Option<CandleBar>,
    last_live: Option<CandleBar>,
    last_committed_1m_time: Option<i64>,
}

impl TimeframeState {
    fn update(&mut self, tf: ChartTimeframe, bar_1m: CandleBar) -> Option<CandleBar> {
        let bar_1m_min = bar_1m.time.div_euclid(60) * 60;
        if self.last_committed_1m_time.is_some_and(|last| bar_1m_min <= last) {
            return None;
        }

        let tf_secs = tf.seconds();
        let bucket_time = tf.bucket_start(bar_1m.time);

        if self.current_bucket != Some(bucket_time) {
            self.current_bucket = Some(bucket_time);
            self.base = None;
        }

        let tf_closed = bar_1m.is_closed && (bar_1m_min + 60 == bucket_time + tf_secs);
        let live = match self.base {
            Some(base) => CandleBar {
                time: bucket_time,
                open: base.open,
                high: base.high.max(bar_1m.high),
                low: base.low.min(bar_1m.low),
                close: bar_1m.close,
                volume: base.volume + bar_1m.volume,
                is_closed: tf_closed,
            },
            None => CandleBar {
                time: bucket_time,
                open: bar_1m.open,
                high: bar_1m.high,
                low: bar_1m.low,
                close: bar_1m.close,
                volume: bar_1m.volume,
                is_closed: tf_closed,
            },
        };

        self.last_live = Some(live);

        if bar_1m.is_closed {
            self.base = Some(live);
            self.last_committed_1m_time = Some(bar_1m_min);
        }

        Some(live)
    }
}

#[derive(Clone, Debug, Default)]
pub struct MultiTfAggregator {
    states: [TimeframeState; ChartTimeframe::ALL.len()],
}

impl MultiTfAggregator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(&mut self, bar_1m: CandleBar) -> Vec<(ChartTimeframe, CandleBar)> {
        let mut updates = Vec::with_capacity(ChartTimeframe::ALL.len());

        for tf in ChartTimeframe::ALL {
            if let Some(live) = self.states[tf.index()].update(tf, bar_1m) {
                updates.push((tf, live));
            }
        }

        updates
    }

    pub fn current_bar(&self, tf: ChartTimeframe) -> Option<&CandleBar> {
        self.states[tf.index()].last_live.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).expect("valid decimal")
    }

    fn bar(time: i64, o: &str, h: &str, l: &str, c: &str, v: &str, is_closed: bool) -> CandleBar {
        CandleBar {
            time,
            open: dec(o),
            high: dec(h),
            low: dec(l),
            close: dec(c),
            volume: dec(v),
            is_closed,
        }
    }

    #[test]
    fn timeframe_parsing_and_seconds() {
        for (raw, expected, secs) in [
            ("1m", ChartTimeframe::M1, 60),
            ("3m", ChartTimeframe::M3, 180),
            ("5m", ChartTimeframe::M5, 300),
            ("15m", ChartTimeframe::M15, 900),
            ("30m", ChartTimeframe::M30, 1_800),
            ("1h", ChartTimeframe::H1, 3_600),
            ("2h", ChartTimeframe::H2, 7_200),
            ("4h", ChartTimeframe::H4, 14_400),
            ("1d", ChartTimeframe::D1, 86_400),
            ("1w", ChartTimeframe::W1, 604_800),
        ] {
            let parsed: ChartTimeframe = raw.parse().expect("valid timeframe");
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), raw);
            assert_eq!(parsed.to_string(), raw);
            assert_eq!(parsed.seconds(), secs);
        }

        assert!("6h".parse::<ChartTimeframe>().is_err());
    }

    #[test]
    fn intra_minute_updates_do_not_double_count_volume() {
        let mut agg = MultiTfAggregator::new();
        let base_ts = 1_700_000_100; // divisible by 300 -> 1700000100

        // First minute closes with volume 10
        let out = agg.update(bar(base_ts, "100", "105", "99", "103", "10", true));
        assert_eq!(out.len(), 10);

        // Second minute receives multiple live ticks before closing
        agg.update(bar(base_ts + 60, "103", "106", "102", "104", "2.5", false));
        agg.update(bar(base_ts + 60, "103", "108", "101", "107", "4.0", false));
        agg.update(bar(base_ts + 60, "103", "108", "100", "105", "6.25", false));

        let m5 = agg.current_bar(ChartTimeframe::M5).expect("5m bar");
        assert_eq!(m5.time, base_ts);
        assert_eq!(m5.open, dec("100"));
        assert_eq!(m5.high, dec("108"));
        assert_eq!(m5.low, dec("99"));
        assert_eq!(m5.close, dec("105"));
        assert_eq!(m5.volume, dec("16.25"));
        assert!(!m5.is_closed);

        // Second minute finally closes with volume 7.5
        agg.update(bar(base_ts + 60, "103", "109", "100", "106", "7.5", true));
        let m5 = agg.current_bar(ChartTimeframe::M5).expect("5m bar");
        assert_eq!(m5.volume, dec("17.5"));
        assert_eq!(m5.high, dec("109"));
        assert!(!m5.is_closed);
    }

    #[test]
    fn rollover_across_5m_15m_1h_and_1d_utc_boundaries() {
        let mut agg = MultiTfAggregator::new();
        // 2026-01-02T00:00:00Z = 1767312000 (divisible by 86400)
        let day_start = 1_767_312_000_i64;
        // Start at 23:55:00 of previous day
        let prev_day_last_5m = day_start - 300;

        for i in 0..5 {
            let t = prev_day_last_5m + i * 60;
            let updates = agg.update(bar(t, "100", "110", "90", "105", "1", true));
            let is_last_of_day = i == 4;

            for (tf, candle) in updates {
                match tf {
                    ChartTimeframe::M1 => assert!(candle.is_closed),
                    ChartTimeframe::M3 => {
                        // 23:55 -> 23:54..23:57 (closes at 23:56, i=1); 23:57..24:00 (closes at 23:59, i=4)
                        assert_eq!(candle.is_closed, i == 1 || i == 4, "tf={tf} i={i}");
                    }
                    ChartTimeframe::M5
                    | ChartTimeframe::M15
                    | ChartTimeframe::M30
                    | ChartTimeframe::H1
                    | ChartTimeframe::H2
                    | ChartTimeframe::H4
                    | ChartTimeframe::D1 => {
                        assert_eq!(candle.is_closed, is_last_of_day, "tf={tf} i={i}");
                    }
                    ChartTimeframe::W1 => {
                        // 2026-01-02 is Friday, so weekly bar does not close at 2026-01-02T00:00:00Z
                        assert!(!candle.is_closed, "tf={tf} i={i}");
                    }
                }
            }
        }

        // First minute of new UTC day rolls over all timeframes except W1 (which stays in the same week)
        let first_new_day = agg.update(bar(day_start, "200", "205", "195", "202", "3", true));
        assert_eq!(first_new_day.len(), 10);
        for (tf, candle) in first_new_day {
            if tf == ChartTimeframe::W1 {
                // 2025-12-29T00:00:00Z (Monday) = 1766966400
                assert_eq!(candle.time, 1_766_966_400);
                assert_eq!(candle.open, dec("100"));
                assert_eq!(candle.volume, dec("8"));
                assert!(!candle.is_closed);
            } else {
                assert_eq!(candle.time, day_start, "tf={tf} should roll to new day bucket");
                assert_eq!(candle.open, dec("200"));
                assert_eq!(candle.volume, dec("3"));
                assert_eq!(candle.is_closed, tf == ChartTimeframe::M1);
            }
        }

        // Advance to minute 4 of the new day (5m closes; 3m closed at i=2; 15m..1w stay open)
        for i in 1..5 {
            let t = day_start + i * 60;
            let updates = agg.update(bar(t, "202", "206", "201", "204", "2", true));
            for (tf, candle) in updates {
                match tf {
                    ChartTimeframe::M1 => assert!(candle.is_closed),
                    ChartTimeframe::M3 => assert_eq!(candle.is_closed, i == 2),
                    ChartTimeframe::M5 => assert_eq!(candle.is_closed, i == 4),
                    ChartTimeframe::M15
                    | ChartTimeframe::M30
                    | ChartTimeframe::H1
                    | ChartTimeframe::H2
                    | ChartTimeframe::H4
                    | ChartTimeframe::D1
                    | ChartTimeframe::W1 => {
                        assert!(!candle.is_closed);
                    }
                }
            }
        }
    }

    #[test]
    fn warmup_replay_followed_by_live_tick_and_duplicate_protection() {
        let mut agg = MultiTfAggregator::new();
        let day_start = 1_767_312_000_i64;

        // Warm-up replay: 3 closed 1m candles from UTC midnight
        for i in 0..3 {
            agg.update(bar(
                day_start + i * 60,
                "50000.00",
                "50100.00",
                "49900.00",
                "50050.00",
                "1.25",
                true,
            ));
        }

        // Duplicate/stale closed 1m bar is ignored
        let dup = agg.update(bar(
            day_start + 120,
            "50000.00",
            "59999.00",
            "40000.00",
            "50050.00",
            "999",
            true,
        ));
        assert!(dup.is_empty());

        // Stale open tick for already-committed minute is also ignored
        let stale_open = agg.update(bar(
            day_start + 60,
            "50000.00",
            "59999.00",
            "40000.00",
            "50050.00",
            "999",
            false,
        ));
        assert!(stale_open.is_empty());

        // Next live open tick merges cleanly on top of warmed base
        let live = agg.update(bar(
            day_start + 180,
            "50050.00",
            "50200.00",
            "50010.00",
            "50180.00",
            "0.50",
            false,
        ));
        assert_eq!(live.len(), 10);

        let d1 = agg.current_bar(ChartTimeframe::D1).expect("1d bar");
        assert_eq!(d1.time, day_start);
        assert_eq!(d1.open, dec("50000.00"));
        assert_eq!(d1.high, dec("50200.00"));
        assert_eq!(d1.low, dec("49900.00"));
        assert_eq!(d1.close, dec("50180.00"));
        assert_eq!(d1.volume, dec("4.25"));
        assert!(!d1.is_closed);

        // Verify JSON serialization preserves exact decimal strings
        let json = serde_json::to_string(d1).expect("serialize");
        assert!(json.contains("\"open\":\"50000.00\""));
        assert!(json.contains("\"volume\":\"4.25\""));
    }

    #[test]
    fn weekly_bucket_aligns_to_monday_00_00_utc() {
        // 2026-01-05T00:00:00Z is Monday = 1_767_571_200
        let monday_start = 1_767_571_200_i64;
        // 2025-12-29T00:00:00Z is previous Monday = 1_766_966_400
        let prev_monday = monday_start - 604_800;

        // Sunday 2026-01-04T23:59:00Z belongs to prev_monday
        assert_eq!(ChartTimeframe::W1.bucket_start(monday_start - 60), prev_monday);
        // Monday 2026-01-05T00:00:00Z belongs to monday_start
        assert_eq!(ChartTimeframe::W1.bucket_start(monday_start), monday_start);
        // Wednesday 2026-01-07T12:34:00Z belongs to monday_start
        assert_eq!(
            ChartTimeframe::W1.bucket_start(monday_start + 2 * 86_400 + 12 * 3_600 + 34 * 60),
            monday_start
        );

        let mut agg = MultiTfAggregator::new();
        let sun_last = agg.update(bar(monday_start - 60, "100", "105", "95", "102", "4", true));
        let w1_sun = sun_last.iter().find(|(tf, _)| *tf == ChartTimeframe::W1).expect("1w").1;
        assert_eq!(w1_sun.time, prev_monday);
        assert!(w1_sun.is_closed);

        let mon_first = agg.update(bar(monday_start, "102", "110", "101", "108", "2", true));
        let w1_mon = mon_first
            .iter()
            .find(|(tf, _)| *tf == ChartTimeframe::W1)
            .expect("1w")
            .1;
        assert_eq!(w1_mon.time, monday_start);
        assert!(!w1_mon.is_closed);
    }
}
