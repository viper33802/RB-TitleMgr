---
description: Redbox RE - startup work through re-startup (ad hoc; the loop runs queued questions itself)
agent: re-startup
---
startup: $ARGUMENTS
If this matches a coverage-matrix question (`uv run scripts/retool.py questions list`), use its key: tag findings with
it in "answers" and finish with `questions done|block|release`.
