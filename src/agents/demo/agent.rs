use anyhow::{Context, Result};
use chapaty::prelude::*;
use chrono::{DateTime, Utc};
use itertools::iproduct;
use serde::Serialize;

/// Fixed notional per market in USDT. The quantity is derived from the last
/// close.
const NOTIONAL_USDT: f64 = 10_000.0;

#[derive(Debug, Clone, Serialize)]
pub struct DemoAgent {
    #[serde(skip)]
    btc_id: OhlcvId,
    #[serde(skip)]
    eth_id: OhlcvId,

    fast_period: u16,
    slow_period: u16,

    #[serde(skip)]
    sma_btc: StreamingSmaPair,
    #[serde(skip)]
    sma_eth: StreamingSmaPair,

    #[serde(skip)]
    trade_counter: i64,

    #[serde(skip)]
    agent_id: AgentIdentifier,
}

/// Fast and slow SMA of one market together with their latest values.
#[derive(Debug, Clone)]
struct StreamingSmaPair {
    fast_sma: StreamingSma,
    slow_sma: StreamingSma,
    current_fast: Option<f64>,
    current_slow: Option<f64>,
    last_processed_ts: Option<DateTime<Utc>>,
}

impl StreamingSmaPair {
    fn new(fast_period: u16, slow_period: u16) -> Self {
        Self {
            fast_sma: StreamingSma::new(SmaWindow(fast_period)),
            slow_sma: StreamingSma::new(SmaWindow(slow_period)),
            current_fast: None,
            current_slow: None,
            last_processed_ts: None,
        }
    }
}

impl StreamingIndicator for StreamingSmaPair {
    type Input = Ohlcv;
    type Output<'a> = Option<(f64, f64)>;

    /// Feeds the candle (Idempotency check) and returns `(fast, slow)`,
    /// or `None` while the SMAs are still warming up.
    fn update(&mut self, candle: Self::Input) -> Self::Output<'_> {
        if self.last_processed_ts != Some(candle.close_timestamp) {
            self.current_fast = self.fast_sma.update(candle.close.0);
            self.current_slow = self.slow_sma.update(candle.close.0);
            self.last_processed_ts = Some(candle.close_timestamp);
        }
        Some((self.current_fast?, self.current_slow?))
    }

    fn reset(&mut self) {
        self.fast_sma.reset();
        self.slow_sma.reset();
        self.current_fast = None;
        self.current_slow = None;
        self.last_processed_ts = None;
    }
}

impl DemoAgent {
    pub async fn env() -> Result<Environment> {
        let preset = EnvPreset::BinanceBtcUsdt1dEthUsdt1d;
        let file_stem = preset.to_string();

        let loc = StorageLocation::HuggingFace { version: None };
        let cfg = IoConfig::new(loc).with_file_stem(&file_stem);

        chapaty::load(preset, &cfg)
            .await
            .context("Failed to load trading environment")
    }

    #[expect(clippy::expect_used, reason = "the literal is a valid agent name")]
    pub fn new() -> Self {
        Self {
            btc_id: ohlcv_id(SpotPair::BtcUsdt),
            eth_id: ohlcv_id(SpotPair::EthUsdt),
            fast_period: 20,
            slow_period: 50,
            sma_btc: StreamingSmaPair::new(20, 50),
            sma_eth: StreamingSmaPair::new(20, 50),
            trade_counter: 0,
            agent_id: AgentIdentifier::Custom(
                AgentName::new("SMA Crossover").expect("the literal is a valid agent name"),
            ),
        }
    }

    pub fn with_fast_period(self, fast_period: u16) -> Self {
        Self {
            fast_period,
            sma_btc: StreamingSmaPair::new(fast_period, self.slow_period),
            sma_eth: StreamingSmaPair::new(fast_period, self.slow_period),
            ..self
        }
    }

    pub fn with_slow_period(self, slow_period: u16) -> Self {
        Self {
            slow_period,
            sma_btc: StreamingSmaPair::new(self.fast_period, slow_period),
            sma_eth: StreamingSmaPair::new(self.fast_period, slow_period),
            ..self
        }
    }
}

impl Agent for DemoAgent {
    fn identifier(&self) -> AgentIdentifier {
        self.agent_id.clone()
    }

    fn reset(&mut self) {
        self.sma_btc.reset();
        self.sma_eth.reset();
        self.trade_counter = 0;
    }

    fn act(&mut self, obs: Observation) -> ChapatyResult<Actions> {
        let mut actions = Actions::with_capacity(2);

        // 1. Trade each market independently, the parameters are shared
        if let Some(signal) = Signal::new(&mut self.sma_btc, &obs, self.btc_id) {
            self.act_on_market(&obs, self.btc_id, &signal, &mut actions);
        }
        if let Some(signal) = Signal::new(&mut self.sma_eth, &obs, self.eth_id) {
            self.act_on_market(&obs, self.eth_id, &signal, &mut actions);
        }

        Ok(actions)
    }
}

/// Latest close with the current fast and slow SMA of a market.
#[derive(Debug, Clone, Copy)]
struct Signal {
    close: f64,
    fast: f64,
    slow: f64,
}

impl Signal {
    fn new(sma: &mut StreamingSmaPair, obs: &Observation, id: OhlcvId) -> Option<Self> {
        // 1. Fetch the latest candle safely
        let candle = obs.market_view.ohlcv().last_event(&id)?;

        // 2. Update Internal State and check Signal Validity
        let (fast, slow) = sma.update(*candle)?; // None: SMAs are still warming up

        Some(Self {
            close: candle.close.0,
            fast,
            slow,
        })
    }
}

impl DemoAgent {
    fn act_on_market(
        &mut self,
        obs: &Observation,
        ohlcv_id: OhlcvId,
        signal: &Signal,
        actions: &mut Actions,
    ) {
        // 3. Determine Position Status
        let market_id: MarketId = ohlcv_id.into();
        let active_trade = obs
            .states
            .find_active_trade_for_agent_in_market(&self.agent_id, &market_id);

        // 4a. Determine the Target State
        let desired_dir = desired_direction(signal.fast, signal.slow);

        // 4b. Determine the Current State
        let current_dir = active_trade.map(State::trade_kind);

        // 4c. Bridge the Gap
        if current_dir != desired_dir {
            // 1. Clear the old state if it exists
            if let Some(state) = active_trade {
                actions.add(market_id, self.close_market(state.trade_id()));
            }

            // 2. Enter the new state if there is a signal
            if let Some(dir) = desired_dir {
                actions.add(market_id, self.open(dir, signal.close));
            }
        }
    }

    fn open(&mut self, trade_kind: TradeKind, price: f64) -> Action {
        self.trade_counter += 1;
        Action::Open(OpenCmd {
            agent_id: self.identifier(),
            trade_id: TradeId(self.trade_counter),
            trade_kind,
            quantity: quantity_for_notional(NOTIONAL_USDT, price),
            entry_price: None, // Market Order
            stop_loss: None,
            take_profit: None,
        })
    }

    fn close_market(&self, trade_id: TradeId) -> Action {
        Action::MarketClose(MarketCloseCmd {
            agent_id: self.identifier(),
            trade_id,
            quantity: None,
        })
    }
}

// ================================================================================================
// Helper Functions
// ================================================================================================

fn desired_direction(fast: f64, slow: f64) -> Option<TradeKind> {
    if fast > slow {
        Some(TradeKind::Long)
    } else if fast < slow {
        Some(TradeKind::Short)
    } else {
        None // fast == slow, no clear signal
    }
}

/// A market order fills at the last close, so `notional / close` hits the
/// target notional.
fn quantity_for_notional(notional: f64, price: f64) -> Quantity {
    Quantity(notional / price)
}

const fn ohlcv_id(pair: SpotPair) -> OhlcvId {
    OhlcvId {
        broker: DataBroker::Binance,
        exchange: Exchange::Binance,
        symbol: Symbol::Spot(pair),
        period: Period::Day(1),
    }
}

// ================================================================================================
// Grid Generator
// ================================================================================================

pub struct DemoAgentGrid {
    fast_period: Vec<u16>,
    slow_period: Vec<u16>,
}

impl DemoAgentGrid {
    pub fn baseline() -> Self {
        Self {
            fast_period: (10..30).step_by(1).collect(),
            slow_period: (40..60).step_by(1).collect(),
        }
    }

    pub fn build(self) -> Vec<(usize, DemoAgent)> {
        iproduct!(self.fast_period, self.slow_period)
            .filter(|(f, s)| f < s)
            .enumerate()
            .map(|(uid, (fast, slow))| {
                (
                    uid,
                    DemoAgent::new()
                        .with_fast_period(fast)
                        .with_slow_period(slow),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desired_direction_follows_the_crossover() {
        assert_eq!(desired_direction(2.0, 1.0), Some(TradeKind::Long));
        assert_eq!(desired_direction(1.0, 2.0), Some(TradeKind::Short));
        assert_eq!(desired_direction(1.0, 1.0), None);
    }

    #[test]
    fn quantity_for_notional_divides_by_price() {
        assert_eq!(quantity_for_notional(10_000.0, 50_000.0).0, 0.2);
    }
}
