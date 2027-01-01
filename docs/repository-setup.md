# Repository setup and review

## Workflow

Bootstrap project instructions, docs, and tooling on `main`. Subsequent work uses feature branches and pull requests. Owner branches begin with `cb/`; titles describe the behavior or outcome.

Feature PRs are merged with a merge commit once the four required jobs (**macOS Rust and desktop build**, **Windows Arm Rust and desktop build**, **Frontend and browser behavior** and **Contribution metadata**) have each concluded success on the PR's exact head commit. Wait for an explicit success from all four checks. A missing, skipped, cancelled or failed required check blocks the merge. Only changes confined to `docs/` and root-level Markdown files skip both platform builds. The two required platform checks still run and must succeed. Any other changed path, including frontend files, shared scripts and `LICENSES/`, selects both builds. No manual dispatch is needed for a documentation-only PR. Update a behind branch with `git fetch origin main` and `git merge --signoff origin/main`, then merge with `gh pr merge <number> --merge --match-head-commit <head>` so nothing pushed after the checks can land. If GitHub refuses because `main` moved, update and re-check once; after a second refusal, stop and report the PR as blocked. Repository auto-merge stays off. The PR body states what ran and what was not validated, such as real meetings or real devices.

## Automated checks

The [Checks workflow](../.github/workflows/checks.yml) runs on pull request commits and updates to `main`. The [Contributions workflow](../.github/workflows/contributions.yml) runs on pull request commits and on edits to a pull request's title or body, so an edit re-checks the text without restarting the builds. Both use read-only repository permissions and pinned action revisions. They define:

- **Contribution metadata** (Contributions workflow): every PR commit needs a sign-off trailer matching its author. Common tool-attribution credits in commits and PR text are rejected, including after PR text edits. The check does not verify a human's legal identity or acceptance of the contributor agreement; the maintainer must review each contributor's acceptance before merging.
- **Frontend and browser behavior:** contribution-check and release pre-flight regression tests, formatting, TypeScript/build, and Playwright checks in Chromium and WebKit. When a browser test fails, its trace is kept as a run artifact for 7 days. Each engine's tests run in six parallel jobs, **Browser behavior (chromium or webkit, part 1–6 of 6)**, split by Playwright's `--shard`; the other checks in this list run once, in the first Chromium part. **Frontend and browser behavior** is the job that combines them. It passes only when every part succeeded and their results together contain every test that `playwright test --list` finds for that commit, exactly once per engine. Its log and the run summary give one line per engine with the number of tests, passed, failed, flaky and skipped; quote that line rather than adding up the parts.

  A whole engine took 22–34 minutes on 22 December 2026, against a limit of 35, so its tests were split into three parts. A fourth was added on 26 December, with about 1,610 tests per engine: the second WebKit part took 16 minutes in one run and passed its limit of 20 in the next, on a slower machine, with no test failing. Since 1 January 2027 there are six, with 2,005 tests per engine: in 24 successful runs the third WebKit part had taken more than 15 minutes seven times, and 17.6 at most. Five were tried first and gained nothing, for the reason below. `tests/playback-clock.spec.ts` measures about 5.6 minutes of real-time audio in series, so the part that holds it takes at least that long. Near the end of a part it also leaves the other worker with nothing to do: with five parts it came last in the third, which took 16 minutes. With six it falls in the middle of the fourth, and the recorded times of two runs give about 11 minutes of tests for the slowest part. Look at where it falls before changing the number of parts. When the summary shows a part regularly above 15 minutes, add a part in the workflow rather than raising that limit.

- **macOS Rust and desktop build** and **Windows Arm Rust and desktop build** report the outcome of change detection and the corresponding platform job. Each passes when detection succeeds and either selects a successful build or explicitly excludes it and the build is skipped. Missing detector output or an unexpected skip fails the check. A normal manual dispatch selects both builds.

**Build and test on macOS** runs Rust formatting, unit tests, Clippy with warnings denied, and an unsigned development app build using the pinned Rust toolchain, a check that the committed [third-party notices](release-path.md#third-party-notices) match the dependencies, and the offline [release pre-flight](release-path.md#pre-flight-script) on that bundle. It also compiles the lab's window-capture helper (`scripts/lab-window-capture.swift`) with the lab's own build function, without running it. The workflow holds no signing secret and performs no signing or release publication.

**Build and test on Windows Arm** runs the standalone playback tests, Rust tests, Clippy and the desktop debug build.

When selected, the macOS and Windows jobs restore compiled Rust dependencies from a cache that only runs on `main` save; the project's own crate is always rebuilt and tested.

Native tests currently exercise the engine; the app build is not an automated interactive window test. A successful browser run does not establish macOS focus or screen-sharing behavior.

A repository ruleset on `main` blocks deletion and force pushes, requires a pull request, and requires the four jobs above to pass on a branch that is up to date with `main`. It requires no approving review, since the project has one maintainer. Repository admins can bypass the ruleset; the merge practice above does not use that bypass. GitHub secret scanning and push protection are on. Public fixtures and build artifacts still require manual privacy review.

## External automated review

Graphide review is deferred while the initial prototype takes shape. Keep automatic reviews off until the maintainer explicitly enables them. Creating a PR does not authorize changing review settings or starting a paid service.

When review is enabled, limit access to selected public repositories and verify Rust/native analysis on an actual PR. Focus on capture lifecycle, bounded buffers, threading, IPC validation, retention, and outbound data paths. Never provide real meeting fixtures or recordings to a review service.

## Handling findings

Name each finding, explain the change or reason for not changing it, and link the commit. Mention CI only with a specific run link, named jobs, and commit. No all-clear replies, and no replies to a bot's reply to our own response.

## Privacy setup

Enable GitHub private vulnerability reporting. Review the owner's Git commit identity before the first public push; use the account's GitHub noreply email where appropriate. Never copy local automation prompts, webhook settings, private logs, or desktop screenshots into this repository.
