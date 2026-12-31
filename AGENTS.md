Directory ownership

Before adding source, consult docs/DIRECTORY-OWNERSHIP.html. Put behavior and tests with their owning component. Explain new cross-directory dependency directions or exceptions in the PR, and update the closest ownership guidance. Check mechanical boundaries through the existing verification loop and semantic placement in review. This rule does not change any existing security, deployment or device-work approval.

Agent handoffs are structured and selective. Send one compact record with the task and scope, exact revision, change summary, check results (including skipped or not run), blockers, next action and direct evidence links. Use JSON when the receiver can select fields programmatically; use the same field names in plain-text channels. The receiving agent reads the record first and opens only the fields, diffs or receipts needed for its task. Link to evidence rather than copying logs, diffs or discussion. A handoff records scope and approval; it does not grant either.

If a browsable handoff is useful, render HTML from the same record with stable section anchors and direct links. Do not maintain a second handoff by hand. Do not create Markdown content unless the owner requests it. Preserve existing documents and required filenames; an AGENTS.md pointer may be plain text.

Finding code with CodeGraph (optional)

CodeGraph (colbymchenry/codegraph, 1.6.7) is a local code index. It is a tool for finding code, never a dependency of the site, the build or CI. Use it only where it is already set up; otherwise use rg. Do not install it for a task.

An index is valid for one full revision. Before you query, compare the full commit it was built from with the commit you are working on. If they differ, or you cannot tell, use rg. Never query an index of another branch as if it were yours: an index of main does not describe the live branch.

Use it for plain Rust in worker/ and orders/: who calls a function (callers NAME), what a change reaches (impact NAME), and how a request flows (explore "names or question"). Prefer callers with an exact name; explore returned about 15 KB each time.

Known limits, as observed on this repository with 1.6.7 in December 2026. They are not a full list, and another version may differ. It found no components or calls inside view!. It missed most functions passed by name, such as .map_err(store_err). It returned missing and wrong callers for method names that several types share, such as label and json. It did not index SQL, CSS, TOML or shell scripts. It gave no warning in these cases, so use rg for them.

Confirm every result in the source before you act on it. A caller list from CodeGraph alone is not proof that a change is safe.

Build or refresh an index only when that is part of what you were cleared to do. Keep it private to the machine and to the checkout (codegraph init --yes --local-only, then codegraph sync), one for each worktree, and keep .codegraph/ out of git. Set CODEGRAPH_TELEMETRY=0 and DO_NOT_TRACK=1 for every command, and add --no-telemetry when you start its MCP server. Do not run codegraph install, which edits agent settings.
