# Big Cartel Labeller

Printable Picket Line shipping labels from Big Cartel orders, packaged for Cloudron. Based on [Labeler](https://github.com/zeroecks/labeler), which keeps handling the Stripe subscriptions.

## Who gets a label

For a chosen start date:

* **Monthly subscribers**: Big Cartel Subscriptions orders paid since the start date, of `BIGCARTEL_MIN_MONTHLY` ($5) or more. Each subscriber gets one label.
* **Gift subscriptions**: one-off gift orders paid within the 12 months before the start date or after it. They drop off 12 months after payment.

Everything else (donations, merchandise, monthly amounts under the minimum, unpaid orders) is left out.

## Configuration

| Variable | Required | Meaning |
| --- | --- | --- |
| `BIGCARTEL_SUBDOMAIN` | yes | Shop subdomain, e.g. `ancomfed` |
| `BIGCARTEL_PASSWORD` | yes | Shop password, for Big Cartel API basic auth |
| `BIGCARTEL_GIFT_PRODUCT_IDS` | no | Comma-separated gift product IDs; defaults to matching "Gift Subscription" by name |
| `BIGCARTEL_MIN_MONTHLY` | no | Minimum monthly amount for a posted copy, default `5` |

## Build and install on Cloudron

```bash
npx cloudron login my.cloudron.example
npx cloudron build
npx cloudron install --location labels
npx cloudron env set --app labels BIGCARTEL_SUBDOMAIN=ancomfed BIGCARTEL_PASSWORD=...
```

## Development

```bash
cargo test
BIGCARTEL_SUBDOMAIN=ancomfed BIGCARTEL_PASSWORD=... cargo run
```

Then open http://localhost:3000.
