# Chapaty API Reference

> **FOR LLMs:** This document is the **80/20 API reference** for `chapaty`. It covers the most common types, traits, and patterns needed to build agents and environments. It is deliberately not exhaustive, because small details change between versions. Treat it as a strong starting point, not the final word. If you need a field or variant not shown here, **do not hallucinate**. Stop and read the actual source file (see `AI.md § 1a`), or ask the user to paste the rustdoc.

## 1. Crate Import & Setup

Always start agent files and runners with the prelude:

```rust
use chapaty::prelude::*;
```

This brings in the core traits and states (`Agent`, `Environment`, `Observation`, `Actions`), action commands (`OpenCmd`, `MarketCloseCmd`, `ModifyCmd`, `CancelCmd`), strong primitives (`Price`, `Quantity`, `Tick`, `Volume`, `TradeId`), queries and their stream IDs (`OhlcvSpotQuery` and `OhlcvId`, and so on), the `EventTracker` for following one kind of event (see section 8c), config and filter types (`EnvConfig`, `FilterConfig`, `EpisodeLength`, `DataSource`), domain enums (`Symbol`, `SpotPair`, `Period`, `DataBroker`, `Exchange`), batch indicator IDs (`SmaId`, `EmaId`, `RsiId`, `AtrId`, `OhlcvSessionId`), indicator configs shared by batch and streaming (`SmaWindow`, `EmaConfig`, `RsiConfig`, `RmaConfig`, `AtrConfig`, `RollingVwapConfig`, `SessionCfg`, `EwmSeed`, `RsiFlat`, `DeviationKind`), streaming indicators and their trait (`StreamingSma`, `StreamingRsi`, `StreamingRollingOhlcvVwap`, `StreamingIndicator`, and more, see section 12b), errors (`ChapatyResult`, `ChapatyError`, `AgentError`), I/O configs (`FileConfig`, `IoConfig`, `StorageLocation`), and the report types you name in code (`Journal`, `EquityCurveReport`, `Leaderboard`, `GroupCol`, see the Report API in section 10).

_Tip: read `src/agents/demo/agent.rs` in this repository for a complete, simple reference implementation._

### Two ways to get an `Environment`

1. **From a preset** (fastest). A preset is a named, ready-made `EnvConfig`.
2. **From a hand-built `EnvConfig`** (full control). You describe exactly which data streams, indicators, filters, and episode length you want. This is covered in section 5.

```rust
// Path A: preset, loaded from a cached Hugging Face dataset
async fn environment() -> ChapatyResult<Environment> {
    let preset = EnvPreset::BinanceBtcUsdt1d;
    let loc = StorageLocation::HuggingFace { version: None }; // None pins to the current crate version
    let cfg = IoConfig::new(loc).with_file_stem(&preset.to_string());
    chapaty::load(preset, &cfg).await
}
```

- `chapaty::make(cfg)` builds an environment by fetching data from the configured `DataSource` (the hosted API or your self-hosted gRPC endpoint). Use this for any hand-built `EnvConfig`.
- `chapaty::load(cfg, &io_cfg)` first tries to read a cached dataset from storage (for example a published Hugging Face file), and falls back to `make` on a cache miss. Both accept anything that is `Into<EnvConfig>`, which includes `EnvPreset` and a raw `EnvConfig`.

**A preset is just an `EnvConfig`.** `EnvConfig::from(preset)` (or `preset.into()`) gives you the full config, which you can adjust with the builder methods from section 5b and pass to either function:

```rust
// Path B: start from a preset, change one setting, build it from the data source
async fn environment() -> ChapatyResult<Environment> {
    let cfg = EnvConfig::from(EnvPreset::BinanceBtcUsdt1d)
        .with_episode_length(EpisodeLength::Annual);
    chapaty::make(cfg).await
}
```

Facts to get right when you mix presets with `make` and `load`:

- Every preset uses `DataSource::Hosted`. So `chapaty::make(EnvPreset::...)`, with or without changes, fetches from the hosted API and needs `CHAPATY_CREDENTIAL` (see section 5b). Only Path A (`load` with the preset's file stem) works without a credential.
- On a cache hit, `load` picks the file by its file stem and does **not** check that the file matches your config. Settings that do not change the data are taken from your config: episode length, trade hint, invalid action penalty, and risk metrics. Settings that change the data are **silently ignored**: queries, batch indicators, and filters. To change those, use `make`, not `load` with the preset's file stem.

## 2. Strong Domain Types (Newtypes)

Chapaty uses strong typing to prevent float-related logic errors. Wrap raw `f64` or `i64` values in their tuple structs and read the inner value with `.0`.

- **`Price(f64)`**: price levels (entries, stops, closes).
- **`Quantity(f64)`**: order sizing.
- **`Tick(i64)`**: discrete market movements.
- **`Volume(f64)`**: aggregated volume data.
- **`TradeId(i64)`**: unique identifier for trades.

```rust
let size = Quantity(1.5);
let target = Price(50000.0);
let raw: f64 = target.0; // 50000.0
```

## 3. Domain Enums Reference (real variants, do not invent)

These are the actual variants in the current library. If you need one that is not listed, read `src/data/domain.rs`.

- **`Symbol`**: `Symbol::Spot(SpotPair)` or `Symbol::Future(FutureContract)`.
- **`SpotPair`**: `BtcUsdt`, `BnbUsdt`, `EthUsdt`, `SolUsdt`, `XrpUsdt`, `TrxUsdt`, `AdaUsdt`, `XlmUsdt`.
- **`Period`**: `Second(u8)`, `Minute(u8)`, `Hour(u8)`, `Day(u8)`, `Week(u8)`, `Month(u8)`. For example `Period::Minute(15)`, `Period::Day(1)`.
- **`DataBroker`**: `Binance`, `NinjaTrader`, `InvestingCom`.
- **`Exchange`**: `Binance`, `Cme`.
- **`AggregatedPrice`** (used by VWAP and session configs): `Hlc3`, `Hl2`, `Ohlc4`, `Close`.
- **`FutureContract`**: a struct `{ root: FutureRoot, month: ContractMonth, year: ContractYear }`.
- **`FutureRoot`**: `AudUsd`, `GbpUsd`, `CadUsd`, `EurUsd`, `JpyUsd`, `NzdUsd`, `Btc`, `EminiSp500`, `EminiNasdaq100`, `CrudeOil`, `Gold`, `Silver`, `EminiRussell2000`, `TreasuryNote10Y`.
- **`ContractMonth`**: `January` through `December`.
- **`ContractYear`**: `Y0` through `Y9` (for example `Y6` means 2026).

```rust
let btc = Symbol::Spot(SpotPair::BtcUsdt);
// Example only, to show the syntax. Choose the real contract from today's date (see below).
let eurusd = Symbol::Future(FutureContract {
    root: FutureRoot::EurUsd,
    month: ContractMonth::September,
    year: ContractYear::Y6,
});
```

### Choosing the futures contract

Futures contracts expire, so "the current contract" changes over time. Never copy the contract from an example in this file.

1. **Work out the front month from today's date.** Use the current date and the months in which the root is actively traded. Pick the contract that is the front month now.
   - Currencies, E-mini roots and `TreasuryNote10Y`: March, June, September, December.
   - `Btc` and `CrudeOil`: every month.
   - `Gold`: February, April, June, August, December.
   - `Silver`: March, May, July, September, December.
2. **The database may lag behind.** The futures data is only updated about once a quarter and is not rolled over every month. So the current front month may not exist in the data yet.
3. **Fall back one contract, only for the right symptom.** Try the previous contract only if the query itself fails, or the stream for that contract is empty from the start (the data does not exist). Step back by contract, not by calendar month, and cross the year boundary when needed: if the March 2027 contract (`March`, `Y7`) is missing, try December 2026 (`December`, `Y6`). Go back one contract only. If that also fails, stop and report; do not keep guessing.
4. **Presets already point to the front month.** Futures presets such as `EnvPreset::NinjaTraderCme6e15m` or `EnvPreset::NinjaTraderCmeEs1mUsOvernightRange` carry no contract month or year in their name. The name only says the root (`6e` is EUR/USD, `Es` is E-mini S&P 500). The data is rolled to the new front month when it is updated, so the contract inside the preset's IDs changes over time. Read it from the variant's rustdoc (`# Available IDs`) and never hard-code it from memory.
5. **Be explicit with the user.** Always say which contract you chose and why. If you fell back, say so clearly: which contract you tried first, that its data was missing, and which one you used instead.

**Do not confuse "no data" with "no signals".** A missing contract means the data does not exist. A strategy that produces no trades (or fewer than before) usually means the logic, filters or indicators never fired, which is a normal result and a different problem. If an agent produces zero trades, do not switch contract months to try to fix it. Debug the strategy first (warmup, filters, conditions, see section 5d). Switch contracts only when the data itself is missing.

## 4. CRITICAL GOTCHA: Asynchronous Data & Missing Prices

Chapaty is event-driven. Price data (OHLCV) and external events (like economic news) stream asynchronously. Assets have different inception dates (BTC data might start in 2017, SOL in 2020), and news can fire on weekends when an exchange is closed. So the price for a symbol can be temporarily missing.

**A. Never crash on a price fetch.** Do not use `?` or `.unwrap()` on `try_resolved_close_price` in execution logic. It will crash the whole simulation loop.

**B. Blind market orders are penalized.** If you send a market order for an asset that has not printed its first tick yet, the order cannot fill and is dropped. The environment records this as an invalid action and applies a penalty to the step reward (set with `.with_invalid_action_penalty(...)`).

**The graceful wait pattern.** Confirm the market has a resolved price before you calculate or send an order. If it is missing, return `Ok(Actions::no_op())` and wait.

```rust
let current_price = match obs.market_view.try_resolved_close_price(self.symbol) {
    Ok(price) => price.0,
    Err(_) => return Ok(Actions::no_op()), // Market closed or not streaming yet
};
// Now it is safe to calculate targets and safe to send market orders
```

## 5. Building an Environment from Scratch

A preset is just a prebuilt `EnvConfig`. You build your own the same way the presets do: start from `EnvConfig::default()`, add one query per data stream, then set filters and episode length. Pass the finished config to `chapaty::make(...)`.

### 5a. Queries and their stream IDs

Each data stream is described by a query struct. Every query implements `to_id()`, which returns the stream identifier you use later to read that stream from the observation. `to_id()` drops operational fields (like `batch_size`) and keeps only what identifies the stream. It returns a `ChapatyResult`, so use `?`.

| Query struct             | `to_id()` returns    | Read it in `act()` with           |
| ------------------------ | -------------------- | --------------------------------- |
| `OhlcvSpotQuery`         | `OhlcvId`            | `market_view.ohlcv()`             |
| `OhlcvFutureQuery`       | `OhlcvId`            | `market_view.ohlcv()`             |
| `TradesSpotQuery`        | `TradesId`           | `market_view.trades()`            |
| `TpoSpotQuery`           | `TpoId`              | `market_view.tpo()`               |
| `TpoFutureQuery`         | `TpoId`              | `market_view.tpo()`               |
| `VolumeProfileSpotQuery` | `VolumeProfileId`    | `market_view.volume_profile()`    |
| `EconomicCalendarQuery`  | `EconomicCalendarId` | `market_view.economic_calendar()` |

`OhlcvSpotQuery` and `OhlcvFutureQuery` fields: `broker`, `symbol`, `exchange: Option<Exchange>` (None uses the broker default), `period`, `batch_size: i32` (100 to 10000, use 1000), `indicators: Vec<BatchOhlcvIndicator>`.

`TradesSpotQuery` fields: `broker`, `symbol`, `exchange`, `batch_size`, `indicators: Vec<BatchTradesIndicator>`.

`TpoSpotQuery` / `TpoFutureQuery` / `VolumeProfileSpotQuery` fields: `broker`, `symbol`, `exchange`, `aggregation: Option<ProfileAggregation>` (None uses 1m and finest price granularity), `batch_size`.

`EconomicCalendarQuery` fields: `broker`, `data_source: Option<EconomicDataSource>`, `country_code: Option<CountryCode>` (for example `CountryCode::Us`), `category: Option<EconomicCategory>` (for example `EconomicCategory::Employment`), `importance: Option<EconomicEventImpact>` (for example `EconomicEventImpact::High`), `batch_size`. A `None` filter means "all".

Keep the query (or its `to_id()` result) on your agent so you can read the stream later:

```rust
let m15_query = OhlcvSpotQuery {
    broker: DataBroker::Binance,
    symbol: Symbol::Spot(SpotPair::BtcUsdt),
    exchange: Some(Exchange::Binance),
    period: Period::Minute(15),
    batch_size: 1000,
    indicators: vec![],
};
let m15_id: OhlcvId = m15_query.to_id()?; // use this to read candles in act()
```

### 5b. Assembling the `EnvConfig`

`DataSource::Hosted` uses Chapaty's hosted API and reads `CHAPATY_CREDENTIAL` from the environment (put it in `.env` and load it). `DataSource::SelfHosted(endpoint)` points at your own gRPC endpoint.

```rust
async fn environment() -> ChapatyResult<Environment> {
    let source = DataSource::Hosted;

    let ohlcv_1m = OhlcvSpotQuery {
        broker: DataBroker::Binance,
        symbol: Symbol::Spot(SpotPair::BtcUsdt),
        exchange: Some(Exchange::Binance),
        period: Period::Minute(1),
        batch_size: 1000,
        indicators: vec![],
    };
    let ohlcv_15m = OhlcvSpotQuery {
        period: Period::Minute(15),
        ..ohlcv_1m.clone()
    };

    let filter = FilterConfig {
        allowed_years: Some((2017..=2027).collect()),
        ..FilterConfig::default()
    };

    let cfg = EnvConfig::default()
        .add_ohlcv_spot(source.clone(), ohlcv_1m)
        .add_ohlcv_spot(source, ohlcv_15m)
        .with_filter_config(filter)
        .with_episode_length(EpisodeLength::Infinite);

    chapaty::make(cfg).await
}
```

Builder methods (each takes the `DataSource` plus the matching query): `add_ohlcv_spot`, `add_ohlcv_future`, `add_trades_spot`, `add_tpo_spot`, `add_tpo_future`, `add_volume_profile_spot`, `add_economic_calendar`. Settings: `with_filter_config(FilterConfig)`, `with_episode_length(EpisodeLength)`, `with_trade_hint(u32)` (expected trades per episode, up to 32, for buffer sizing), `with_invalid_action_penalty(InvalidActionPenalty)` (must be `<= 0`, default `-100.0`), `with_risk_metrics_cfg(RiskMetricsConfig)`. You can add several OHLCV streams (for example 1m and 15m) so one agent sees multiple timeframes.

### 5c. Filtering data (`FilterConfig`)

`FilterConfig` has three optional filters. `None` means the filter is off (all data passes).

- `allowed_years: Option<BTreeSet<u16>>`: keep only these calendar years. Make sure they overlap with the years the data actually exists.
- `allowed_trading_hours: Option<BTreeMap<Weekday, Vec<TradingWindow>>>`: allow trading only inside these windows. A weekday missing from the map has no allowed hours. `TradingWindow::new(start, end)` is UTC and half-open `[start, end)`, hours only, no wrap over midnight. For an overnight session use two windows, for example `[22, 24)` on one day and `[0, 2)` on the next. `TradingWindow::full_day()` is `[0, 24)`.
- `economic_news_policy: Option<EconomicCalendarPolicy>`: `Unrestricted` (default), `OnlyWithEvents` (train only on days that contain economic events), or `ExcludeEvents` (drop days that contain events).

```rust
use std::collections::BTreeMap;

let filter = FilterConfig {
    allowed_years: Some([2021, 2022, 2023].into_iter().collect()),
    allowed_trading_hours: Some(BTreeMap::from([
        (Weekday::Monday, vec![TradingWindow::new(13, 20)?]), // 13:00-20:00 UTC
        (Weekday::Tuesday, vec![TradingWindow::new(13, 20)?]),
    ])),
    economic_news_policy: Some(EconomicCalendarPolicy::ExcludeEvents),
};
```

### 5d. Episode length and the warmup trap (read this)

`EpisodeLength` decides how often the engine resets the episode. On every reset, your agent's `reset()` runs, which resets every streaming indicator it holds. Variants: `Day`, `Week`, `Month`, `Quarter`, `SemiAnnual`, `Annual`, `Infinite` (default).

The market view is **not** cleared between episodes: `get_slice`, `rev_iter`, and `last_event` still see all history up to the current step. What starts from zero at each episode is the state your agent holds, including every streaming indicator.

**The classic "my strategy makes zero trades" bug.** If you run a **streaming** EMA(20) on daily (end of day) candles with `EpisodeLength::Day`, each episode contains about one candle. The agent's `reset()` clears the EMA at every episode boundary, so it starts cold every day and needs 20 candles, but it only ever gets one. It returns `None` forever, so you never trade, and the run still finishes without an error. The same happens for any streaming indicator whose warmup is longer than the episode.

**Always run this check before choosing an `EpisodeLength`:**

1. Work out the warmup of every streaming indicator in bars (see the table in section 12b, for example 20 bars for EMA(20) or 15 bars for RSI(14)).
2. Work out how many bars of the stream that feeds it one episode contains. Count only bars that survive the filters: trading hours and news filters remove bars. For example, `Day` on 1m crypto candles is about 1440 bars, but `Day` on daily candles is 1 bar.
3. The longest warmup must be clearly smaller than the bars per episode. Otherwise the indicator never produces a value, or only produces one late in each episode.

Two fixes when the check fails:

1. Pick an `EpisodeLength` that comfortably exceeds your longest warmup. For a 20-day or 30-day streaming lookback use `Annual` or `Infinite`. `LookbackWindow::Bars(n)` warms in `n` candles; `LookbackWindow::Time(d)` warms only after the buffer spans the full duration `d`.
2. Or use the **batch** version of the indicator, if one exists and its parameters are not swept in the grid (see section 12a). Batch indicators are computed once at build time on the whole fetched series, and episodes only slice the precomputed result, so they are never reset. They warm up only once, at the start of the data. The years filter is applied when the data is fetched, before the indicators are computed. The trading hours and news filters are applied after, so they do not interrupt the warmup.

## 6. Risk Management & The `Instrument` Trait

`SpotPair` and `FutureContract` implement `Instrument`. Use these helpers instead of manual float math.

- `symbol.tick_size() -> f64`
- `symbol.usd_to_price_dist(usd: f64) -> Price`: converts a USD risk amount into a price distance.
- `symbol.normalize_price(price: f64) -> f64`: snaps a raw `f64` to the nearest valid tick.

```rust
let risk_distance = self.symbol.usd_to_price_dist(50.0); // risk $50
let sl_price = Price(entry_price.0 - risk_distance.0);    // long position
```

## 7. The `Agent` Trait & State Machine

Agents are stateful structs evaluated in parallel grid searches.

- **Required derives:** `#[derive(Debug, Clone, Serialize)]`. Do not add `Copy`: most streaming indicators are not `Copy`, so an agent holding one cannot be either.
- **Own your data:** `evaluate_agents` moves agents to worker threads and requires `T: Agent + Send + Serialize + 'static`. Store owned values (numbers, ids, `Arc`, indicators) on the agent, never references. This is one more reason for the no-lifetimes rule in `rust-vibe-rules.md`.
- **Internal state:** mark it `#[serde(skip)]`. Prefer enums for complex states over several booleans.
- **Trade identification:** keep an internal `trade_counter: i64` and assign a unique `TradeId(self.trade_counter)` to each order. It must be unique per episode. Increment it before every `OpenCmd`, and reset it to `0` in `reset()`.
- **`reset()`:** reset plain state and call `.reset()` on every streaming indicator you hold. Never rebuild an indicator here (see section 12b). An `EventTracker` needs no reset (see section 8c).

```rust
pub trait Agent {
    fn act(&mut self, obs: Observation) -> ChapatyResult<Actions>;
    fn identifier(&self) -> AgentIdentifier { /* default: UnnamedAgent */ }
    fn reset(&mut self) { /* default: no-op */ }
}
```

_Idiomatic naming:_ `AgentIdentifier::new("My Agent")?`

`AgentIdentifier::new` validates the name: it must not be empty and has at most `AgentIdentifier::MAX_LEN` (64) characters, counted as characters, not bytes. Otherwise it returns an error. The same check runs when an `AgentIdentifier` is deserialized or parsed with `FromStr`. A constructor like `new()` is usually infallible, so for a literal name use `.expect(...)` there (never inside `act()`, see `rust-vibe-rules.md`) and say in the reason that the literal is a valid agent name.

## 8. Observation Space

An `Observation` has two halves. `obs.market_view` is the world state, which is all market data visible at the current step. `obs.states` is the portfolio state, which is every trade the engine knows about. You reference each data stream with the id you got from `query.to_id()`.

The engine never shows you data from the future. Every slice, iterator, and price lookup is already truncated at the current step, so you cannot accidentally look ahead.

### 8a. Time

```rust
let now = obs.market_view.current_timestamp();      // DateTime<Utc>
let prev = obs.market_view.previous_timestamp();    // Option<DateTime<Utc>>
```

`previous_timestamp` returns `None` on the first step of an episode, because there is no previous step yet. This is not only the first step of the whole run. The engine resets it at every episode boundary.

You do not have to unwrap it. The calls that take a lookback timestamp accept the `Option` directly and treat `None` as an empty window, so nothing is reported as new or as touched on that first step. That matters because the visible history is not cleared between episodes. Treating a missing timestamp as an open lower bound would hand you the whole history as if it had just arrived.

### 8b. Reading a data stream

Every stream accessor returns a view that implements the `StreamView` trait, so all streams are read the same way. The five methods are:

| Method                      | Returns                 | Use it for                                      |
| --------------------------- | ----------------------- | ----------------------------------------------- |
| `get_slice(&id)`            | `Option<&[Event]>`      | All events so far, indexable by position        |
| `len(&id)`                  | `usize`                 | How many events exist so far                    |
| `last_event(&id)`           | `Option<&Event>`        | The newest event, which is the common case      |
| `rev_iter(&id)`             | `Option<impl Iterator>` | Walking backwards from newest to oldest         |
| `new_events_since(&id, ts)` | `Option<impl Iterator>` | Only events newer than a timestamp you remember |

```rust
// The newest bar. This is what most strategies need.
let Some(candle) = obs.market_view.ohlcv().last_event(&self.m15_id) else {
    return Ok(Actions::no_op()); // The stream has no data yet.
};

// The whole history so far, if you need to index into it by position.
let slice: Option<&[Ohlcv]> = obs.market_view.ohlcv().get_slice(&self.m15_id);
let count: usize = obs.market_view.ohlcv().len(&self.m15_id);

// The global index of the newest bar. Streaming indicators such as
// StreamingHhll and StreamingFairValueGap need this index from you.
let index = obs.market_view.ohlcv().len(&self.m15_id).saturating_sub(1);

// Walk backwards from newest to oldest. This stops early, so it stays cheap.
if let Some(mut iter) = obs.market_view.ohlcv().rev_iter(&self.m15_id) {
    let previous_candle = iter.nth(1); // The bar before the newest one.
}

// Only the events that arrived since the last step. Pass the Option straight
// through. On the first step of an episode this yields nothing.
let prev = obs.market_view.previous_timestamp(); // Option<DateTime<Utc>>
if let Some(new_events) = obs.market_view.ohlcv().new_events_since(&self.m15_id, prev) {
    for candle in new_events { /* React to each new bar. */ }
}

// Your own idempotency field is also an Option<DateTime<Utc>>, so it fits the
// same call without any unwrapping.
if let Some(new_events) = obs.market_view.ohlcv().new_events_since(&self.m15_id, self.last_processed_ts) {
    for candle in new_events { /* React to each bar you have not seen. */ }
}
```

`new_events_since` returns `None` when the stream has no data and also when the timestamp you passed is `None`. In both cases there is nothing new to process, so a single `if let` covers both.

`rev_iter` and `new_events_since` both run newest to oldest and stop as soon as they pass your cutoff, so prefer them over scanning the whole slice.

**All stream accessors on `market_view`:** `ohlcv()`, `trades()`, `economic_calendar()`, `volume_profile()`, `tpo()`, `ema()`, `sma()`, `rsi()`, `atr()`, `roc()`, `ohlcv_vwap()`, `trades_vwap()`, `ohlcv_session()`, `trades_session()`. An accessor only returns data if you configured the matching query or batch indicator. Otherwise every method returns `None` or zero.

```rust
// Batch indicators are read the same way, using the id you built by hand.
let sma = obs.market_view.sma().last_event(&sma_id);                // Option<&Sma>
let atr = obs.market_view.atr().last_event(&atr_id);                // Option<&Atr>
let session = obs.market_view.ohlcv_session().last_event(&sid);     // Option<&OhlcvSession>
let news = obs.market_view.economic_calendar().last_event(&cal_id); // Option<&EconomicEvent>
```

### 8c. Following one kind of event (`EventTracker`)

The economic calendar mixes kinds of releases. One date can also appear more than once, and a row can be listed before the release without its `actual` value. The newest event is therefore often not the one you want, and the same newest event stays visible for many steps. If you read it with `last_event`, your agent acts on it again and again.

`EventTracker` solves this. It watches one stream and a predicate you give it, and hands out each matching event **once**. It works on any stream that `market_view.view::<Id>()` can open, and the calendar is the common case.

```rust
// A closure type cannot be written in a struct field, so name the predicate as a function pointer.
pub type NfpTracker = EventTracker<EconomicCalendarId, fn(&EconomicEvent) -> bool>;

fn is_complete_nfp(e: &EconomicEvent) -> bool {
    e.news_type.as_deref() == Some("nfp")
        && e.economic_impact.is_high()
        && e.actual.is_some()
        && e.forecast.is_some()
        && e.previous.is_some()
}

// In new(): the tracker keeps the stream id, so the agent does not need it again.
nfp_tracker: EventTracker::new(cal_id, is_complete_nfp),

// In act(), on every step:
if let Some(release) = self.nfp_tracker.update(&obs) {
    // A new NFP release. It is returned only this once, so store what you need from it.
    self.release_time = Some(release.timestamp);
}
```

What to rely on:

- `update(&obs)` returns `Option<&Event>`: the newest matching event that arrived since the previous call. It returns `None` when nothing new matches. If several matching events arrived between two calls, only the newest is returned.
- A row that does not match yet (for example an NFP row without `actual`) is skipped. When the completed row arrives later, it matches and is returned.
- `last_tracked()` returns the latest event that matched so far, or `None`. Use it if you do not want to store the event yourself.
- A new tracker returns the newest matching event that is already in the history, once, because it has not seen anything yet. Episodes run in time order, so the tracker keeps what it has seen across episodes, and you do not need to call `reset()` from the agent's `reset()`. Let the agent decide whether the event is still recent enough to act on, for example with an entry window after `release.timestamp`.
- `reset()` forgets everything the tracker has seen. Only use it if you replay the same data from the start with the same tracker.
- Because each event is returned only once, you do not need your own "already handled" flag for it. You do need to keep what you want from it (for example its timestamp) until you have acted.

To get the candle that belongs to a release, use `obs.market_view.find_candle(&ohlcv_id, release.timestamp)`. It returns the candle that contains the timestamp as `Option<Ohlcv>`. A candle is only visible after it closed, so it can be `None` on the step the release arrives. Keep the release time and ask again on the next step.

### 8d. Price helpers on `market_view`

```rust
// The most recent close price for a symbol, resolved across every stream that
// can supply one. If several streams carry the symbol, the newest wins.
let price = obs.market_view.try_resolved_close_price(self.symbol); // ChapatyResult<Price>
// In execution logic never write `?` or `.unwrap()` on this call. See section 4.

// Did any stream touch this price between the previous step and now? This checks
// every price-capable stream, not just one, so a fast stream can register a touch
// that a slow stream would have missed. On the first step of an episode there is
// no window yet, so this returns false.
let touched = obs.market_view.reached_price(price, self.symbol, TradeKind::Long); // bool

// The bar that was open at a given timestamp, meaning open <= ts < close.
let candle: Option<Ohlcv> = obs.market_view.find_candle(&self.m15_id, some_ts);

// Every market this environment trades.
let markets: &[MarketId] = obs.market_view.market_ids();
```

`try_resolved_close_price` is the safe way to ask what a symbol is worth right now. It looks at every stream that can produce a close price, keeps the one with the newest timestamp, and never reads past the current step. It returns an error when no stream has data for that symbol yet, which happens before an asset's first tick.

### 8e. Portfolio state (`obs.states`)

The engine splits trades into two groups. Live trades are pending and active ones, and they are cheap to iterate. Archived trades are closed and canceled ones, which you normally only read for reporting.

```rust
// The calls almost every agent needs. They look at all markets.
let busy = obs.states.any_active_trade_for_agent(&self.identifier());          // bool, in ANY market
if let Some((market_id, trade)) = obs.states.find_active_trade_for_agent(&self.agent_id) {
    let id = trade.trade_id();                                                 // first one found, in ANY market
}

// For one specific market, use the `_in_market` versions.
let busy_here = obs.states.any_active_trade_for_agent_in_market(&self.agent_id, &market_id); // bool
if let Some(trade) = obs.states.find_active_trade_for_agent_in_market(&self.agent_id, &market_id) {
    let id = trade.trade_id();                                                 // Option<&State>, this market only
}

// Orders that have not filled yet.
let waiting = obs.states.any_pending_trade_for_agent(&self.agent_id);         // bool, in ANY market
let first_pending = obs.states.find_pending_trade_for_agent(&self.agent_id);  // Option<(MarketId, &State)>
let waiting_here = obs.states.any_pending_trade_for_agent_in_market(&self.agent_id, &market_id); // bool
let pending_here = obs.states.find_pending_trade_for_agent_in_market(&self.agent_id, &market_id); // Option<&State>

// Every live trade of this agent, pending and active. Use this when one check is
// not enough, for example to cancel the sibling of a filled bracket order.
for (market_id, trade) in obs.states.live_trades_for_agent(&self.agent_id) {
    if trade.is_pending() { /* still waiting to fill */ }
}

// Iterating everything.
for trade in obs.states.iter_live() { /* pending and active */ }
for (market_id, trade) in obs.states.iter_live_with_market() { /* same, with market */ }
for trade in obs.states.iter_archive() { /* closed and canceled */ }
for trade in obs.states.iter_all() { /* everything */ }

// Direct lookups.
let trade: Option<&State> = obs.states.get_by_id(&TradeId(7)); // live trades only
let per_market: &[State] = obs.states.get_live_trades(&market_id);

// Portfolio level.
let flat = obs.states.all_closed();                    // bool, nothing live anywhere
let pnl = obs.states.pnl();                            // f64, realized plus unrealized
let markets = obs.states.markets();                    // iterator over MarketId
```

**Important:** a limit order that has not filled yet is **pending**, not active. `any_active_trade_for_agent` and `find_active_trade_for_agent` ignore pending orders on purpose, so a strategy that only calls those will think it is flat while its orders are still working. Use the pending helpers, or `live_trades_for_agent` when you need to see both kinds at once.

**Important for several markets:** `any_*_trade_for_agent` and `find_*_trade_for_agent` look at **all markets**. If your agent trades more than one market, a position in BTC/USDT answers a question about ETH/USDT, and you can close or open the wrong thing. Use the `*_in_market` versions for that, which take the `MarketId` and only look at that market. They are cheaper too, because only the trades of that one market are scanned. If an agent holds several matching trades in one market, which one a `find_*` call returns is unspecified, so do not rely on it being the oldest.

`get_by_id` searches live trades only. It returns `None` once a trade has closed or been canceled.

`pnl()` is the running total of realized and unrealized profit since the episode began. It does not reset between steps.

### 8f. Reading one trade (`State`)

`States` hands you a `&State`. It covers all four lifecycle stages, so several accessors return `Option` and give you `None` when the stage does not carry that information.

```rust
// Identity.
let id: TradeId = trade.trade_id();
let agent: &AgentIdentifier = trade.agent_id();
let direction: TradeKind = trade.trade_kind();
let qty: Quantity = trade.quantity();

// Order levels.
let sl: Option<Price> = trade.stop_loss();
let tp: Option<Price> = trade.take_profit();
let entry: Price = trade.anticipated_entry_price(); // limit price while pending, fill price once active

// Lifecycle. Prefer these over guessing from other fields.
let stage: StateKind = trade.kind();   // Pending, Active, Closed, or Canceled
trade.is_pending(); trade.is_active(); trade.is_closed(); trade.is_canceled();

// Profit and loss. Active gives unrealized, Closed gives realized,
// and pending or canceled trades give None.
let pnl: Option<f64> = trade.pnl_usd();
let pnl_ticks: Option<Tick> = trade.pnl_ticks(symbol);

// Planned risk from the stop loss and take profit. These need the symbol,
// because ticks and USD depend on the contract. Use them instead of writing
// your own risk math.
let risk_ticks: Option<Tick> = trade.expected_loss_in_ticks(symbol);
let reward_ticks: Option<Tick> = trade.expected_profit_in_ticks(symbol);
let risk_usd: Option<f64> = trade.expected_loss_in_usd(symbol);
let reward_usd: Option<f64> = trade.expected_profit_in_usd(symbol);
let rrr: Option<RiskRewardRatio> = trade.risk_reward_ratio(symbol); // read it with .ratio()

// Timing and outcome.
let entered: Option<DateTime<Utc>> = trade.entry_ts();       // active and closed only
let exited: Option<DateTime<Utc>> = trade.exit_ts();         // closed and canceled only
let exit_px: Option<Price> = trade.exit_price();             // closed only
let why: Option<TerminationReason> = trade.exit_reason();    // StopLoss, TakeProfit, MarketClose, Canceled
```

Use `exit_reason()` when you want to react to how the last trade ended, for example to stop trading for the session after a stop loss.

### Key event payloads

- **`Ohlcv`**: `.open`, `.high`, `.low`, `.close` (all `Price`), `.volume` (`Volume`), `.open_timestamp`, `.close_timestamp` (`DateTime<Utc>`). Helper `.direction()` returns `CandleDirection::{Bullish, Bearish, Doji}`. Helper `.aggregated_price(AggregatedPrice::Hlc3)` returns the bar's typical price as a `Price` (also `Hl2`, `Ohlc4`, `Close`). `Ohlcv` is `Copy`, so pass `*candle` where an indicator takes an `Ohlcv` by value.
- **`TradeEvent`**: `.price` (`Price`), `.quantity` (`Quantity`), `.is_buyer_maker` (`Option<LiquiditySide>`). This is a raw market execution, not your own trade.
- **`EconomicEvent`**: `.timestamp`, `.actual`, `.forecast`, `.previous` (all `Option<EconomicValue>`), `.economic_impact` (`EconomicEventImpact`, with `.is_low()`, `.is_medium()`, `.is_high()`), `.news_type` (`Option<String>`, the kind of release such as `"nfp"`), `.news_name`, `.country_code`, `.currency_code`, `.period`. To follow one kind of release, use the `EventTracker` in section 8c.
- **`VolumeProfile` and `Tpo`**: `.poc`, `.value_area_high`, `.value_area_low` (all `Price`).
- **`OhlcvSession`** (from the batch overnight range): `.session` (`SessionDate`), `.open_timestamp`, `.close_timestamp`, `.high`, `.low`, `.highest_close`, `.lowest_close`, `.volume`, `.vwap`.

All timestamps in chapaty are UTC. For local session times (for example "close at 22:00 Berlin"), compute the UTC instants once per local day and compare UTC timestamps on each candle. Never hard-code a UTC hour, because daylight saving shifts it by an hour for half the year.

## 9. Emitting Actions

`act()` returns an `Actions` batch. A batch maps each target market to the commands you want to run there. You build a command, wrap it in an `Action`, and pair it with a `MarketId`.

`MarketId` holds the broker, the exchange, and the symbol. It does not hold the period, so every OHLCV stream id for the same symbol converts to the same `MarketId`. In a multi timeframe agent it does not matter which stream id you convert from.

```rust
let market_id: MarketId = self.m15_id.into();   // same result as self.h4_id.into()
```

### 9a. Building the batch

```rust
// Do nothing this step.
return Ok(Actions::no_op());

// One command.
self.trade_counter += 1;
let cmd = OpenCmd {
    agent_id: self.identifier(),
    trade_id: TradeId(self.trade_counter),
    trade_kind: TradeKind::Long,       // or TradeKind::Short
    quantity: Quantity(1.0),
    entry_price: None,                 // None is a market order, Some(Price(x)) is a limit order
    stop_loss: Some(Price(stop)),
    take_profit: Some(Price(target)),
};
return Ok(Actions::from((market_id, Action::Open(cmd))));
```

Four more ways to build the same thing, so pick whichever reads best:

```rust
// Build it up step by step.
let mut actions = Actions::new();          // same as Actions::no_op()
actions.add(market_id, first_action);
actions.add(market_id, second_action);

// Trading several markets in one step? Reserve room for them up front.
// Up to two markets are stored inline, so this only allocates for more than two.
// For example you can pass a capacity of `4`, if `4` markets are traded by this agent.
let mut actions = Actions::with_capacity(4);

// Chain it.
let actions = Actions::new()
    .with_action(market_id, first_action)
    .with_action(market_id, second_action);

// From a vector, which suits a pair of bracket orders.
let actions = Actions::from(vec![
    (market_id, Action::Open(long_cmd)),
    (market_id, Action::Open(short_cmd)),
]);

// From any iterator.
let actions: Actions = candidates
    .into_iter()
    .map(|cmd| (market_id, Action::Open(cmd)))
    .collect();
```

**Merging batches with `extend`.** `Actions` implements the standard `Extend` trait twice: for `(MarketId, Action)` pairs and for whole `Actions` batches. This is handy when helpers build their own batches independently, for example one for the long side and one for the short side:

```rust
// Merge whole batches. `extend` takes any iterator, so wrap a single batch in an array.
let mut actions = short_exit.actions;
actions.extend([long_exit.actions]);

// Append single commands.
actions.extend([(market_id, first_action), (market_id, second_action)]);
```

`extend` changes the batch in place and returns `()`. Writing `let mut actions = a.extend([b]);` compiles to an `actions` of type `()`, and the next use fails with "expected `Actions`, found `()`". Bind the batch first, then call `extend` on it. Merging never drops a command: commands for the same market are appended, and the engine still orders them as described in section 9b.

`any_open_action(&market_id)` tells you whether a batch already contains an open command for a market. This is useful when one agent wraps others and has to resolve conflicting signals.

### 9b. Ordering inside one step

You can put several commands for the same market in one batch. The engine sorts them before running them, in this order:

1. `Cancel`, so pending commitments are removed first.
2. `MarketClose`, so open risk is closed and margin is freed.
3. `Modify`, so existing trades are adjusted.
4. `Open`, so new positions use whatever was just freed.

This means a reversal works in a single step. Close the current position and open the opposite one in the same batch, and the close is guaranteed to run first.

```rust
let mut actions = Actions::new();
if let Some(trade) = obs.states.find_active_trade_for_agent_in_market(&self.identifier(), &market_id) {
    actions.add(market_id, self.close_market(trade.trade_id()));
}
actions.add(market_id, self.open_market(TradeKind::Short));
return Ok(actions); // The close always runs before the open.
```

### 9c. The four commands

Each command targets a trade by `trade_id`, and each one only works on a trade in the right stage. Sending a command to a trade in the wrong stage is an invalid action, which costs you the penalty rather than failing to compile.

| Command          | Works on          | Notes                                                                                                                                                                              |
| ---------------- | ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `OpenCmd`        | Creates a trade   | `entry_price: None` fills at market now and the trade becomes active. `Some(price)` creates a pending limit order.                                                                 |
| `CancelCmd`      | Pending only      | Use this to drop an order that has not filled.                                                                                                                                     |
| `MarketCloseCmd` | Active only       | `quantity: None` closes the full size. `Some(qty)` closes part of it and leaves the rest active.                                                                                   |
| `ModifyCmd`      | Pending or active | On a pending order you can change entry price, stop loss, and take profit. On an active trade you can only change stop loss and take profit, and changing entry price is an error. |

```rust
// Cancel an order that has not filled yet.
Action::Cancel(CancelCmd {
    agent_id: self.identifier(),
    trade_id,
})

// Close an open position. Use None for the full size.
Action::MarketClose(MarketCloseCmd {
    agent_id: self.identifier(),
    trade_id,
    quantity: None,
})

// Move the stop loss and take profit.
Action::Modify(ModifyCmd {
    agent_id: self.identifier(),
    trade_id,
    new_entry_price: None,          // only allowed while the order is pending
    new_stop_loss: Some(Price(new_stop)),
    new_take_profit: Some(Price(new_target)),
})
```

Because Cancel and MarketClose apply to different stages, pair them with the matching lookup from section 8e. Use `find_pending_trade_for_agent` before you cancel, and `find_active_trade_for_agent` before you close. With several markets, use the `_in_market` versions, so the trade you target belongs to the market you send the command to.

An `Action` also answers a few questions without matching on the variant, which helps when one agent composes others: `kind()`, `trade_id()`, `agent_id()`, and `is_open()`.

### 9d. What the engine rejects

Commands are validated before they run. A rejected command is recorded as an invalid action and costs the penalty set by `with_invalid_action_penalty`. The rules worth remembering:

- **Quantity must be positive.** This applies to `OpenCmd` and to a partial `MarketCloseCmd`.
- **Prices must be ordered.** For a long trade the order is stop loss, then entry, then take profit, from low to high. For a short trade it is reversed, so take profit, then entry, then stop loss. Any field you leave as `None` is skipped, so partial combinations are fine as long as the ones you do provide are ordered correctly.
- **Stop loss and take profit cannot be equal** in a `ModifyCmd`.
- **A trade id must be unique among live trades.** Opening with an id that is already pending or active is rejected, which is why the agent increments a counter before every open and resets it in `reset()`.
- **A market order needs a price.** If the symbol has not produced its first tick yet, the open fails. See section 4 for the safe pattern.

## 10. Running & Evaluating

### Single Agent Evaluation

Reports implement `to_file_sync(&FileConfig)` (there is no `to_file`; the config is taken by reference).

```rust
let mut env = environment().await?;
let mut agent = MyAgent::new(/* ... */);
let journal = env.evaluate_agent(&mut agent)?;

let cfg = FileConfig::default().with_dir(Path::new("chapaty/reports"));
journal.to_file_sync(&cfg)?;
journal.cumulative_returns()?.to_file_sync(&cfg)?;
journal.portfolio_performance()?.to_file_sync(&cfg)?;
journal.trade_stats()?.to_file_sync(&cfg)?;
```

### Grid Search Evaluation (Parameter Sweeping)

> **CRITICAL: GRID SEARCH EXECUTION**
>
> 1. **Eager allocation:** use `itertools::iproduct!`, filter valid parameters, assign unique IDs with `.enumerate()`, and eagerly collect into a `Vec<(usize, Agent)>`.
> 2. **API:** pass the `Vec` to `evaluate_agents`. The environment handles parallelization (`rayon`) and progress tracking.
> 3. **Runtime estimation:** for very large grids (1M or more), benchmark one agent with `env.evaluate_agent()` first.

**Grid axis boundary (must follow):**

- `GridAxis::new(start, end, step)` takes string arguments, returns `ChapatyResult`, and `.generate()` returns `Vec<f64>`. Use it only for float ranges.
- **A `GridAxis` includes both `start` and `end`**, like reading "from 0.8 to 2.0 in steps of 0.1". Floating point rounding is handled for you. If `end` does not lie on the grid, the last value is the largest step below it. `new` returns an error when `step <= 0` or `end < start`.
- Use standard iterators (`start..=end`, arrays, `Vec`) for integer and categorical axes. **Careful: the Rust range `a..b` excludes `b`.** Write the inclusive range `a..=b`, otherwise the sweep silently misses its top value.

```rust
// DO: float axis via GridAxis. Values: 0.8, 0.9, ..., 2.0 (both ends included)
let sl_values = GridAxis::new("0.8", "2.0", "0.1")?.generate();
// DO: integer axis via iterators. Values: 14, 16, ..., 60 (inclusive range)
let lookbacks: Vec<usize> = (14..=60).step_by(2).collect();
// `(14..60)` would stop at 58, because `a..b` excludes `b`.
// DON'T: GridAxis for integer-only ranges
```

```rust
use itertools::iproduct;

pub fn build(self) -> ChapatyResult<Vec<(usize, MyAgent)>> {
    let sl_mults = GridAxis::new("0.8", "2.0", "0.1")?.generate(); // floats 0.8..=2.0
    let lookbacks: Vec<i64> = vec![14, 20, 30, 45, 60];            // ints

    Ok(iproduct!(sl_mults, lookbacks)
        .filter(|(sl, _)| *sl > 0.0)
        .enumerate()
        .map(|(uid, (sl, lb))| (uid, MyAgent::new(sl, lb)))
        .collect())
}

// In main.rs:
let agents = MyAgentGrid::baseline()?.build()?;
let leaderboard = env.evaluate_agents(agents, 100)?; // keep top 100
leaderboard.to_file_sync(&FileConfig::default())?;
```

### Report API

`Journal`, `EquityCurveReport`, `Leaderboard` and `GroupCol` are in the prelude. The other report types are returned by these calls, so you rarely name them. Use these calls instead of computing metrics from the trades yourself.

```rust
let journal: Journal = env.evaluate_agent(&mut agent)?;
let equity: EquityCurveReport = env.equity_curve_report()?.into_eod()?; // one point per day

// The journal is ordered by `valuation_timestamp`, the time a result counts:
// the exit of a closed trade, the last valuation of an open one. The account
// value, drawdowns and return metrics are built on it.

// Whole run
journal.cumulative_returns()?;
journal.portfolio_performance()?;
journal.trade_stats()?;

// Per group. Also: ValuationMonth, EntryYear, TradeKind, and more in `GroupCol`.
// Every call below also works per group, for example `by_year.selection()`.
let by_year = journal.group_by([GroupCol::Symbol, GroupCol::ValuationYear]);
by_year.portfolio_performance()?;
by_year.trade_stats()?;

// Up to 100 latest, best and worst trades in one table: `selection_kind`
// (latest, best, worst), `selection_rank` from 1, then the journal columns.
// Latest: open ones first, then closed, newest first. Best: closed winners,
// biggest first. Worst: closed trades with return <= 0, biggest loss first.
journal.selection()?;

// Executed trades by the day or month of their valuation, open ones included.
// The histogram holds closed trades only.
journal.daily_returns()?;    // date, net_profit, trade_count
journal.monthly_returns()?;  // year, month, net_profit, trade_count
journal.return_histogram()?; // 20 bins of profit per trade, outliers left out

// Drawdown periods, the largest percentage first
journal.drawdowns()?; // trade by trade
equity.drawdowns()?; // day by day, open positions included
```

Every result is a report: `as_df()` gives the Polars `DataFrame` (trait `Report`), `to_json()` gives rows as JSON, and `to_file_sync(&cfg)` writes a file. To name another report type or a column enum, import it from its module, for example `use chapaty::report::selection::Selection;`. Read a column by its enum, for example `PortfolioPerformanceCol::NetProfit.as_str()`, which you import by path: `use chapaty::report::portfolio_performance::PortfolioPerformanceCol;`.

`tearsheet.html` is built from these reports in `src/tearsheet.rs`. Do not change that file (see `agent-plan.md`).

## 11. Canonical Gym Loop (for custom researchers)

```rust
let (mut obs, mut reward, mut outcome) = env.reset()?;
while !outcome.is_done() {
    let actions = obs.action_space().sample()?; // or your own policy
    (obs, reward, outcome) = env.step(actions)?;
    if outcome.is_terminal() {
        drop(obs); // release the borrow on env
        (obs, reward, outcome) = env.reset()?;
    }
}
drop(obs);
let journal = env.journal()?;
```

## 12. Indicators: Batch vs. Streaming

Chapaty has two indicator systems. Choosing the right one matters for performance and correctness.

**Which one to use.** The deciding question is whether the indicator's parameters are swept in the grid search:

- **Parameters swept per agent** (for example the SMA period is a grid parameter): use **streaming**. A batch indicator's parameters are fixed when the environment is built, so every agent in the grid would read the same values. This is the common case for grid searches.
- **Parameters fixed for the whole run, and a batch version exists:** batch is a good choice, especially with short episodes, because it has no per-episode warmup (see section 5d).
- **No batch version exists:** use streaming. The newer indicators (RMA, OBV RSI, rolling VWAP with bands) are streaming only. If no built-in streaming indicator fits either, write your own by implementing the `StreamingIndicator` trait (section 12c).

### 12a. Batch Indicators (fixed parameters, no per-episode warmup)

Batch indicators are precomputed at environment build time over the whole dataset. In `act()` reading them is O(1) and needs no agent state, and they are not reset per episode (so no warmup trap).

**Add them to a query** by pushing onto its `indicators` field, or with `.with_indicator(...)` / `.with_indicators(...)` from the `WithBatchIndicators` trait.

`BatchOhlcvIndicator` variants and their config types: `Ema(EmaConfig)`, `Sma(SmaWindow)`, `Rsi(RsiConfig)`, `Atr(AtrConfig)`, `RateOfChange(LookbackWindow)`, `Vwap(AggregatedPrice)`, `OvernightRange(SessionCfg)`.
`BatchTradesIndicator` variants: `Vwap`, `OvernightRange(SessionWindow)`.

Batch and streaming EMA, RSI, and ATR take the same config type, so the same settings give the same values in both. Build the configs with their constructors, which pick the defaults:

```rust
let ema = EmaConfig::new(EmaWindow(20));                 // seed: EwmSeed::FirstValue
let rsi = RsiConfig::new(RsiWindow(14));                 // seed: FirstValue, flat: RsiFlat::Neutral
let atr = AtrConfig::new(14);                            // smoothing: AtrSmoothingType::Rma(EwmSeed::FirstValue)
let atr_sma = AtrConfig::new(14).with_smoothing(AtrSmoothingType::Sma);
```

`AtrSmoothingType` variants: `Rma(EwmSeed)` (Wilder's smoothing), `Sma`, `Ema(EwmSeed)`. See section 12b for `EwmSeed` and `RsiFlat`.

These variants are the ground truth. Before assuming an indicator does not exist, read `indicator/batch/ohlcv.rs` or `indicator/batch/trades.rs`.

```rust
let query = OhlcvSpotQuery {
    broker: DataBroker::Binance,
    symbol: Symbol::Spot(SpotPair::BtcUsdt),
    exchange: Some(Exchange::Binance),
    period: Period::Day(1),
    batch_size: 1000,
    indicators: vec![
        BatchOhlcvIndicator::Sma(SmaWindow(20)),
        BatchOhlcvIndicator::Sma(SmaWindow(50)),
    ],
};
```

**Read a batch indicator in `act()`** by building its ID struct yourself. There is no `to_id()` for batch indicators. Every batch ID has a `parent: OhlcvId` (the OHLCV stream it is computed from, which is `query.to_id()?`), plus the same config you added. The field names are not uniform:

| Indicator     | ID struct        | Fields                               | Accessor           | Event type     | Value field                        |
| ------------- | ---------------- | ------------------------------------ | ------------------ | -------------- | ---------------------------------- |
| SMA           | `SmaId`          | `parent`, `length: SmaWindow`        | `.sma()`           | `Sma`          | `.price: Price`                    |
| EMA           | `EmaId`          | `parent`, `cfg: EmaConfig`           | `.ema()`           | `Ema`          | `.price: Price`                    |
| RSI           | `RsiId`          | `parent`, `cfg: RsiConfig`           | `.rsi()`           | `Rsi`          | `.price: Price`                    |
| ATR           | `AtrId`          | `parent`, `cfg: AtrConfig`           | `.atr()`           | `Atr`          | `.range: PriceDelta` (NOT `price`) |
| ROC           | `RocId`          | `parent`, `lookback: LookbackWindow` | `.roc()`           | `Roc`          | `.percentage: f64`                 |
| Session range | `OhlcvSessionId` | `parent`, `cfg: SessionCfg`          | `.ohlcv_session()` | `OhlcvSession` | `.high`, `.low: Price`             |

Note that the event structs have no `Event` suffix (`Sma`, `Atr`, `Roc`, `OhlcvSession`), and the value field is not always `.price`.

```rust
let ohlcv_id: OhlcvId = query.to_id()?;
let sma_id = SmaId { parent: ohlcv_id, length: SmaWindow(20) };
if let Some(sma) = obs.market_view.sma().last_event(&sma_id) {
    let value: f64 = sma.price.0;
}

// The id must carry exactly the config you put on the query, including seed and flat.
let rsi_cfg = RsiConfig::new(RsiWindow(14));
// on the query: indicators: vec![BatchOhlcvIndicator::Rsi(rsi_cfg)]
let rsi_id = RsiId { parent: ohlcv_id, cfg: rsi_cfg };
```

**Session ranges: batch vs streaming.** A `SessionCfg` is `{ window: SessionWindow, price_aggregation: AggregatedPrice }`. `SessionWindow` has ready-made presets (`us_core_session()`, `us_overnight()`, `us_extended_overnight()`, `london_core_session()`, and more) or `SessionWindow::new(timezone, start, end)`.

```rust
let session = SessionCfg {
    window: SessionWindow::us_overnight(),
    price_aggregation: AggregatedPrice::Hlc3,
};
// Batch: configured on the query, precomputed for the whole dataset, read via .ohlcv_session()
let indicators = vec![BatchOhlcvIndicator::OvernightRange(session)];
let session_id = OhlcvSessionId { parent: ohlcv_id, cfg: session };
if let Some(s) = obs.market_view.ohlcv_session().last_event(&session_id) {
    let (hi, lo) = (s.high.0, s.low.0);
}
```

Use the **batch** `OvernightRange` when the session config is fixed for the run. Use the **streaming** `StreamingOvernightRange` (stored on the agent, updated each candle) when the session parameters vary per grid agent, since changing a batch parameter means rebuilding the environment.

### 12b. Streaming Indicators (per-agent parameters, the common case)

All streaming indicators implement one trait. Store the indicator on the agent (`#[serde(skip)]`), call `.update(input)` once per new candle, and `.reset()` at the start of an episode. `update` returns a borrowed `Output`, usually `Option<T>`, which is `None` until the indicator warms up.

```rust
pub trait StreamingIndicator: Debug + Send + Sync {
    type Input;
    type Output<'a> where Self: 'a;
    fn update(&mut self, input: Self::Input) -> Self::Output<'_>;
    fn reset(&mut self);
}
```

> **GOTCHA: in `Agent::reset()`, call `indicator.reset()`. Never reconstruct.**
> `.reset()` clears state and keeps configuration. Rebuilding (`self.roc = StreamingRateOfChange::new(...)`) forces you to re-thread every config value by hand, and one mismatch silently changes the indicator between episodes.
>
> ```rust
> fn reset(&mut self) {
>     self.vol_sma.reset();   // keeps SmaWindow(15)
>     self.roc.reset();
>     self.prev_close = None; // plain state reset by hand
> }
> ```

> **GOTCHA: episode length is a hard floor on warmup.** See section 5d. A streaming indicator can never warm up across more time than one episode spans. If the warmup exceeds the episode you get zero trades, every episode, forever. Use a longer `EpisodeLength` or the batch version.

> **GOTCHA: a window of 0 panics.** Every window type (`SmaWindow`, `EmaWindow`, `RmaWindow`, `RsiWindow`, `VwapWindow`) wraps a `u16`, and every constructor panics on 0, as does `AtrConfig::new(0)`. Start integer grid axes at 1 or higher.

Read the source of each indicator (`indicator/streaming/<name>.rs`) for exact builder methods and accessors. Documented below is only what a signature does not reveal.

#### Quick reference: moving averages, oscillators, volatility

`update` returns `None` until the indicator has seen its warmup. Count the warmup in bars of the stream you feed it, and check it against the episode length (section 5d).

| Indicator                    | Constructor                                                              | `update(...)` input | Output               | Warmup                    |
| ---------------------------- | ------------------------------------------------------------------------ | ------------------- | -------------------- | ------------------------- |
| `StreamingSma`               | `StreamingSma::new(SmaWindow(n))`                                        | `f64`               | `Option<f64>`        | n bars                    |
| `StreamingEma`               | `StreamingEma::new(EmaConfig::new(EmaWindow(n)))`                        | `f64`               | `Option<f64>`        | n bars                    |
| `StreamingRma`               | `StreamingRma::new(RmaConfig::new(RmaWindow(n)))`                        | `f64`               | `Option<f64>`        | n bars                    |
| `StreamingRsi`               | `StreamingRsi::new(RsiConfig::new(RsiWindow(n)))`                        | `f64`               | `Option<f64>`, 0-100 | n + 1 bars                |
| `StreamingObvRsi`            | `StreamingObvRsi::new(RsiConfig::new(RsiWindow(n)))`                     | `Ohlcv`             | `Option<f64>`, 0-100 | n + 1 bars                |
| `StreamingAtr`               | `StreamingAtr::new(AtrConfig::new(n))`                                   | `Ohlcv`             | `Option<f64>`        | n bars                    |
| `StreamingOhlcvVwap`         | `StreamingOhlcvVwap::new(AggregatedPrice::Hlc3)`                         | `Ohlcv`             | `Option<f64>`        | first bar with volume     |
| `StreamingTradesVwap`        | `StreamingTradesVwap::new()`                                             | `TradeEvent`        | `Option<f64>`        | first trade with quantity |
| `StreamingRollingOhlcvVwap`  | `StreamingRollingOhlcvVwap::new(RollingVwapConfig::new(VwapWindow(n)))`  | `Ohlcv`             | `Option<VwapBands>`  | n bars                    |
| `StreamingRollingTradesVwap` | `StreamingRollingTradesVwap::new(RollingVwapConfig::new(VwapWindow(n)))` | `TradeEvent`        | `Option<VwapBands>`  | n trades                  |

What the names and configs mean:

- **RMA** is Wilder's running moving average: each new value has weight `1/n`. RSI and the default ATR smoothing are built on it. **EMA** uses weight `2/(n+1)`.
- **`EwmSeed`** decides how EMA and RMA (and RSI and ATR on top of them) compute their first value: `FirstValue` (default) starts from the first input, `Sma` starts from the plain average of the first n inputs, which is Wilder's original definition. Set it with `.with_seed(EwmSeed::Sma)` on `EmaConfig`, `RmaConfig`, or `RsiConfig`, and inside `AtrSmoothingType::Rma(...)` or `Ema(...)`. The warmup is the same, only the early values differ.
- **`RsiFlat`** is the RSI value when the window had no movement at all (average gain and loss both 0): `Neutral` (50, default), `Zero` (0), `Max` (100), or `Undefined` (`None`). Set it with `.with_flat(...)` on `RsiConfig`.
- **`StreamingObvRsi`** is an RSI of On Balance Volume: a bar's volume counts as a gain when its close is above the previous close, as a loss when it is below, and as neither when unchanged.
- **Cumulative vs rolling VWAP:** `StreamingOhlcvVwap` and `StreamingTradesVwap` accumulate everything since they were last reset, which is the episode start when your agent's `reset()` calls their `.reset()`. The rolling versions only use the last n bars or trades and also measure the spread around the VWAP.
- **`VwapBands`** is `{ basis: Price, deviation: PriceDelta }`. `bands.upper(mult)` and `bands.lower(mult)` return `basis ± mult * deviation` as a `Price`, so one indicator serves any number of band pairs. Keep the multipliers as agent parameters.
- **`DeviationKind`** (set with `RollingVwapConfig::new(..).with_deviation(...)`): `MeanAbsolute` (default) or `StdDev` (population standard deviation). Both are volume weighted.
- **`StreamingRollingOhlcvVwap`** weights `AggregatedPrice::Hlc3` by default. Use `.with_aggregated_price(AggregatedPrice::Close)` for the close. A bar with zero, negative, or non-finite volume keeps its slot in the window with weight 0. The output stays `None` while no bar in the window has volume.

```rust
// Build from grid parameters (u16 windows), for example in `new()` or a `with_*` method.
let rsi = StreamingRsi::new(RsiConfig::new(RsiWindow(14)));
let obv_rsi = StreamingObvRsi::new(RsiConfig::new(RsiWindow(5)).with_seed(EwmSeed::Sma));
let vwap = StreamingRollingOhlcvVwap::new(
    RollingVwapConfig::new(VwapWindow(60)).with_deviation(DeviationKind::StdDev),
)
.with_aggregated_price(AggregatedPrice::Close);

// In act(), once per new bar, inside the idempotency check.
let rsi_value: Option<f64> = self.rsi.update(candle.close.0);
let obv_rsi_value: Option<f64> = self.obv_rsi.update(*candle);
if let Some(bands) = self.vwap.update(*candle) {
    let upper: Price = bands.upper(self.band_mult);
    let lower: Price = bands.lower(self.band_mult);
}
```

#### StreamingSma

Window size is `SmaWindow`, never a bare integer. `Output = Option<f64>`.

```rust
let vol_sma = StreamingSma::new(SmaWindow(15)); // NOT StreamingSma::new(15)
```

#### StreamingHhll

`Input = IndexedOhlcv`, `Output = Option<(MarketStructureEvent, PivotPoint)>`. You supply the global index yourself, and the pivot kind comes from `pivot.trend.as_pivot_type()`.

```rust
let idx = obs.market_view.ohlcv().len(&self.m15_id).saturating_sub(1);
if let Some((evt, pivot)) = hhll.update(IndexedOhlcv { index: idx, candle: *candle }) {
    // evt: MarketStructureEvent::{BreakOfStructure | MarketStructureShift | NoChange}
    let kind: PivotType = pivot.trend.as_pivot_type(); // PivotType::High | PivotType::Low
}
```

#### StreamingFairValueGap

`Input = IndexedOhlcv`, `Output = &[FairValueGap<OpenState>]` (currently open gaps). `with_price_source` controls the fill condition only. Gap boundaries are always wick-based (`top = rhs.low`, `bottom = lhs.high`).

- `PriceSource::HighLow` (default): filled when a wick reaches the boundary.
- `PriceSource::OpenClose`: filled only when the candle body reaches it.

`StreamingFairValueGap::new(ttl_policy)` takes the time to live as a required choice. It decides when an open gap leaves the active list:

- `TtlPolicy::Filled`: a gap stays open until price fills it (the classic definition).
- `TtlPolicy::Time(duration)` / `TtlPolicy::Bars(n)`: a gap also expires once it is that old.

**Performance:** every `update` checks every open gap. With `Filled`, gaps far from the price are never filled, so on minute data over months or years the open list keeps growing and every candle gets slower. Unless the strategy really needs gaps of any age, use a time or bar limit. Pick it for the timeframe: 24 hours suits minute candles, but on daily candles it is about one bar, so use `Bars(n)` there. Ask the user which age limit fits the strategy and write it into the spec.

Do not build a manual ring buffer to recover candles around a gap. `creation_index()` is the global index of the right-hand candle, so index the live slice directly.

```rust
// The time to live is required: here gaps older than a day expire.
let fvg = StreamingFairValueGap::new(TtlPolicy::Time(chrono::Duration::hours(24)))
    .with_price_source(PriceSource::OpenClose);

let idx = obs.market_view.ohlcv().len(&self.m15_id).saturating_sub(1);
let active = fvg.update(IndexedOhlcv { index: idx, candle: *candle });

let slice = obs.market_view.ohlcv().get_slice(&self.m15_id).unwrap_or(&[]);
let sl_ref = slice.get(gap.creation_index().saturating_sub(3)); // Option<&Ohlcv>
```

### 12c. Writing a custom indicator

**You can implement any streaming indicator yourself.** If the technical analysis the specification needs is not in the library, do not stop and do not ask for it. Implement the `StreamingIndicator` trait on your own struct inside `agent.rs`, store it on the agent, and reset it in `Agent::reset()`. This is exactly the trait every built-in streaming indicator uses, so your indicator behaves the same as the built-in ones. The trait needs three things:

- `type Input`: what one update consumes (`f64`, `Ohlcv`, `TradeEvent`, or a small struct of your own).
- `type Output<'a>`: what one update returns, usually `Option<T>` where `None` means "still warming up". It can be any type, for example a struct with several lines.
- `update(&mut self, input)` and `reset(&mut self)`. `reset` must clear all history and keep the configuration.

First check the quick reference in section 12b, because several common building blocks (RMA, rolling VWAP with bands, OBV RSI) already exist. A custom indicator needs `Debug` and `Clone` (the agent derives `Clone`), and must own its data (no references).

For a fixed-size lookback window, `chapaty::ring_buffer::RingBuffer` (not in the prelude, import it by path) is ready to use: `RingBuffer::new(n)` panics on 0, `push(x)` returns the evicted oldest value once the buffer is full, `is_full()` tells you the window is warm, `iter()` visits the values in storage order (not oldest first after wrapping), and `clear()` empties it in `reset()`. To keep a rolling sum in $O(1)$, use the value `push` evicts: `sum += x - evicted.unwrap_or(0.0)`. A plain `VecDeque`, as in the examples below, is fine too.

#### Per-update cost: choose the variant deliberately

Every `update` runs once per data point, and we process millions of them (also inside grid searches). The cost of one `update` therefore matters. The example below shows the same indicator (rolling maximum) in two variants.

**Variant A: simple scan, $O(w)$ per update ($w$ = window size).** It recomputes the maximum over the whole window on every tick. It is the easiest to read and, for small windows, often as fast as Variant B or faster, because the scan runs over contiguous memory with few branches. Use it only when the window is small (roughly 200 to 1000 elements) AND the work per element is trivial (comparisons, additions). It is a bad choice for large windows: with $w = 1{,}000{,}000$ every tick touches a million values.

```rust
#[derive(Debug, Clone)] // Clone is required, because the agent that stores it derives Clone
struct RollingMaxScan {
    window: usize,
    buf: std::collections::VecDeque<f64>,
}

impl StreamingIndicator for RollingMaxScan {
    type Input = f64;
    type Output<'a> = Option<f64>;

    fn update(&mut self, x: f64) -> Option<f64> {
        self.buf.push_back(x);
        if self.buf.len() > self.window {
            self.buf.pop_front();
        }
        if self.buf.len() < self.window {
            return None; // still warming up
        }
        // O(w): visits the whole window on every tick
        self.buf.iter().copied().fold(None, |m, v| Some(m.map_or(v, |m: f64| m.max(v))))
    }

    fn reset(&mut self) {
        self.buf.clear();
    }
}
```

**Variant B: monotonic deque, amortized $O(1)$ per update.** This is the classic LeetCode "sliding window maximum". The deque only holds candidates that can still become the maximum, with strictly decreasing values from front to back, so the front is always the current maximum. Every element is pushed once and popped at most once, hence amortized $O(1)$. A single update can still cost $O(w)$ in the worst case (a new large value clears the deque). Use this variant for large windows, for expensive per-element work, and whenever you are unsure.

```rust
#[derive(Debug, Clone)] // Clone is required, because the agent that stores it derives Clone
struct RollingMaxDeque {
    window: usize,
    n: usize, // number of values seen so far (= index of the next value)
    buf: std::collections::VecDeque<(usize, f64)>, // (index, value), strictly decreasing from front to back
}

impl RollingMaxDeque {
    fn new(window: usize) -> ChapatyResult<Self> {
        if window == 0 {
            return Err(AgentError::InvalidInput("RollingMaxDeque window must be > 0".to_string()).into());
        }
        Ok(Self { window, n: 0, buf: std::collections::VecDeque::new() })
    }
}

impl StreamingIndicator for RollingMaxDeque {
    type Input = f64;
    type Output<'a> = Option<f64>;

    // NaN: comparisons with NaN are always false, so a NaN is never evicted by later
    // values and breaks the monotonic invariant (results become wrong). If NaN can
    // occur in the input, handle it explicitly (skip, reject or propagate) before
    // it reaches this indicator.
    fn update(&mut self, x: f64) -> Option<f64> {
        // Remove dominated candidates from the back: they are older and not larger
        // than x, so they can never be the maximum again.
        while self.buf.back().is_some_and(|&(_, v)| v <= x) {
            self.buf.pop_back();
        }
        self.buf.push_back((self.n, x));

        // Remove candidates from the front that have left the window.
        while self.buf.front().is_some_and(|&(i, _)| i + self.window <= self.n) {
            self.buf.pop_front();
        }

        self.n += 1;
        if self.n < self.window {
            return None; // still warming up
        }
        // Values are decreasing, so the front is the maximum of the window.
        self.buf.front().map(|&(_, v)| v)
    }

    fn reset(&mut self) {
        self.buf.clear();
        self.n = 0; // the index counter is part of the history
    }
}
```

**Which one do I use?**

- Small window (roughly 200 to 1000) and trivial work per element: Variant A is fine and keeps the code simple. This also holds for a window that is a grid parameter, as long as its whole swept range stays within that size.
- Large window (thousands up to millions), expensive work per element (multiplications, divisions, `exp`/`ln`), or unknown window size (e.g. a grid parameter whose range can go beyond roughly 1000): Variant B.
- You cannot benchmark here, so do not guess. When in doubt, use Variant B.
- The same rule applies to every indicator. Never recompute a sum, mean or extreme over the whole window on each tick if it can be maintained incrementally (running sum, monotonic deque, etc.). Rolling minimum is Variant B with `>=` instead of `<=`.
- Validate `window > 0` in the constructor and return `Err(AgentError::InvalidInput(...).into())`, as `RollingMaxDeque::new` does. Do not derive `Default` for an indicator with a window, because it yields `window == 0`, which is meaningless.

When you add a custom indicator, let the user know they can submit a pull request to the core `chapaty` library, or request it in the `#data-requests` channel on Discord, so everyone gets it.

## 13. Error Handling

Everything returns `ChapatyResult<T> = Result<T, ChapatyError>`. Use `?` to propagate engine errors (except the one call in section 4 you must not blindly `?`). To raise a logic error from your agent:

```rust
return Err(AgentError::InvalidInput("reason here".to_string()).into());
```

For missing futures data and the contract fallback rule, see "Choosing the futures contract" in section 3.
