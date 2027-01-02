# tally

![Tally on invented payments: came in, spent, left and invested on top, then the Salary column with its bonus, the Monthly column and the One-time column by category](docs/screenshot.png)

A month of money in three columns: what the job paid (salary, bonus, expenses paid back), what leaves every month, and
everything else by category. ← and → change the month.

- **Monthly:** a payment made once a month for about the same amount, three months at least, files itself there. Hovering
  any payment shows a button that moves its shop to the other column, for good.
- **Still to come:** in the current month, the monthly payments not taken yet.
- **Not counted as spent:** transfers to savings, and to a broker, which have their own figure on top.

## Files

Everything stays on the Mac, in `~/self/money/bank/state`: `payments.csv` (date, amount, category, merchant, wording),
which another script fills from the bank each morning, and `tally.json`, the names and choices.

## Install

```sh
./install.sh
```
