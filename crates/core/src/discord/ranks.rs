//! Go Live streaming ranks and the hour thresholds that unlock them.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveRank {
    pub level: u8,
    pub name: &'static str,
    pub hours_required: u64,
}

const fn rank(level: u8, name: &'static str, hours_required: u64) -> LiveRank {
    LiveRank { level, name, hours_required }
}

pub const LIVE_RANKS: [LiveRank; 10] = [
    rank(1, "Newcomer", 1),
    rank(2, "Fledgling", 5),
    rank(3, "Breakout", 20),
    rank(4, "Standout", 75),
    rank(5, "Trendsetter", 150),
    rank(6, "Headliner", 300),
    rank(7, "Star", 500),
    rank(8, "Sensation", 1000),
    rank(9, "Visionary", 2000),
    rank(10, "Phenomenon", 5000),
];

/// Where a streamer stands: the highest rank reached (if any) and the next goal (if any).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RankStanding {
    pub reached: Option<LiveRank>,
    pub upcoming: Option<LiveRank>,
}

impl RankStanding {
    pub fn level(&self) -> u8 {
        self.reached.map_or(0, |r| r.level)
    }

    pub fn name(&self) -> &'static str {
        self.reached.map_or("None", |r| r.name)
    }
}

/// Ranks are ordered by threshold, so the first one not yet earned is the goal
/// and the one just before it is the current rank.
pub fn standing_for(hours: f64) -> RankStanding {
    let earned = LIVE_RANKS
        .iter()
        .take_while(|r| hours >= r.hours_required as f64)
        .count();
    RankStanding {
        reached: earned.checked_sub(1).map(|i| LIVE_RANKS[i]),
        upcoming: LIVE_RANKS.get(earned).copied(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_are_strictly_increasing() {
        assert!(LIVE_RANKS.windows(2).all(|w| w[0].hours_required < w[1].hours_required));
        assert!(LIVE_RANKS.iter().enumerate().all(|(i, r)| r.level as usize == i + 1));
    }

    #[test]
    fn boundaries() {
        let s = standing_for(0.0);
        assert_eq!((s.level(), s.name(), s.upcoming), (0, "None", Some(LIVE_RANKS[0])));
        assert_eq!(standing_for(0.999).level(), 0);
        assert_eq!(standing_for(1.0).name(), "Newcomer");
        assert_eq!(standing_for(74.9).upcoming, Some(LIVE_RANKS[3]));
        let top = standing_for(5000.0);
        assert_eq!((top.level(), top.upcoming), (10, None));
        assert_eq!(standing_for(1e9).level(), 10);
    }
}
