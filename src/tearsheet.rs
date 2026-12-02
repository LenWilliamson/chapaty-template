use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chapaty::prelude::*;
use chrono::NaiveDate;
use object_store::{
    ClientOptions, ObjectStoreExt, gcp::GoogleCloudStorageBuilder, path::Path as ObjectPath,
};
use serde::Serialize;
use serde_json::{Map, Value};

// === Page Templates ===

const DASHBOARD: &str = include_str!("../visualization/dashboard.html");
const NO_DATA: &str = include_str!("../visualization/no-data.html");
const ERROR: &str = include_str!("../visualization/error.html");

// === Placeholder Tokens ===

const DATA: &str = "__CHAPATY_DATA__";
const AGENT_NAME: &str = "__CHAPATY_AGENT_NAME__";
const DATE_RANGE: &str = "__CHAPATY_DATE_RANGE__";
const DETAILS: &str = "__CHAPATY_DETAILS__";
const ERROR_MESSAGE: &str = "__CHAPATY_ERROR_MESSAGE__";

// === Fallback Text ===

const NOT_AVAILABLE: &str = "n/a";

// === Output File ===

const FILE_NAME: &str = "tearsheet.html";
const MIME_TYPE: &str = "text/html; charset=utf-8";

/// The tearsheet of one run, the page a user can open afterwards.
///
/// | Added                                   | Page                                         |
/// |-----------------------------------------|----------------------------------------------|
/// | no journal, or a journal without trades | `no-data.html`                               |
/// | trades, but no equity curve             | `error.html`, naming what is missing         |
/// | trades and an equity curve              | `dashboard.html`, with the results as JSON   |
///
/// Making a page can fail, which also leads to `error.html`. Without a
/// leaderboard, the dashboard says that no optimization ran.
#[derive(Debug)]
pub struct Tearsheet<'a> {
    agent_name: String,
    results_folder: String,
    results_dir: Option<PathBuf>,
    results_cloud_uri: Option<String>,
    parameterization: Option<serde_json::Result<String>>,
    journal: Option<&'a Journal>,
    equity: Option<&'a EquityCurveReport>,
    leaderboard: Option<&'a Leaderboard>,
}

impl<'a> Tearsheet<'a> {
    pub fn new(agent_name: impl Into<String>) -> Self {
        let agent_name = agent_name.into();
        Self {
            results_folder: agent_name.clone(),
            agent_name,
            results_dir: None,
            results_cloud_uri: None,
            parameterization: None,
            journal: None,
            equity: None,
            leaderboard: None,
        }
    }

    /// The name of the folder of this agent below the results location, which
    /// is where the CSV files of the run are. Defaults to the agent name.
    #[must_use]
    pub fn with_results_folder(self, folder: impl Into<String>) -> Self {
        Self {
            results_folder: folder.into(),
            ..self
        }
    }

    /// The local root folder of all results. Without it, the current
    /// directory is used. It is ignored when a cloud uri is set.
    #[must_use]
    pub fn with_results_dir(self, dir: impl Into<PathBuf>) -> Self {
        Self {
            results_dir: Some(dir.into()),
            ..self
        }
    }

    /// The `gs://` uri of the bucket folder for all results. When it is set,
    /// the page is written there and not to a local folder.
    #[must_use]
    pub fn with_results_cloud_uri(self, uri: Option<&str>) -> Self {
        Self {
            results_cloud_uri: uri.map(str::to_owned),
            ..self
        }
    }

    #[must_use]
    pub fn with_agent(self, agent: &impl Serialize) -> Self {
        Self {
            parameterization: Some(serde_json::to_string(agent)),
            ..self
        }
    }

    #[must_use]
    pub fn with_journal(self, journal: &'a Journal) -> Self {
        Self {
            journal: Some(journal),
            ..self
        }
    }

    #[must_use]
    pub fn with_equity_curve(self, equity: &'a EquityCurveReport) -> Self {
        Self {
            equity: Some(equity),
            ..self
        }
    }

    #[must_use]
    pub fn with_leaderboard(self, leaderboard: &'a Leaderboard) -> Self {
        Self {
            leaderboard: Some(leaderboard),
            ..self
        }
    }

    /// Builds the page and writes it as `tearsheet.html` next to the CSV
    /// files, in the folder of the agent. It goes to the bucket if a cloud uri
    /// was set, else to the results dir if one was set, else to the current
    /// directory.
    ///
    /// A failed write is logged and does not fail the run, because the result
    /// files are already saved. Writing the error page instead would fail the
    /// same way, since it goes to the same place.
    pub async fn save(self) {
        if let Err(err) = self.write(self.render()).await {
            eprintln!(">> WARNING: could not write {FILE_NAME}: {err:?}");
        }
    }
}

impl Tearsheet<'_> {
    /// Builds the page. It never fails: any error becomes the error page.
    fn render(&self) -> String {
        let page = match self.journal {
            Some(journal) if journal.as_df().height() > 0 => self.dashboard_page(),
            _ => Ok(self.no_data_page()),
        };
        page.unwrap_or_else(|err| self.error_page(&err))
    }

    fn dashboard_page(&self) -> Result<String> {
        let journal = self
            .journal
            .context("the journal is missing, add it with `with_journal`")?;
        let equity = self
            .equity
            .context("the equity curve is missing, add it with `with_equity_curve`")?;
        let mut data = Map::new();

        add(&mut data, &journal.portfolio_performance()?)?;
        add(&mut data, &journal.trade_stats()?)?;
        for keys in [
            vec![GroupCol::ValuationYear],
            vec![GroupCol::Symbol],
            vec![GroupCol::Symbol, GroupCol::ValuationYear],
        ] {
            let grouped = journal.group_by(keys);
            add(&mut data, &grouped.portfolio_performance()?)?;
            add(&mut data, &grouped.trade_stats()?)?;
        }
        add(&mut data, equity)?;
        add(&mut data, &equity.drawdowns()?)?;
        add(&mut data, &journal.selection()?)?;
        add(&mut data, &journal.daily_returns()?)?;
        add(&mut data, &journal.monthly_returns()?)?;
        add(&mut data, &journal.return_histogram()?)?;
        match self.leaderboard {
            Some(leaderboard) => add(&mut data, leaderboard)?,
            None => {
                data.insert("leaderboard".into(), Value::Array(Vec::new()));
            }
        }

        let capital = journal.risk_metrics_config().initial_portfolio_value();
        data.insert("initial_portfolio_value".into(), capital.into());
        data.insert("agent_name".into(), self.agent_name.as_str().into());
        let parameterization = match &self.parameterization {
            Some(Ok(json)) => Value::from(json.as_str()),
            Some(Err(err)) => anyhow::bail!("the agent could not be serialized: {err}"),
            None => Value::Null,
        };
        data.insert("agent_parameterization".into(), parameterization);

        let json = serde_json::to_string(&data)?;
        Ok(PageTemplate::new(DASHBOARD)
            .insert(DATA, Content::Json(&json))
            .render())
    }

    fn no_data_page(&self) -> String {
        let NoDataDetails {
            date_range,
            summary,
        } = self.equity.into();

        PageTemplate::new(NO_DATA)
            .insert(AGENT_NAME, Content::Text(&self.agent_name))
            .insert(DATE_RANGE, Content::Text(&date_range))
            .insert(DETAILS, Content::Text(&summary))
            .render()
    }

    fn error_page(&self, err: &anyhow::Error) -> String {
        PageTemplate::new(ERROR)
            .insert(AGENT_NAME, Content::Text(&self.agent_name))
            .insert(ERROR_MESSAGE, Content::Text(&format!("{err:?}")))
            .render()
    }

    async fn write(&self, html: String) -> Result<()> {
        let folder = &self.results_folder;
        if let Some(prefix) = self.results_cloud_uri.as_deref() {
            let uri = format!("{}/{folder}/{FILE_NAME}", prefix.trim_end_matches('/'));
            let rest = uri
                .strip_prefix("gs://")
                .context("the results cloud uri must start with gs://")?;
            let (bucket, path) = rest
                .split_once('/')
                .context("the results cloud uri must name a bucket and a path")?;
            let options = ClientOptions::new().with_content_type_for_suffix("html", MIME_TYPE);
            let store = GoogleCloudStorageBuilder::from_env()
                .with_bucket_name(bucket)
                .with_client_options(options)
                .build()?;
            let object_path = ObjectPath::from(path);
            store.put(&object_path, html.into()).await?;
            println!(">> Tearsheet written to {uri}");
        } else {
            let root = self
                .results_dir
                .as_deref()
                .unwrap_or_else(|| Path::new("."));
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir)?;
            let file = dir.join(FILE_NAME);
            std::fs::write(&file, html)?;
            println!(">> Tearsheet written to {}", file.display());
        }
        Ok(())
    }
}

// ==========================================================================================
// Helper Structs
// ==========================================================================================

/// The two texts the no data page shows about the run.
struct NoDataDetails {
    /// The first and the last day of the data, or `n/a` without a range.
    date_range: String,
    /// The sentence about the days the strategy ran, empty without a range.
    summary: String,
}

impl From<Option<&EquityCurveReport>> for NoDataDetails {
    fn from(equity: Option<&EquityCurveReport>) -> Self {
        Self::from_range(equity.and_then(day_range))
    }
}

impl NoDataDetails {
    fn from_range(range: Option<(NaiveDate, NaiveDate)>) -> Self {
        let Some((first, last)) = range else {
            return Self {
                date_range: NOT_AVAILABLE.to_string(),
                summary: String::new(),
            };
        };
        let days = (last - first).num_days();
        let unit = if days == 1 { "day" } else { "days" };
        Self {
            date_range: format!("{first} to {last}"),
            summary: format!("The strategy ran for {days} {unit} and never opened a trade."),
        }
    }
}

/// A page template and the values to put into its placeholder tokens.
struct PageTemplate {
    template: &'static str,
    values: Vec<(&'static str, String)>,
}

impl PageTemplate {
    const fn new(template: &'static str) -> Self {
        Self {
            template,
            values: Vec::new(),
        }
    }

    /// Puts `content` in for `token`, escaped for the place it lands in. A
    /// second value for the same token replaces the first.
    fn insert(mut self, token: &'static str, content: Content) -> Self {
        let value = content.escape();
        match self.values.iter_mut().find(|(t, _)| *t == token) {
            Some(entry) => entry.1 = value,
            None => self.values.push((token, value)),
        }
        self
    }

    /// Fills the tokens in one pass over the template.
    ///
    /// Values are never searched, so a value that contains another token's
    /// text, like an error message quoting `__CHAPATY_AGENT_NAME__`, stays as
    /// it is.
    fn render(self) -> String {
        let template = self.template;
        let mut hits = self
            .values
            .iter()
            .filter_map(|(token, value)| {
                template.find(token).map(|at| (at, *token, value.as_str()))
            })
            .collect::<Vec<(usize, &str, &str)>>();
        hits.sort_by_key(|hit| hit.0);

        let added = self
            .values
            .iter()
            .map(|(_, value)| value.len())
            .sum::<usize>();
        let mut out = String::with_capacity(template.len() + added);
        let mut at = 0;
        for (start, token, value) in hits {
            out.push_str(&template[at..start]);
            out.push_str(value);
            at = start + token.len();
        }
        out.push_str(&template[at..]);
        out
    }
}

// ==========================================================================================
// Helper Enums
// ==========================================================================================

/// A value for a token, and what kind of place it lands in on the page.
/// Each kind is escaped in its own way, see [`Content::escape`].
#[derive(Clone, Copy)]
enum Content<'a> {
    /// Plain text the page shows, like a name or an error message. The
    /// browser reads it back as text, so `&`, `<`, `>`, `"` and `'` become
    /// HTML entities and nothing in it can be taken for markup.
    Text(&'a str),
    /// JSON that sits inside a `<script type="application/json">` tag. HTML
    /// entities would break it there. The only danger is a `</script>` that
    /// ends the tag early, so every `<` becomes `\u003c`, which JSON reads
    /// back as `<`.
    Json(&'a str),
}

impl Content<'_> {
    fn escape(&self) -> String {
        match self {
            Self::Text(text) => escape_html(text),
            Self::Json(json) => json.replace('<', "\\u003c"),
        }
    }
}

// ==========================================================================================
// Helper Functions
// ==========================================================================================

fn add<R: ToJson + ReportName>(data: &mut Map<String, Value>, report: &R) -> Result<()> {
    data.insert(report.base_name(), report.to_json()?);
    Ok(())
}

fn day_range(equity: &EquityCurveReport) -> Option<(NaiveDate, NaiveDate)> {
    Some((equity.first_date()?, equity.last_date()?))
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("a valid date")
    }

    /// No token is left in the page, so none was missed or misspelled. The
    /// prefix alone is not checked, because the page script names it too.
    fn assert_filled(page: &str) {
        for token in [DATA, AGENT_NAME, DATE_RANGE, DETAILS, ERROR_MESSAGE] {
            assert!(!page.contains(token), "{token} was not replaced");
        }
    }

    #[test]
    fn test_no_data_page_has_no_token_left() {
        assert_filled(&Tearsheet::new("bot").render());
    }

    #[test]
    fn test_error_page_has_no_token_left() {
        let page = Tearsheet::new("bot").error_page(&anyhow::anyhow!("it broke"));
        assert_filled(&page);
    }

    #[test]
    fn test_dashboard_template_has_no_token_left() {
        let page = PageTemplate::new(DASHBOARD)
            .insert(DATA, Content::Json("{}"))
            .render();
        assert_filled(&page);
    }

    #[test]
    fn test_a_value_that_names_a_token_is_not_replaced_again() {
        let page =
            Tearsheet::new(AGENT_NAME).error_page(&anyhow::anyhow!("could not read {AGENT_NAME}"));
        assert!(page.contains("could not read __CHAPATY_AGENT_NAME__"));
    }

    #[test]
    fn test_the_same_token_twice_keeps_the_last_value() {
        let page = PageTemplate::new("a __CHAPATY_X__ b")
            .insert("__CHAPATY_X__", Content::Text("one"))
            .insert("__CHAPATY_X__", Content::Text("two"))
            .render();
        assert_eq!(page, "a two b");
    }

    #[test]
    fn test_json_escapes_only_the_less_than_sign() {
        let page = PageTemplate::new("[__CHAPATY_X__]")
            .insert("__CHAPATY_X__", Content::Json(r#"{"a":"</script>"}"#))
            .render();
        assert_eq!(page, r#"[{"a":"\u003c/script>"}]"#);
    }

    #[test]
    fn test_no_data_details_name_the_range_and_the_days() {
        let details = NoDataDetails::from_range(Some((day(2024, 1, 1), day(2024, 1, 31))));
        assert_eq!(details.date_range, "2024-01-01 to 2024-01-31");
        assert_eq!(
            details.summary,
            "The strategy ran for 30 days and never opened a trade."
        );
    }

    #[test]
    fn test_no_data_details_use_the_singular_for_one_day() {
        let details = NoDataDetails::from_range(Some((day(2024, 1, 1), day(2024, 1, 2))));
        assert_eq!(
            details.summary,
            "The strategy ran for 1 day and never opened a trade."
        );
    }

    #[test]
    fn test_no_data_details_without_a_range_say_n_a_and_add_no_sentence() {
        let details = NoDataDetails::from_range(None);
        assert_eq!(details.date_range, "n/a");
        assert_eq!(details.summary, "");
    }
}
