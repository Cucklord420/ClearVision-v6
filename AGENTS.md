# Repository instructions

## Canonical policy and security

Read the current canonical guidebook at [Toe-Tickling/GUIDEBOOK.md](https://github.com/Cucklord420/Toe-Tickling/blob/main/GUIDEBOOK.md) in full before substantive changes. Record the exact version and commit actually read. On 2026-11-29, the complete current guidebook was read at policy version 1.2.6, commit `36d7903e03a10add403b4073ccf9448f9ce46cc7`, blob `dbf6ed79807663774a75ac6f8e1ccb5cce0f11a0`. Refresh this checkpoint when the canonical branch advances.

Security takes priority over features, speed, cost, convenience, migrations, and backlog closure. Preserve stricter repository-specific requirements. All new executable code, automation, validators, and tests must use Rust. Preserve existing non-Rust behavior until parity is verified and an authorized migration is complete. Inspect the repository and relevant tests before making changes. Preserve licenses, privacy, data, review requirements, and safe rollback.

## ClearVision project boundaries

This is a fork of the inherited ClearVision v6 theme. Preserve its Apache-2.0 license, upstream attribution, and the MIT notice under `lib/selectors`. Keep declarative SCSS, CSS, YAML, and workflow configuration in their appropriate formats. The current theme runtime is CSS; do not replace it with another runtime.

Use Node.js 24.22.3 for the existing build toolchain. Keep Sass pinned to 1.91.0 unless a change first demonstrates equivalent output: Sass 1.92.0 changes output ordering for nested declarations. Before changing Sass, compare generated selectors, selector order, declarations, declaration order, and color serialization against the reviewed baseline. Do not replace inherited Sass or platform interfaces without independently verified source-to-output and runtime parity.

Before changing styles, build behavior, or release files, inspect `main.scss`, `hljs.scss`, `package.json`, `package-lock.json`, `.gitlab-ci.yml`, both GitHub workflows, and `ClearVision_v6.theme.css`. Preserve theme metadata, customization settings, URLs, and branch-gated publishing unless the requested change requires an update.

The supported source checks are `npm ci`, `npm run build`, and `npm test`. Here `npm test` compiles styles; it does not prove visual compatibility in BetterDiscord or Vencord. Verify the exact changed files and final CI result. Before publishing style changes, inspect generated output and the actual distributed theme file. Never deploy, publish personalized settings, expose credentials, or relicense inherited content as an incidental step. Preserve notices and attribution for remotely imported styles and images.

A push to `master` may publish GitHub Pages. Documentation authorization alone does not authorize a deployment. Do not push directly to the default or a protected branch, force-push, bypass protections, or deploy.

## Owner-directed additions

When the owner explicitly directs an addition, modification, or implementation, carry out that work rather than treating defaults against unsolicited changes as a reason to stop. Reuse canonical work and complete authorized steps without repeated approval. For clearly requested, sanitized, non-executable documentation and instruction additions, an explicit owner request authorizes a direct update to an unprotected default branch only where actual permissions and repository rules permit it. Preserve existing content, use a fresh expected-head non-force update, inspect concurrent work, and verify saved content. For protected branches, executable changes, or required checks and reviews, use the applicable review workflow and report genuine blockers. Never infer authorization for deployment, publication, purchases, destructive operations, or unrelated changes.

## Mandatory final FMEA

For every task, subtask, project, repository, workflow, automation, decision, recommendation, change, and deliverable, perform a proportionate Failure Mode and Effects Analysis. Identify credible failure modes, causes, local and downstream effects, severity, likelihood, detectability, existing controls, mitigations, observed verification evidence, recovery or rollback, and residual risks or blockers. Prioritize severe consequences regardless of aggregate score. Use qualitative or evidence-supported ratings; mark unknowns rather than inventing probabilities. Assess risks before consequential actions and reassess after material changes or failures. Stop unsafe actions and continue independent safe work.

At the very end of every delivered result include an explicit **Final FMEA** section, concise for simple tasks and structured for complex or high-risk work. Distinguish potential from observed failures, and proposed from verified controls. Do not claim unverified completion.
