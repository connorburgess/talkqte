# Explicit subscription providers for fictional lab runs

`scripts/cue-lab-provider.mjs` exposes one manually selected provider per run:
`claude-code` or `codex`. It is development tooling, not a production backend or
an automatic change to the desktop app's evaluator. The streaming engine receives
an injected runner and never selects a provider itself.

```js
import { openLabProvider } from '../scripts/cue-lab-provider.mjs';

const provider = await openLabProvider({
  provider: 'codex',
  model: 'gpt-6.1-sol',
  effort: 'medium',
  maxCalls: 20,
  deadlineMs: 30_000,
  execution: 'subscription',
});
try {
  // Inside the orchestrator's shared gate:
  // provider.request({ role, instructions, input, schema, signal })
} finally {
  await provider.close();
}
```

A real run still needs its written reason, fictional input, explicit subscription
authorization and bounds. Nothing in this module authorizes a model run or capture.
Choosing another provider starts a visibly new run/session. It cannot resume a
failed stream, reset that stream's authoritative budget, or silently fall back.
Missing tools, unsupported configuration and unavailable sign-in stop the selected
provider. Claude retains the existing isolated CLI implementation and its current
explicit model/effort allowlist; the selector does not widen it to aliases.
Claude generator and judge requests retain their existing 4,000/1,500 output-token
ceilings; other roles retain the contract default.

Both selections return `request({role,instructions,input,schema,signal})` and
`close()`, immutable metadata and a cumulative `calls` counter. Results contain
only validated `value`, nonnegative `elapsedMs` and allowlisted numeric `usage`.
The schema subset supports strict objects, arrays, primitive types, enums, bounds
and `anyOf`; unsupported keywords fail before dispatch. Semantic/source validation
remains with the dialogue engine or Rust evaluator.

The cap counts **runner/CLI dispatch attempts**, including failed and aborted
attempts. It is not a hard count of underlying model or HTTP requests. Codex can
continue internally after a rejected model tool call or recoverable authentication
error. Its configured HTTP and stream retry budgets are zero, but that does not
disable every internal continuation or authentication recovery. A local deadline
cannot revoke work already submitted to the remote service.

One operation may run at a time. Stop, session cancellation, first failure,
output overflow and the adapter deadline are terminal; no retry is attempted. An
abort of one request's own signal (the broker's per-request evaluator deadline)
retires only that call once its process group is confirmed gone; an unconfirmed
retirement is terminal. Codex calls keep content-free `receipts`: per call, the
millisecond offsets of spawn, first output, decision ready, retirement
requested, exit and process-group retirement, and a fixed outcome. Output bytes are bounded while
streaming, including stderr. Cancellation terminates the owned process group,
escalates to KILL and checks group retirement before returning; unresolved cleanup
fails closed. Late results are rejected. `close()` awaits runner settlement and
removes the owned temporary directory. Injected offline runners must honor their
abort/deadline contract and settle after cleanup.

A Codex call is complete once its event stream has exactly one agent message
followed by the single `turn.completed`. The adapter then stops the CLI's process
group (TERM, then KILL after 100 ms) instead of waiting for the CLI's own
shutdown, and still confirms the group is gone before returning; a group that
survives is a terminal `cleanup` failure. Any event after `turn.completed`, a
second message, or `turn.completed` without a message remains a failure. The CLI
spends about 3.3 s after `turn.completed` before it exits by itself (about 2.3 s
against an offline local endpoint), which alone pushed every measured call past
the 8 s evaluator deadline. Cutting it short skips the CLI's own shutdown work: in
an offline probe with a fresh Codex home it leaves SQLite state databases with
uncheckpointed write-ahead logs (recovered on the next open) and one per-run
`tmp/arg0-macos` directory holding a lock file and two symlinks (removed by the
next Codex start). What the remaining shutdown time does with a signed-in profile
is not observable from the event stream. The lab runs the CLI with the user's
own Codex home, not an isolated profile.

The orchestrator must still supply **one shared operation gate and nonresettable
budget** across participants, judge and real-app evaluator. Do not count gate
admission and its one provider dispatch as two provider attempts, or reacquire the
gate from a provider already running inside it. Evaluator ownership extends through
independent Rust source/schema validation and its bounded settlement acknowledgement;
a raw provider success is insufficient to release that gate.

## Codex profile and checked evidence — 14 November 2026

The subscription path requires `codex-cli 0.173.0` and its inspected feature catalog
(re-pinned from 0.163.0 on 6 December 2026 after a feature-by-feature review).
Version or catalog drift is refused. It checks CLI-reported ChatGPT login status,
never reads/copies credentials, and starts no automatic login flow. Inherited API,
endpoint, proxy and runtime overrides are rejected; only approved OS environment
variables reach the subprocess.

The named `lab_subscription` provider uses Responses and CLI-managed ChatGPT auth,
with no custom base URL, token or environment key. The distinct name matters:
this CLI version does not apply provider overrides to its built-in OpenAI entry.
The profile disables every inspected feature that is on by default, whatever its
stage (0.173.0 lists `multi_agent` as deprecated but still on), every other feature
that can still be set, web search and update-plan,
ignores user configuration and rules, uses no daemon and an ephemeral fresh working
directory, supplies no MCP servers and reads no project instructions. The read-only
sandbox alone is not tool denial or proof against arbitrary file/network access.

An unauthenticated loopback check with the same feature profile advertised no tools,
rejected six fabricated tool families without executing their sentinel action, and
accepted a normal structured reply. Fake-provider endpoint/auth differ from saved
ChatGPT auth; source review checked the relevant auth-dependent feature gates.
That combination is targeted evidence, not a universal isolation guarantee.

One authorized subscription smoke dispatch returned a schema-valid fictional
`quiet`/`null` decision in 6.25 seconds under a 30-second deadline and 16 KiB streamed
output bound, followed by local cleanup. It did not exercise streamed speech,
actual-app cue publication/paint or recording. Underlying request count was not
observed. A single exact pre-turn diagnostic that code-mode host is disabled is
accepted; other error/action/unknown events terminate the operation.

Offline checks do not use a provider or credentials:

```sh
node --test scripts/cue-lab-codex.test.mjs scripts/cue-lab-provider.test.mjs
npm run test:cue-lab
```

The installed-CLI regression is separately opt-in and talks only to loopback with
a fresh empty authentication home:

```sh
TALKQTE_CODEX_OFFLINE_PROBE=1 node --test scripts/cue-lab-codex.test.mjs
```

The next acceptance check is a separately authorized integrated fictional run:
incremental generated speech, actual model cue-versus-silence decisions, timely
companion paint and bounded window-only recording. Provider smoke alone does not
meet that check. README needs no change for these internal lab modules.

## Direct Anthropic API route

`anthropic-api` sends one cue evaluation per request to the Anthropic Messages API with the owner's own API key. It exists only for the development lab evaluator; the subscription routes above are unchanged. The native lab build accepts it as backend `lab-api`, with a per-run export confirmation.

**What leaves the device, per request:** the recent fictional transcript lines the broker received for that evaluation (at most 32 short lines), the existing cue if one is on screen, the optional user name and earlier cue texts, a fixed system prompt and a fixed reply schema. Nothing else: no audio, notes, history, files or identifiers beyond those line ids. The reply is one decision. Requests go only to `https://api.anthropic.com`. Like any client built on the official SDK, each request also carries the SDK's standard `X-Stainless-*` headers: operating system, CPU architecture, Node.js version and SDK version. They carry no content, paths or account details.

**Models and settings:** exactly `claude-opus-5-5` (adaptive thinking), `claude-sonnet-5-5` (thinking `between_tools`) or `claude-haiku-5-5` (adaptive), always at effort `low`; nothing else is accepted. The client uses the pinned official SDK with no retries, a timeout from the request budget, logging off and streaming with abort. No sampling settings or fallbacks are sent. The system prompt is byte-stable; the user name and earlier cues travel only in the user message. Lengths, at most four sources and source membership are still checked client-side.

**Key handling:** the key is read only from `~/.config/talkqte-lab/anthropic.env`, a `0600` file in a `0700` directory owned by the current user and outside any repository or temporary directory, holding exactly `TALKQTE_LAB_ANTHROPIC_KEY=` with a Console API key (`sk-ant-api…` or `sk-ant-usr-…`; admin and OAuth credentials are refused). It goes to a per-run worker process over stdin only, never in arguments, environment, logs, evidence or errors. Any `ANTHROPIC_*` variable in the environment is refused as an ambient credential, even one set to an empty string.

**Limits:** one dispatch is exactly one HTTP request, counted by the shared gate against the dispatch cap. Before each request the adapter applies a local estimated-spend guard: it refuses if recorded spend plus the next request's estimate could exceed $1.00 for Opus or $0.25 for Sonnet and Haiku. This ends the run as a usage limit. Recorded spend uses reported token usage with a pinned price table; these local thresholds do not guarantee a maximum provider bill. Only a reply that reaches `message_stop` is charged its reported usage. Any other outcome is charged the same preflight estimate: a cancelled or timed-out request, a provider error, a reply at the output bound, or a worker that exits mid-request. Whatever was generated before the cut-off may still be billed. Once the cap is reached, every later request in the run reports a usage limit. `max_tokens` is 2,048, shared by adaptive thinking on Opus and Haiku and the reply. Two outcomes are recorded non-decisions for that request only, and the run continues: a refusal from the model (`stop_reason: refusal`, sent to native as `failed` code `refusal`), and a reply that reaches the output bound (sent as `failed` code `output_limit`). Malformed JSON rejected by the adapter, authentication errors, rate limits, provider/configuration errors and a reply from a different model remain terminal. CLI invalid-reply and output failures remain terminal; the API broker-validation distinction is below.

The preflight estimate uses `ceil(UTF-8 bytes / 2) + 1,500` input tokens and the existing output-token ceiling with pinned rates. This byte heuristic is not a proven tokenizer bound. On Opus it estimates about $0.053 for a one-line input and $0.074 for the largest input the broker sends; forty such estimates total about $2.14 to $2.97. The $1.00 local threshold can therefore stop the run first. A completed decision uses its reported usage instead. Exact tokenizer coverage, rate validity and reconciliation with account billing remain separate acceptance checks; no remote token-count or billing request is made by this guard.

**API broker validation:** after a provider call settles, the first two consecutive replies refused by broker validation retire only their own request, sent as `failed` code `refusal`. The third consecutive refused reply ends the run; a valid reply resets that count. Content-free `invalidReplies` and `invalidReasons` record the first failed check (shape, action, source IDs, cue, action without a cue, occupied show, glance or size); `refusals` counts provider refusals separately. On the API route only, an occupied `show` is normalized to `quiet` with a null cue and the reply's own source IDs. The normalized reply must still pass quiet-state and source-membership validation before a result is sent. `showWithCue` counts attempted normalizations, not successful validations. None of these rules establishes cue usefulness or correct silence.

**In-app approval and timing:** a recorded take on this route has no launch-time approval. After the source is Listening and before anything plays, the take waits up to 180 s for the native app's connection row (`event` `evaluator`, `state` `on`, `approval` `review`, `backend` `lab-api`, and the launched model). The owner gives that approval in the app with three clicks: Review processing, Review selected sources, Enable for this session.

- **Before approval:** the provider is not opened. The key file is not read, no worker starts and nothing is sent.
- **No approval in time:** the take stops through ordinary Stop with `approval-not-given`, and nothing plays. The wait also ends early if a later approval could no longer leave room for the recorder and the full media before native Stop.
- **Faults:** an approval by launch setting, or one naming another backend or model, stops the take as `approval-fault`, also after playback has begun.
- **At approval:** the provider opens. The run's startup clock and the take's own clock both restart with their full budgets, so the wait itself cannot make a later step time out. The take runner has already recorded its one attempt before launch, so an approval that is not given still uses it ([prepared take runbook](lab-take-runbook.md#12-the-in-app-approval)).

Native Stop is set at 320 s: the usual 110 s source window, the 180 s approval budget and a 30 s allowance from native start to Listening. The evidence guard records the approval budget and the time actually waited as separate fields.

A take on this route allows 40 calls, against 20 for Codex. Four limits apply: the native session call limit (40), the adapter's own call cap (40), the local estimated-spend guard checked before every request, and one request at a time with the 8 s native deadline.

**Evidence:** per call, content-free receipts keep the time to first byte and first token, the stop reason, a refusal category, token usage and the computed cost. The run's estimated total spend is available beside the receipts. No prompt, reply or key text is kept.

Tests drive the adapter with a fake fetch or a loopback stand-in endpoint and a dummy key; no test reaches the network.

### Parent enforcement of API worker cleanup

The parent independently watches each API request's adapter deadline. At that
ceiling, or on a request abort, root abort or close, it asks the worker to abort.
A cooperative scoped abort can keep the worker usable. If the worker does not
settle within one second, the parent ends the session and retires its owned
process group, using the existing bounded TERM/KILL confirmation. During that
forced retirement, an exit or late reply cannot settle the request before group confirmation;
unconfirmed retirement remains a cleanup failure. An incomplete call keeps its
original abort cause and is charged the existing estimated worst case. No new
request or provider budget is allowed during this cleanup.

### Ownership-resolution prompt preparation

The API lab's live prompt distinguishes a generic ownership question from an
`asked` question. A generic ownership cue requires clear acceptance of the task
before `resolved`; a suggestion, someone else's assignment, refusal, ambiguous
acknowledgement or pending availability check keeps it `quiet`. Explicitly
deferring or abandoning that task or ownership decision permits `withdraw`.
An `asked` question can resolve on a clear answer, including a refusal; otherwise
it stays `quiet`, never `withdraw`. Speaker identity must still come from the
supplied text. Anonymous first-person commitment establishes someone accepting,
not a named person's identity.

On 17 November 2026, an authorized comparison used nine authored fictional
controls, two prompt arms and three repeats: 54 requests to `claude-opus-5-5` at
`low` effort. The candidate met the predeclared action and citation requirements
on 27/27 requests; the preceding prompt met them on 20/27. Its seven failures
were premature resolutions on an unconfirmed owner, an anonymous deferral of an
asked question, and one third-party assignment. Raw and broker-settled actions
matched throughout, with no occupied-slot `show` or raw asked `withdraw`.

These are unblinded, near-rule authored diagnostics, not held-out validation,
real-meeting accuracy or general effectiveness evidence. No native dispatch,
Asked priority/lifetime, visible-card timing, staleness, blocked opportunities or
participation benefit was measured. That trial's assembled API system prompt fingerprint
is `ad98cdf73eb7c2047510bb0b1b3a3e42b0c73db6cb36539c0077ff95432eb677`;
the offline test verifies request assembly and preservation of asked state, not
model correctness. The current live policy has since changed for
[cue usefulness](own-key-cues.md#usefulness-policy-and-limits); those historical
trial results do not validate the new prompt. The offline shared request fixture
and selected-context fingerprint track the current policy, with schemas and
transport unchanged.

This is code preparation for review, not activation or promotion of an existing
app or launcher. The next acceptance check is a separately reviewed and
authorized broader comparison that checks supported opportunities and temporal
harm, including whether conservative retention blocks a later useful cue. No
roadmap capability or production-readiness claim is closed by these controls.

### Explicit bounded-history lab configuration

The owned launcher accepts `contextPolicy: 'bounded-history'` (and, the same
way, `'running-list'`, the optional running list of earlier key lines) only for a
model-enabled direct Anthropic API run. Omission or `fresh-only` preserves the
fresh-only configuration. Empty, unknown and non-API selections are refused.
The launcher constructs `TALKQTE_DEV_LAB_CONTEXT=bounded-history` itself and
ignores inherited copies of that flag. It does not send a launch-setting approval.

This requires a separately reviewed native debug lab build that implements that
configuration. The build must generate the expanded transcript disclosure before
registration; the person must review the selected sources and explicitly enable
processing for the session. The option alone is neither consent nor permission to
release a transcription token or dispatch a cue request.

The paired native history contract permits at most 24 transcript segments, with
optional history strictly less than 90 seconds old and a 16,384-byte compact
serialized-input limit. Current fresh-six and visible-cue evidence are reserved;
visible-cue evidence may be older but must remain unchanged and permitted.
Applying a decision still requires a cited transcript anchor less than 18 seconds
old. This is bounded context preparation, not a validated improvement in cues.

Offline launcher checks cover explicit selection, inherited-setting isolation,
review-gated token release, and the real reader/source/owner/broker startup route
with synthetic native rows and a local socket. They do not establish native
capture, the actual in-app disclosure, model usefulness or participation benefit.
The next combined-run gate is a reviewed native build and matching private plan,
expanded-scope review, fresh budget and owner-present approval; existing runtime
pins and consumed attempts are unchanged by this code preparation. README remains
accurate because the normal app and disconnected runtime are unchanged.
