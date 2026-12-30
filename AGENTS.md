Directory ownership

Before adding source, consult docs/DIRECTORY-OWNERSHIP.html. Put behavior and tests with their owning component. Explain new cross-directory dependency directions or exceptions in the PR, and update the closest ownership guidance. Check mechanical boundaries through the existing verification loop and semantic placement in review. This rule does not change any existing security, deployment or device-work approval.

Agent handoffs are structured and selective. Send one compact record with the task and scope, exact revision, change summary, check results (including skipped or not run), blockers, next action and direct evidence links. Use JSON when the receiver can select fields programmatically; use the same field names in plain-text channels. The receiving agent reads the record first and opens only the fields, diffs or receipts needed for its task. Link to evidence rather than copying logs, diffs or discussion. A handoff records scope and approval; it does not grant either.

If a browsable handoff is useful, render HTML from the same record with stable section anchors and direct links. Do not maintain a second handoff by hand. Do not create Markdown content unless the owner requests it. Preserve existing documents and required filenames; an AGENTS.md pointer may be plain text.

Finding code with CodeGraph (optional)

CodeGraph (colbymchenry/codegraph, 1.6.7) is a local code index. It is a tool for finding code, never a dependency of the site, the build or CI. Use it only where it is already set up; otherwise use rg. Do not install it for a task.

Use it for plain Rust in worker/ and orders/: who calls a function (callers NAME), what a change reaches (impact NAME), and how a request flows (explore "names or question"). Prefer callers with an exact name; explore returns about 15 KB each time.

Use rg instead for anything inside view! (components and handlers there are not indexed), functions passed by name such as .map_err(store_err), methods whose name several types share (label, json, find, new), SQL and table names, CSS, TOML and shell scripts. In those cases CodeGraph can return a short or wrong list without a warning.

Confirm every result in the source before you act on it. A caller list from CodeGraph alone is not proof that a change is safe.

The index belongs to one checkout and one revision. Build it on the branch you are working on (codegraph init --yes --local-only, about 4 seconds), run codegraph sync after edits, a pull or a branch switch, and build a separate one in each worktree. Keep .codegraph/ out of git; --local-only does that. Set DO_NOT_TRACK=1, which turns off its telemetry and update check. Do not run codegraph install, which edits agent settings.
