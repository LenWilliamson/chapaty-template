# Formal Specification: Bidirectional SMA Crossover (Demo)

## 1. Summary

A continuous, stop-and-reverse (SAR) trend-following strategy that trades two markets, BTC/USDT and ETH/USDT, in a single run. Both markets share the same SMA periods, but each market is traded independently. It uses a Fast SMA and a Slow SMA to determine the market trend. When the Fast SMA crosses above the Slow SMA, it enters a Long position. When it crosses below, it closes the Long and immediately enters a Short position, ensuring the agent is always exposed to the prevailing trend.

## 2. Environment

**Preset:** `EnvPreset::BinanceBtcUsdt1dEthUsdt1d`
**Why:** Provides daily Bitcoin and Ethereum spot data, which showcases an agent that trades several markets. While the preset includes precomputed SMAs, this demo utilizes the `StreamingSma` technical indicator to demonstrate how users can compute their own stateful indicators on the fly, one fast and slow pair per market.

## 3. Observation Inputs

- **Market Data:** `obs.market_view.ohlcv().last_event(&id)` for the BTC/USDT and the ETH/USDT id to feed the streaming SMAs of each market.
- **Portfolio State:** `obs.states.find_active_trade_for_agent_in_market(&self.identifier(), &market_id)` to check the current position and `TradeKind` of each market. The market-scoped lookup keeps a BTC position from being mistaken for an ETH position.

## 4. Entry Logic

Evaluated per market, independently.

- If `Fast SMA > Slow SMA` (Bullish) AND the current position is Flat or Short:
  - Open a Long position (Market Order).
- If `Fast SMA < Slow SMA` (Bearish) AND the current position is Flat or Long:
  - Open a Short position (Market Order).

## 5. Exit Logic

Evaluated per market, independently.

Exits are purely signal-driven.

- If a Long is open and a Bearish signal occurs, close the Long at market.
- If a Short is open and a Bullish signal occurs, close the Short at market.
  _(Because Chapaty processes `MarketClose` before `Open` within the same step, we can yield both actions simultaneously)._

## 6. Parameters

Both parameters are shared across the two markets. A grid point is evaluated on both markets together, so the grid optimizes the combined result.

- `fast_period`: Lookback window for the Fast SMA. Default: `20`. Grid range: `[10, 30]`.
- `slow_period`: Lookback window for the Slow SMA. Default: `50`. Grid range: `[40, 60]`.

## 7. Assumptions / Out of Scope

- Trades a fixed notional of `10,000` USDT per market (quantity = notional / last close). Risk-based position sizing is out of scope for this simple demo.
- Shared parameters are a deliberate simplification to showcase a multi-market agent, not a claim that one parameter set is optimal for both markets.
- Assumes sufficient margin to execute stop-and-reverse sweeps.
