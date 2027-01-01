# Documentation

Guides to TalkQTE, grouped by topic. The [README](../README.md) gives the overview and quick start; [Privacy](../PRIVACY.md) has the data boundaries; [DESIGN.md](../DESIGN.md) the design system; [CONTRIBUTING.md](../CONTRIBUTING.md) how to contribute; the [roadmap](../ROADMAP.md) what is planned and its acceptance state.

## Start here

- [Run the prototype](run-the-prototype.md)
- [Provider keys](provider-keys.md)
- [First-run onboarding and provider keys](onboarding.md)
- [Platform plan](platforms.md)
- [Troubleshooting](troubleshooting.md)

## Using the companion and notebook

- [Glance view: design and evidence](glance-mode.md)
- [Notebook states and limits](notebook-ready-polish.md)
- [Quieter notebook](notebook-simplification.md)
- [Adjustable notebook panels](panel-sizing.md)
- [Live cue pause](live-cue-pause.md)
- [Notebook capture controls](notebook-capture-controls.md)
- [Notebook processing permissions](notebook-processing-controls.md)
- [Scoped capture Stop](scoped-capture-stop.md)
- [Live startup cancellation](live-start-cancellation.md)
- [Microphone input visibility](microphone-input.md)
- [Interview mode](interview-mode.md)
- [Agenda time check (built, off)](agenda-time-check.md)
- [Naming speakers and confirming suggestions](speaker-name-suggestions.md)
- [Session name save recovery](name-save-recovery.md)
- [Focus save recovery](focus-save-recovery.md)

## Meetings, notes and questions

- [Saved meetings](meeting-history.md)
- [Meeting notes with your own key](meeting-notes.md)
- [Saved meeting notes regeneration boundary](saved-notes-regeneration.md)
- [Ask about a meeting](live-questions.md)
- [Meetings for AI apps (built, off until turned on; no AI app connected yet)](meetings-for-ai-apps.md)
- [Since last time, pairs and Loose ends](loose-ends.md)
- [Feature proposals and what was built](feature-proposals.md)
- [Meeting memory test (stopped)](meeting-memory-rules.md)
- [Focus coverage and changes of plan (design)](focus-coverage-design.md#when-the-plan-changes)
- [Suggested answers (design, not built)](suggested-answers.md)
- [Rundown of a saved meeting (design, not built)](rundown-design.md)
- [Investigating a session with no cues](cue-diagnostics.md)
- [Session cue outcome diagnostics](cue-outcome-diagnostics.md)
- [Saved session cue outcome counts](cue-outcome-history.md)

## Prior context and notes from other tools

- [Notes from other note-takers, by file](note-file-formats.md)
- [Prior context availability](prior-context-availability.md)
- [Imported-note list recovery](context-list-recovery.md)
- [Imported-note revisions and visible reminders](note-revision-cues.md)
- [Selected context and processing approval](selected-context-handoff.md)

## Calendars

- [Local calendar agenda core](calendar-agenda.md)
- [Calendar attendees for speaker sides](calendar-attendee-sides.md)
- [Prepared meetings](prepared-meetings.md)
- [Calendar pre-call prompts](calendar-prompts.md)
- [Direct Google and Microsoft calendars](direct-calendars.md)
- [Calendar sign-in setup (maintainer)](calendar-signin-setup.md)
- [Call-starting prompt](call-prompt.md)
- [Notebook Calendar Home — Design & Implementation Contract](notebook-calendar-design.md)

## How cues are decided

- [Model-decided cues: design](cue-model.md)
- [Cue decisions with your own API key](own-key-cues.md)
- [Bounded cue evaluator](cue-evaluator.md)
- [Cue intelligence and feedback](cue-intelligence.md)
- [Research and product decisions](research.md)
- [Deep research prompt for TalkQTE](research-prompt.md)
- [First supported setup and budgets](budgets.md)
- [Operating estimates](operating-estimates.md)

## Integrations in development

- [Durable integration catalog boundary](integration-catalog.md)
- [Granola & Fireflies Context Integrations — UX & Shared Contract Design](context-integrations-ux.md)
- [Fireflies app-owned archive sync](fireflies-app-sync.md)
- [Fireflies integration](fireflies-integration.md)
- [Granola integration capability review](granola-integration-capabilities.md)
- [Granola import recovery check](granola-import-validation.md)
- [Granola account acceptance: owner procedure](granola-account-acceptance.md)
- [Live meeting text from tools people already use](live-input-options.md)
- [Speaker names and shared-screen context](speaker-names-and-shared-screen-context.md)

## Capture and transcription

- [Cloud transcription](cloud-transcription.md)
- [Local transcription check](local-transcription.md)
- [Transcription cost and compatibility evaluation](transcription-cost-evaluation.md)
- [Speech model delivery plan](model-delivery.md)
- [Selected-application audio ownership](application-audio-boundary.md)
- [Application-audio host](native-application-audio-host.md)
- [Native audio ownership](native-audio-owner.md)
- [Test selected application audio before integration](system-audio-plan.md)

## Processing permissions (native)

- [Cue processing and permission proposal](processing-plan.md)
- [Fictional processing-control acceptance](processing-controls.md)
- [Native processing command authority](native-processing-commands.md)
- [Native processing review ownership](native-processing-reviews.md)
- [Native processing status](native-processing-status.md)
- [Selected prior context: explicit development API mode](selected-context-lab-opt-in.md)
- [Selected-note diagnostic attestation](selected-note-attestation.md)
- [Selected-note refresh: proposed boundary](selected-note-refresh-plan.md)
- [Selected snapshot request preparation and explicit v2 wiring](selected-snapshot-api-wire.md)
- [Selected snapshot wire format](selected-snapshot-native-wire.md)

## Readiness and release

- [Native companion validation](native-validation.md)
- [Native acceptance build plan](native-acceptance-build-plan.md)
- [Native acceptance host](native-acceptance-host.md)
- [Product readiness plan](product-readiness.md)
- [Pilot and wider-release acceptance criteria](pilot-acceptance.md)
- [Comparison study protocol](comparison-study.md)
- [macOS release path](release-path.md)
- [Development milestones](initial-rollout.md)
- [Mobile companion plan](mobile.md)

## Design and repository

- [Desktop stack decision](architecture.md)
- [Frontend guidance and legacy-pattern review](frontend-review.md)
- [UI Simplification Decision Record](ui-simplification-decisions.md)
- [Brand guide (Direction C)](brand/BRAND_GUIDE.md)
- [Website artwork provenance and license](assets/README.md)
- [Repository setup and review](repository-setup.md)
- [Contribution baseline](contribution-baseline.md)

## Cue lab and development tools

- [Claude cue lab](claude-cue-lab.md)
- [Dialogue lab: generated conversations that cues can change](cue-dialogue.md)
- [Cue lab batches and simulations](cue-simulation.md)
- [Development lab evaluator client](development-lab-evaluator.md)
- [Development owned fictional player source](development-owned-player-source.md)
- [Development selected-source observation](development-source-observation.md)
- [Injected adaptive speech scheduler](lab-adaptive-take.md)
- [Development-only subscription broker](lab-broker.md)
- [Prepared-take capture observation adapters](lab-capture-adapters.md)
- [Private fictional take evidence report](lab-evidence-report.md)
- [Private fictional recording evidence](lab-evidence-writer.md)
- [Fresh fictional scenarios for lab runs](lab-fresh-scenarios.md)
- [Unsigned hosted lab artifact preparation](lab-hosted-artifact.md)
- [Local per-line voice adapter](lab-local-voice.md)
- [Owned development launcher](lab-owned-launcher.md)
- [Owned-player first recording integration](lab-owned-player-take.md)
- [Fixed fictional render-clock player](lab-owned-player.md)
- [Prepared fictional take driver](lab-prepared-take.md)
- [Explicit subscription providers for fictional lab runs](lab-providers.md)
- [Development lab run ownership](lab-run-lifecycle.md)
- [Identity-bound lab source session](lab-source-session-join.md)
- [Prepared take runbook](lab-take-runbook.md)
- [Take timing estimates from the recording](lab-take-timing.md)
- [Bounded post-release native timing snapshot](lab-timing-snapshot.md)
- [Meeting emulator and window-only recording](meeting-emulator.md)
- [Real-app lab run: checklist](real-app-checklist.md)
- [Real-app lab run](real-app-lab.md)
- [Voiced practice demo](voiced-demo.md)
