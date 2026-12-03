use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use tokio::sync::OnceCell;

const API_BASE: &str = "https://api.bigcartel.com/v1";
const USER_AGENT: &str = "Big Cartel Labeler/0.1 (https://ancomfed.org)";
const PAGE_LIMIT: usize = 100;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Item {
    pub product_id: Option<String>,
    pub product_name: String,
    pub option_name: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Order {
    pub id: String,
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    pub note: String,
    pub address_1: String,
    pub address_2: String,
    pub city: String,
    pub state: String,
    pub zip: String,
    pub country: String,
    pub total_cents: i64,
    pub payment_status: String,
    pub completed_at: Option<DateTime<Utc>>,
    pub items: Vec<Item>,
}

pub struct Client {
    http: reqwest::Client,
    subdomain: String,
    password: String,
    account_id: OnceCell<String>,
}

impl Client {
    pub fn new(subdomain: String, password: String) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .build()
            .expect("the HTTP client configuration is static and valid");
        Self {
            http,
            subdomain,
            password,
            account_id: OnceCell::new(),
        }
    }

    async fn get(&self, url: &str, query: &[(&str, String)]) -> Result<Value, String> {
        let response = self
            .http
            .get(url)
            .basic_auth(&self.subdomain, Some(&self.password))
            .header("Accept", "application/vnd.api+json")
            .query(query)
            .send()
            .await
            .map_err(|err| format!("request to Big Cartel failed: {err}"))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|err| format!("reading Big Cartel response failed: {err}"))?;
        if !status.is_success() {
            return Err(format!("Big Cartel returned {status}: {body}"));
        }
        serde_json::from_str(&body).map_err(|err| format!("Big Cartel sent invalid JSON: {err}"))
    }

    async fn account_id(&self) -> Result<&str, String> {
        self.account_id
            .get_or_try_init(|| async {
                let document = self.get(&format!("{API_BASE}/accounts"), &[]).await?;
                document
                    .pointer("/data/0/id")
                    .and_then(value_as_string)
                    .ok_or_else(|| "Big Cartel did not return an account id".to_string())
            })
            .await
            .map(String::as_str)
    }

    pub async fn orders_completed_since(&self, from: NaiveDate) -> Result<Vec<Order>, String> {
        let account_id = self.account_id().await?;
        let url = format!("{API_BASE}/accounts/{account_id}/orders");
        let mut orders = Vec::new();
        let mut offset = 0usize;

        loop {
            let query = [
                (
                    "filter[completed_at_from]",
                    from.format("%Y-%m-%d").to_string(),
                ),
                ("sort", "completed_at".to_string()),
                ("page[limit]", PAGE_LIMIT.to_string()),
                ("page[offset]", offset.to_string()),
            ];
            let document = self.get(&url, &query).await?;
            let page = parse_orders(&document);
            let page_len = page.len();
            orders.extend(page);
            tracing::debug!(offset, page_len, "fetched order page");

            let has_next = document
                .pointer("/links/next")
                .is_some_and(|next| !next.is_null());
            if page_len < PAGE_LIMIT && !has_next || page_len == 0 {
                break;
            }
            offset += page_len;
        }

        Ok(orders)
    }
}

pub fn parse_orders(document: &Value) -> Vec<Order> {
    let included_items: HashMap<String, Item> = document
        .get("included")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|resource| resource.get("type").and_then(Value::as_str) == Some("items"))
        .filter_map(|resource| {
            let id = resource.get("id").and_then(value_as_string)?;
            Some((id, parse_item(resource)))
        })
        .collect();

    document
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|resource| parse_order(resource, &included_items))
        .collect()
}

fn parse_order(resource: &Value, included_items: &HashMap<String, Item>) -> Order {
    let attributes = resource.get("attributes").unwrap_or(&Value::Null);
    let text = |key: &str| {
        attributes
            .get(key)
            .and_then(value_as_string)
            .unwrap_or_default()
            .trim()
            .to_string()
    };

    let items = resource
        .pointer("/relationships/items/data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|reference| reference.get("id").and_then(value_as_string))
        .filter_map(|id| included_items.get(&id).cloned())
        .collect();

    Order {
        id: resource
            .get("id")
            .and_then(value_as_string)
            .unwrap_or_default(),
        first_name: text("customer_first_name"),
        last_name: text("customer_last_name"),
        email: text("customer_email"),
        note: text("customer_note"),
        address_1: text("shipping_address_1"),
        address_2: text("shipping_address_2"),
        city: text("shipping_city"),
        state: text("shipping_state"),
        zip: text("shipping_zip"),
        country: text("shipping_country_name"),
        total_cents: attributes.get("total").map_or(0, money_cents),
        payment_status: text("payment_status"),
        completed_at: attributes
            .get("completed_at")
            .and_then(Value::as_str)
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .map(|datetime| datetime.with_timezone(&Utc)),
        items,
    }
}

fn parse_item(resource: &Value) -> Item {
    let attributes = resource.get("attributes").unwrap_or(&Value::Null);
    let text = |key: &str| {
        attributes
            .get(key)
            .and_then(value_as_string)
            .unwrap_or_default()
    };
    let product_id = attributes
        .get("product_id")
        .and_then(value_as_string)
        .or_else(|| {
            resource
                .pointer("/relationships/product/data/id")
                .and_then(value_as_string)
        })
        .filter(|id| !id.trim().is_empty());

    Item {
        product_id,
        product_name: text("product_name"),
        option_name: text("product_option_name"),
    }
}

fn value_as_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "order totals are far below i64::MAX cents"
)]
fn money_cents(value: &Value) -> i64 {
    let amount = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    };
    amount.map_or(0, |amount| (amount * 100.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_orders_with_included_items() {
        let document = json!({
            "data": [{
                "id": "ABCD-123",
                "type": "orders",
                "attributes": {
                    "customer_first_name": "Rosa ",
                    "customer_last_name": "Luxemburg",
                    "customer_email": "rosa@example.com",
                    "customer_note": "For Emma",
                    "shipping_address_1": "1 Union St",
                    "shipping_address_2": "",
                    "shipping_city": "Ipswich",
                    "shipping_state": "QLD",
                    "shipping_zip": "4305",
                    "shipping_country_name": "Australia",
                    "total": 60.0,
                    "payment_status": "completed",
                    "completed_at": "2026-11-02T10:15:00-07:00"
                },
                "relationships": {
                    "items": { "data": [{ "id": "9", "type": "items" }] }
                }
            }],
            "included": [
                { "id": "AUD", "type": "currency", "attributes": {} },
                {
                    "id": "9",
                    "type": "items",
                    "attributes": {
                        "product_name": "Gift Subscription",
                        "product_option_name": "Gift subscription",
                        "product_id": 122_349_804
                    }
                }
            ]
        });

        let orders = parse_orders(&document);
        assert_eq!(orders.len(), 1);
        let order = &orders[0];
        assert_eq!(order.first_name, "Rosa");
        assert_eq!(order.total_cents, 6000);
        assert_eq!(order.note, "For Emma");
        assert_eq!(
            order.completed_at.map(|at| at.to_rfc3339()),
            Some("2026-11-02T17:15:00+00:00".to_string())
        );
        assert_eq!(
            order.items,
            vec![Item {
                product_id: Some("122349804".to_string()),
                product_name: "Gift Subscription".to_string(),
                option_name: "Gift subscription".to_string(),
            }]
        );
    }

    #[test]
    fn reads_totals_sent_as_strings() {
        assert_eq!(money_cents(&json!("10.50")), 1050);
        assert_eq!(money_cents(&json!(4.99)), 499);
        assert_eq!(money_cents(&json!(null)), 0);
    }
}
