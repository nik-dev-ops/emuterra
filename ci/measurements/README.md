# Measurements

The values `ci/quality-gate.py` compares with the budgets in `docs/budgets.md`.
Each file is named after its row id and sits in the directory of the row's rule:

| Directory | Rule |
|---|---|
| `criterion/` | benchmark time or throughput |
| `rss/` | memory |
| `fd/` | open descriptors or handles |
| `startup/` | start-up and response time |

A file holds `id`, `unit` and `candidate`, and `baseline` where one exists.
