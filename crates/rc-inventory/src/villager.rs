//! Villager professions, leveling tiers, trade offers, and demand/restock pricing.

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum VillagerProfession {
    Farmer,
    Librarian,
    Armorer,
    Weaponsmith,
    Cleric,
    Cartographer,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum VillagerLevel {
    Novice,
    Apprentice,
    Journeyman,
    Expert,
    Master,
}

impl VillagerLevel {
    pub fn min_xp(self) -> u32 {
        match self {
            Self::Novice => 0,
            Self::Apprentice => 10,
            Self::Journeyman => 70,
            Self::Expert => 150,
            Self::Master => 250,
        }
    }

    pub fn from_xp(xp: u32) -> Self {
        match xp {
            0..=9 => Self::Novice,
            10..=69 => Self::Apprentice,
            70..=149 => Self::Journeyman,
            150..=249 => Self::Expert,
            _ => Self::Master,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Novice => "NOVICE",
            Self::Apprentice => "APPRENTICE",
            Self::Journeyman => "JOURNEYMAN",
            Self::Expert => "EXPERT",
            Self::Master => "MASTER",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TradeOffer {
    pub cost_item: &'static str,
    pub cost_count: u8,
    pub result_item: &'static str,
    pub result_count: u8,
    pub uses: u32,
    pub max_uses: u32,
    pub demand: i32,
    pub xp_reward: u32,
}

#[derive(Clone, Debug)]
pub struct VillagerTrader {
    pub profession: VillagerProfession,
    pub xp: u32,
    pub level: VillagerLevel,
    pub offers: Vec<TradeOffer>,
    pub restocks_today: u8,
}

impl VillagerTrader {
    pub const MAX_RESTOCKS_PER_DAY: u8 = 2;

    pub fn new(profession: VillagerProfession, offers: Vec<TradeOffer>) -> Self {
        Self {
            profession,
            xp: 0,
            level: VillagerLevel::Novice,
            offers,
            restocks_today: 0,
        }
    }

    /// Canonical singleplayer local trader backed by the 6 UI trade offers in `VILLAGER_TRADES`.
    pub fn default_local_trader() -> Self {
        Self::new(
            VillagerProfession::Farmer,
            vec![
                TradeOffer {
                    cost_item: "wheat",
                    cost_count: 15,
                    result_item: "emerald",
                    result_count: 1,
                    uses: 0,
                    max_uses: 16,
                    demand: 0,
                    xp_reward: 2,
                },
                TradeOffer {
                    cost_item: "coal",
                    cost_count: 15,
                    result_item: "emerald",
                    result_count: 1,
                    uses: 0,
                    max_uses: 16,
                    demand: 0,
                    xp_reward: 2,
                },
                TradeOffer {
                    cost_item: "emerald",
                    cost_count: 1,
                    result_item: "bread",
                    result_count: 4,
                    uses: 0,
                    max_uses: 16,
                    demand: 0,
                    xp_reward: 2,
                },
                TradeOffer {
                    cost_item: "emerald",
                    cost_count: 3,
                    result_item: "iron_pickaxe",
                    result_count: 1,
                    uses: 0,
                    max_uses: 12,
                    demand: 0,
                    xp_reward: 5,
                },
                TradeOffer {
                    cost_item: "emerald",
                    cost_count: 5,
                    result_item: "ender_pearl",
                    result_count: 1,
                    uses: 0,
                    max_uses: 12,
                    demand: 0,
                    xp_reward: 10,
                },
                TradeOffer {
                    cost_item: "emerald",
                    cost_count: 8,
                    result_item: "totem_of_undying",
                    result_count: 1,
                    uses: 0,
                    max_uses: 3,
                    demand: 0,
                    xp_reward: 30,
                },
            ],
        )
    }

    pub fn effective_cost(&self, offer_idx: usize, hero_of_village_level: u8) -> Option<u8> {
        let offer = self.offers.get(offer_idx)?;
        let base = offer.cost_count as i32;
        let demand_adj = (offer.demand as f32 * offer.cost_count as f32 * 0.05).floor() as i32;
        let hero_discount = if hero_of_village_level > 0 {
            let pct = (0.30 + 0.0625 * (hero_of_village_level - 1) as f32).min(1.0);
            ((pct * offer.cost_count as f32).floor() as i32).max(1)
        } else {
            0
        };
        Some(
            base.saturating_add(demand_adj)
                .saturating_sub(hero_discount)
                .clamp(1, 64) as u8,
        )
    }

    pub fn execute_trade(&mut self, offer_idx: usize) -> Option<(&'static str, u8)> {
        let offer = self.offers.get_mut(offer_idx)?;
        if offer.uses >= offer.max_uses {
            return None;
        }
        offer.uses += 1;
        let xp_gain = offer.xp_reward;
        let result = (offer.result_item, offer.result_count);
        self.xp = self.xp.saturating_add(xp_gain);
        self.level = VillagerLevel::from_xp(self.xp);
        Some(result)
    }

    pub fn restock(&mut self) -> bool {
        if self.restocks_today >= Self::MAX_RESTOCKS_PER_DAY {
            return false;
        }
        for offer in &mut self.offers {
            let unused = i64::from(offer.max_uses.saturating_sub(offer.uses));
            let next_demand = i64::from(offer.demand) + i64::from(offer.uses) - unused;
            offer.demand = next_demand.clamp(0, i64::from(i32::MAX)) as i32;
            offer.uses = 0;
        }
        self.restocks_today += 1;
        true
    }

    pub fn reset_daily_restocks(&mut self) {
        self.restocks_today = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn villager_trading_levels_up_discounts_and_restocks_twice_per_day() {
        assert_eq!(VillagerLevel::Novice.min_xp(), 0);
        assert_eq!(VillagerLevel::Apprentice.min_xp(), 10);
        assert_eq!(VillagerLevel::Journeyman.min_xp(), 70);
        assert_eq!(VillagerLevel::Expert.min_xp(), 150);
        assert_eq!(VillagerLevel::Master.min_xp(), 250);

        let mut trader = VillagerTrader::new(
            VillagerProfession::Farmer,
            vec![TradeOffer {
                cost_item: "wheat",
                cost_count: 20,
                result_item: "emerald",
                result_count: 1,
                uses: 0,
                max_uses: 2,
                demand: 0,
                xp_reward: 5,
            }],
        );
        assert_eq!(trader.effective_cost(0, 0), Some(20));
        assert_eq!(trader.effective_cost(0, 1), Some(14));

        assert_eq!(trader.execute_trade(0), Some(("emerald", 1)));
        assert_eq!(trader.level, VillagerLevel::Novice);
        assert_eq!(trader.execute_trade(0), Some(("emerald", 1)));
        assert_eq!(trader.xp, 10);
        assert_eq!(trader.level, VillagerLevel::Apprentice);
        assert_eq!(trader.execute_trade(0), None);

        assert!(trader.restock());
        assert_eq!(trader.offers[0].uses, 0);
        assert_eq!(trader.offers[0].demand, 2);
        assert_eq!(trader.effective_cost(0, 0), Some(22));
        assert!(trader.restock());
        assert!(!trader.restock());
    }
}
