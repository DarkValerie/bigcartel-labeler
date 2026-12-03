mod bigcartel;
mod labels;
mod report;

use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use chrono::{DateTime, Months, NaiveDate, Utc};
use serde::Deserialize;
use tower_http::trace::{DefaultMakeSpan, DefaultOnRequest, DefaultOnResponse, TraceLayer};
use tracing::Level;
use tracing_subscriber::EnvFilter;
use typst_as_lib::{TypstEngine, TypstTemplateMainFile};

use crate::bigcartel::Client;
use crate::report::{Recipient, Rules};

#[derive(Clone)]
struct AppState {
    client: Option<Arc<Client>>,
    rules: Arc<Rules>,
    typst_engine: Arc<TypstEngine<TypstTemplateMainFile>>,
}

type HttpError = (StatusCode, String);

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let client = if let (Some(subdomain), Some(password)) = (
        env_value("BIGCARTEL_SUBDOMAIN"),
        env_value("BIGCARTEL_PASSWORD"),
    ) {
        Some(Arc::new(Client::new(subdomain, password)))
    } else {
        tracing::error!(
            "BIGCARTEL_SUBDOMAIN and BIGCARTEL_PASSWORD must be set, see POSTINSTALL.md"
        );
        None
    };

    let rules = Rules {
        gift_product_ids: env_value("BIGCARTEL_GIFT_PRODUCT_IDS")
            .map(|ids| {
                ids.split(',')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        min_monthly_cents: env_value("BIGCARTEL_MIN_MONTHLY")
            .and_then(|raw| raw.trim().trim_start_matches('$').parse::<f64>().ok())
            .map_or(500, dollars_to_cents),
    };
    tracing::info!(?rules, "label rules");

    let state = AppState {
        client,
        rules: Arc::new(rules),
        typst_engine: Arc::new(labels::build_typst_engine()),
    };

    let logged_routes = Router::new()
        .route("/", get(root))
        .route("/report/pdf", get(report_pdf))
        .route("/report/table", get(report_table))
        .route("/report/csv", get(report_csv))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(DefaultMakeSpan::new().level(Level::INFO))
                .on_request(DefaultOnRequest::new().level(Level::INFO))
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        );

    let app = Router::new()
        .route("/healthz", get(healthz))
        .merge(logged_routes)
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000")
        .await
        .expect("failed to bind to 0.0.0.0:3000");
    tracing::info!(addr = %listener.local_addr().unwrap(), "listening");
    axum::serve(listener, app).await.expect("server error");
}

fn env_value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "configured minimums are small dollar amounts"
)]
fn dollars_to_cents(dollars: f64) -> i64 {
    (dollars * 100.0).round() as i64
}

async fn healthz() -> &'static str {
    "OK"
}

const INDEX_HTML_TEMPLATE: &str = include_str!("./templates/index.html");

async fn root(State(state): State<AppState>) -> impl IntoResponse {
    let today = Utc::now().date_naive();
    let default_date = today
        .checked_sub_months(Months::new(2))
        .expect("subtracting two months from today is always a valid date");

    Html(
        INDEX_HTML_TEMPLATE
            .replace(
                "%%DEFAULT_DATE%%",
                &default_date.format("%Y-%m-%d").to_string(),
            )
            .replace("%%TODAY%%", &today.format("%Y-%m-%d").to_string())
            .replace(
                "%%MIN_MONTHLY%%",
                &report::format_money(state.rules.min_monthly_cents),
            ),
    )
}

#[derive(Debug, Deserialize)]
struct ReportQuery {
    start_date: String,
}

fn parse_start_date(raw: &str) -> Result<DateTime<Utc>, HttpError> {
    Ok(NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                format!("invalid start_date {raw:?}: expected YYYY-MM-DD"),
            )
        })?
        .and_hms_opt(0, 0, 0)
        .expect("midnight is always a valid time")
        .and_utc())
}

async fn recipients(state: &AppState, query: &ReportQuery) -> Result<Vec<Recipient>, HttpError> {
    let client = state.client.as_ref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "BIGCARTEL_SUBDOMAIN and BIGCARTEL_PASSWORD are not set, see the app's post-install notes."
                .to_string(),
        )
    })?;
    let period_start = parse_start_date(&query.start_date)?;
    let now = Utc::now();

    let orders = client
        .orders_completed_since(report::earliest_order_date(period_start))
        .await
        .map_err(|err| (StatusCode::BAD_GATEWAY, err))?;
    tracing::debug!(order_count = orders.len(), "fetched orders");

    Ok(report::select_recipients(
        &orders,
        &state.rules,
        period_start,
        now,
    ))
}

#[tracing::instrument(skip(state), fields(start_date = %query.start_date))]
async fn report_pdf(
    State(state): State<AppState>,
    Query(query): Query<ReportQuery>,
) -> Result<impl IntoResponse, HttpError> {
    let recipients = recipients(&state, &query).await?;
    let pages = labels::pages(&recipients);
    let engine = Arc::clone(&state.typst_engine);
    let pdf = tokio::task::spawn_blocking(move || labels::render_pdf(&engine, pages))
        .await
        .map_err(|err| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("PDF render task panicked: {err}"),
            )
        })?
        .map_err(|err| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("PDF generation failed: {err}"),
            )
        })?;

    Ok((
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (
                header::CONTENT_DISPOSITION,
                "inline; filename=\"bigcartel-labels.pdf\"",
            ),
        ],
        pdf,
    ))
}

#[tracing::instrument(skip(state), fields(start_date = %query.start_date))]
async fn report_csv(
    State(state): State<AppState>,
    Query(query): Query<ReportQuery>,
) -> Result<impl IntoResponse, HttpError> {
    let recipients = recipients(&state, &query).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"bigcartel-subscribers.csv\"",
            ),
        ],
        report::render_csv(&recipients),
    ))
}

#[tracing::instrument(skip(state), fields(start_date = %query.start_date))]
async fn report_table(
    State(state): State<AppState>,
    Query(query): Query<ReportQuery>,
) -> Result<impl IntoResponse, HttpError> {
    let recipients = recipients(&state, &query).await?;
    Ok(Html(report::render_table_html(&recipients)))
}
