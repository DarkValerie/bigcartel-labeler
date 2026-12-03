# Post Installation

## Set the Environment Variables

Set your Big Cartel shop subdomain and password, used for the Big Cartel API:

```bash
export LABELLER_APP_ID=000-aaa # from the Cloudron web interface
npx cloudron env set --app $LABELLER_APP_ID BIGCARTEL_SUBDOMAIN=ancomfed BIGCARTEL_PASSWORD=...
```

Optional settings:

* `BIGCARTEL_GIFT_PRODUCT_IDS`: comma-separated Big Cartel product IDs for gift subscriptions. If unset, any product with "Gift Subscription" in its name counts.
* `BIGCARTEL_MIN_MONTHLY`: smallest monthly amount that gets a posted copy, default `5`.
