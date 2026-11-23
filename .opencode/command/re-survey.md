---
description: Redbox RE - survey work through re-survey (ad hoc; the loop runs queued questions itself)
agent: re-survey
---
survey: $ARGUMENTS
If this matches a coverage-matrix question (`uv run scripts/retool.py questions list`), use its key: tag findings with
it in "answers" and finish with `questions done|block|release`.
