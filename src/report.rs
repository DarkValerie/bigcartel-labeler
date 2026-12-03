use std::collections::HashMap;
use std::fmt::Write as _;

use chrono::{DateTime, Months, NaiveDate, Utc};

use crate::bigcartel::Order;

pub const GIFT_MONTHS: u32 = 12;

#[derive(Debug, Clone)]
pub struct Rules {
    pub gift_product_ids: Vec<String>,
    pub min_monthly_cents: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Monthly,
    Gift { until: NaiveDate },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recipient {
    pub name: String,
    pub email: String,
    pub lines: Vec<String>,
    pub kind: Kind,
    pub amount_cents: i64,
    pub last_order: NaiveDate,
    pub order_id: String,
    pub note: String,
}

impl Recipient {
    pub fn kind_label(&self) -> String {
        match self.kind {
            Kind::Monthly => format!("Monthly {}", format_money(self.amount_cents)),
            Kind::Gift { until } => format!(
                "Gift {} until {}",
                format_money(self.amount_cents),
                until.format("%Y-%m-%d")
            ),
        }
    }

    pub fn address_single_line(&self) -> String {
        self.lines.join(", ")
    }
}

impl Rules {
    fn is_gift(&self, order: &Order) -> bool {
        order.items.iter().any(|item| {
            if self.gift_product_ids.is_empty() {
                item.product_name
                    .to_lowercase()
                    .contains("gift subscription")
            } else {
                item.product_id
                    .as_ref()
                    .is_some_and(|id| self.gift_product_ids.contains(id))
            }
        })
    }

    fn is_monthly(order: &Order) -> bool {
        order.items.iter().all(|item| item.product_id.is_none())
    }

    pub fn classify(
        &self,
        order: &Order,
        period_start: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Option<Kind> {
        if !order.payment_status.eq_ignore_ascii_case("completed") {
            return None;
        }
        let completed_at = order.completed_at?;
        if completed_at > now {
            return None;
        }

        if self.is_gift(order) {
            let until = completed_at.checked_add_months(Months::new(GIFT_MONTHS))?;
            return (until >= period_start).then(|| Kind::Gift {
                until: until.date_naive(),
            });
        }

        if Self::is_monthly(order)
            && order.total_cents >= self.min_monthly_cents
            && completed_at >= period_start
        {
            return Some(Kind::Monthly);
        }

        None
    }
}

pub fn earliest_order_date(period_start: DateTime<Utc>) -> NaiveDate {
    period_start
        .checked_sub_months(Months::new(GIFT_MONTHS))
        .unwrap_or(period_start)
        .date_naive()
}

pub fn select_recipients(
    orders: &[Order],
    rules: &Rules,
    period_start: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Vec<Recipient> {
    let mut by_key: HashMap<String, Recipient> = HashMap::new();

    for order in orders {
        let Some(kind) = rules.classify(order, period_start, now) else {
            continue;
        };
        let Some(completed_at) = order.completed_at else {
            continue;
        };
        let recipient = Recipient {
            name: display_name(order),
            email: order.email.clone(),
            lines: address_lines(order),
            kind,
            amount_cents: order.total_cents,
            last_order: completed_at.date_naive(),
            order_id: order.id.clone(),
            note: order.note.clone(),
        };

        let key = recipient_key(&recipient);
        match by_key.get(&key) {
            Some(existing) if existing.last_order > recipient.last_order => {}
            _ => {
                by_key.insert(key, recipient);
            }
        }
    }

    let mut recipients: Vec<Recipient> = by_key.into_values().collect();
    recipients.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.order_id.cmp(&b.order_id))
    });
    recipients
}

fn recipient_key(recipient: &Recipient) -> String {
    format!(
        "{}|{}",
        recipient.name.to_lowercase(),
        recipient.lines.join("|").to_lowercase()
    )
}

fn display_name(order: &Order) -> String {
    let name = format!("{} {}", order.first_name, order.last_name)
        .trim()
        .to_string();
    if name.is_empty() {
        order.email.clone()
    } else {
        name
    }
}

fn address_lines(order: &Order) -> Vec<String> {
    let mut lines = Vec::new();
    for line in [&order.address_1, &order.address_2] {
        if !line.is_empty() {
            lines.push(line.clone());
        }
    }
    let locality = [&order.city, &order.state, &order.zip]
        .into_iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    if !locality.is_empty() {
        lines.push(locality);
    }
    if !order.country.is_empty() {
        lines.push(order.country.clone());
    }
    lines
}

pub fn format_money(cents: i64) -> String {
    format!("${}.{:02}", cents / 100, (cents % 100).abs())
}

const CSV_HEADER: &str =
    "name,email,address,type,amount,last_order_date,gift_until,order_id,order_note\n";

pub fn render_csv(recipients: &[Recipient]) -> String {
    let mut csv = String::from(CSV_HEADER);
    for recipient in recipients {
        let gift_until = match recipient.kind {
            Kind::Gift { until } => until.format("%Y-%m-%d").to_string(),
            Kind::Monthly => String::new(),
        };
        let kind = match recipient.kind {
            Kind::Monthly => "monthly",
            Kind::Gift { .. } => "gift",
        };
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{},{},{}",
            csv_field(&recipient.name),
            csv_field(&recipient.email),
            csv_field(&recipient.address_single_line()),
            kind,
            csv_field(&format_money(recipient.amount_cents)),
            recipient.last_order.format("%Y-%m-%d"),
            gift_until,
            csv_field(&recipient.order_id),
            csv_field(&recipient.note),
        );
    }
    csv
}

pub fn render_table_html(recipients: &[Recipient]) -> String {
    let mut html = String::from(
        "<table><thead><tr><th>Name</th><th>Address</th><th>Type</th>\
         <th>Last order</th><th>Order</th><th>Note</th></tr></thead><tbody>",
    );
    for recipient in recipients {
        let _ = write!(
            html,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            html_escape(&recipient.name),
            html_escape(&recipient.address_single_line()),
            html_escape(&recipient.kind_label()),
            recipient.last_order.format("%Y-%m-%d"),
            html_escape(&recipient.order_id),
            html_escape(&recipient.note),
        );
    }
    html.push_str("</tbody></table>");
    html
}

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bigcartel::Item;
    use chrono::TimeZone;

    fn at(year: i32, month: u32, day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap()
    }

    fn order(id: &str, total_cents: i64, completed: DateTime<Utc>, items: Vec<Item>) -> Order {
        Order {
            id: id.to_string(),
            first_name: format!("Name{id}"),
            last_name: "Comrade".to_string(),
            email: format!("{id}@example.com"),
            address_1: format!("{id} Union St"),
            city: "Ipswich".to_string(),
            state: "QLD".to_string(),
            zip: "4305".to_string(),
            country: "Australia".to_string(),
            total_cents,
            payment_status: "completed".to_string(),
            completed_at: Some(completed),
            items,
            ..Order::default()
        }
    }

    fn gift_item() -> Item {
        Item {
            product_id: Some("122349804".to_string()),
            product_name: "Gift Subscription".to_string(),
            option_name: "Gift subscription".to_string(),
        }
    }

    fn shop_item() -> Item {
        Item {
            product_id: Some("555".to_string()),
            product_name: "T-shirt".to_string(),
            option_name: "M".to_string(),
        }
    }

    fn rules() -> Rules {
        Rules {
            gift_product_ids: vec!["122349804".to_string()],
            min_monthly_cents: 500,
        }
    }

    #[test]
    fn monthly_orders_need_at_least_the_minimum() {
        let start = at(2026, 10, 1);
        let now = at(2026, 12, 3);
        let rules = rules();
        assert_eq!(
            rules.classify(&order("a", 500, at(2026, 11, 5), vec![]), start, now),
            Some(Kind::Monthly)
        );
        assert_eq!(
            rules.classify(&order("b", 1000, at(2026, 11, 5), vec![]), start, now),
            Some(Kind::Monthly)
        );
        assert_eq!(
            rules.classify(&order("c", 400, at(2026, 11, 5), vec![]), start, now),
            None
        );
    }

    #[test]
    fn monthly_orders_before_the_period_are_left_out() {
        let rules = rules();
        assert_eq!(
            rules.classify(
                &order("a", 500, at(2026, 9, 20), vec![]),
                at(2026, 10, 1),
                at(2026, 12, 3)
            ),
            None
        );
    }

    #[test]
    fn gifts_last_twelve_months_from_payment() {
        let rules = rules();
        let now = at(2026, 12, 3);
        let gift = order("g", 6000, at(2025, 12, 10), vec![gift_item()]);
        assert_eq!(
            rules.classify(&gift, at(2026, 10, 1), now),
            Some(Kind::Gift {
                until: NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()
            })
        );
        assert_eq!(rules.classify(&gift, at(2026, 12, 11), now), None);
    }

    #[test]
    fn gift_amount_does_not_need_to_meet_the_monthly_minimum_rule() {
        let rules = rules();
        let solidarity_gift = order("g", 12000, at(2026, 11, 1), vec![gift_item()]);
        assert!(matches!(
            rules.classify(&solidarity_gift, at(2026, 10, 1), at(2026, 12, 3)),
            Some(Kind::Gift { .. })
        ));
    }

    #[test]
    fn other_shop_orders_and_unpaid_orders_are_ignored() {
        let rules = rules();
        let start = at(2026, 10, 1);
        let now = at(2026, 12, 3);
        assert_eq!(
            rules.classify(
                &order("t", 4000, at(2026, 11, 1), vec![shop_item()]),
                start,
                now
            ),
            None
        );
        let mut unpaid = order("u", 500, at(2026, 11, 1), vec![]);
        unpaid.payment_status = "pending".to_string();
        assert_eq!(rules.classify(&unpaid, start, now), None);
    }

    #[test]
    fn gift_matching_falls_back_to_product_name() {
        let rules = Rules {
            gift_product_ids: Vec::new(),
            min_monthly_cents: 500,
        };
        let mut item = gift_item();
        item.product_id = Some("999".to_string());
        assert!(matches!(
            rules.classify(
                &order("g", 6000, at(2026, 11, 1), vec![item]),
                at(2026, 10, 1),
                at(2026, 12, 3)
            ),
            Some(Kind::Gift { .. })
        ));
    }

    #[test]
    fn repeat_monthly_orders_give_one_label_with_the_latest_order() {
        let rules = rules();
        let first = order("a", 500, at(2026, 10, 5), vec![]);
        let mut second = order("a", 500, at(2026, 11, 5), vec![]);
        second.id = "a2".to_string();
        let recipients =
            select_recipients(&[first, second], &rules, at(2026, 10, 1), at(2026, 12, 3));
        assert_eq!(recipients.len(), 1);
        assert_eq!(recipients[0].order_id, "a2");
        assert_eq!(
            recipients[0].lines,
            vec!["a Union St", "Ipswich QLD 4305", "Australia"]
        );
    }

    #[test]
    fn csv_quotes_fields_with_commas() {
        let rules = rules();
        let mut gift = order("g", 12000, at(2026, 11, 1), vec![gift_item()]);
        gift.note = "To Emma, with love".to_string();
        let csv = render_csv(&select_recipients(
            &[gift],
            &rules,
            at(2026, 10, 1),
            at(2026, 12, 3),
        ));
        assert!(csv.starts_with(CSV_HEADER));
        assert!(csv.contains(
            "\"g Union St, Ipswich QLD 4305, Australia\",gift,$120.00,2026-11-01,2027-11-01,g,\"To Emma, with love\""
        ));
    }
}
