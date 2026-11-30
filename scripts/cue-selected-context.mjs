// Explicit API-only selected-prior mode. Importing this module grants nothing.
import { createHash } from 'node:crypto';
import {
  anthropicSystemPrompt,
  buildAnthropicParams,
} from './cue-lab-anthropic-core.mjs';
import {
  SELECTED_SNAPSHOT_RULE,
  selectedPriorContextInput,
  selectedPriorContextSchema,
} from './cue-selected-snapshot.mjs';
export {
  selectedPriorContextInput,
  selectedPriorContextReply,
} from './cue-selected-snapshot.mjs';
export const SELECTED_CONTEXT = 'selected-prior-v2';
export const SELECTED_INPUT = 'selected-prior-context-v2';
export const SELECTED_POLICY = 'fictional-lab-selected-prior-v2';
export const SELECTED_FRAME = 'talkqte.lab.selected.v2';
export const SELECTED_DESCRIPTOR = 'talkqte.lab.selected.descriptor.v2';
export const SELECTED_PROMPT =
  '1bddf847e3bef3d94e4265ca4a84d19fb0b7cf4f04d20c5328bac321de04ecf5';
export const selectedIdentity = () => ({
  contextPolicy: SELECTED_CONTEXT,
  inputContract: SELECTED_INPUT,
  policyRevision: SELECTED_POLICY,
  promptSha256: SELECTED_PROMPT,
});
export const UNKNOWN_FILE_DATE_RULE =
  '\nA file priorNote with date:null has an unknown source date. Never substitute import time, claim recency, or treat it as current meeting evidence. Known source dates retain their original meaning; approval and current-speech citation requirements still apply.';
// The interview variant, pinned like the meeting one; promptSha256 in the
// session identity names the meeting variant, the only one the lab sends.
export const SELECTED_INTERVIEW_PROMPT =
  'ad083f4f1aa4dae46e588c65b8db77564d42d247d9e138594c3ebf61ed95109b';
export function selectedSystemPrompt(input) {
  const interview = input?.sessionMode === 'interview';
  const text =
    anthropicSystemPrompt(input) +
    SELECTED_SNAPSHOT_RULE +
    UNKNOWN_FILE_DATE_RULE;
  if (
    createHash('sha256').update(text).digest('hex') !==
    (interview ? SELECTED_INTERVIEW_PROMPT : SELECTED_PROMPT)
  )
    throw new Error('selected_prompt_drift');
  return text;
}
export function buildSelectedContextParams(model, input) {
  const content = selectedPriorContextInput(input);
  const params = buildAnthropicParams(model, input);
  return {
    ...params,
    system: params.system.map((block) => ({
      ...block,
      text: selectedSystemPrompt(input),
    })),
    messages: [{ role: 'user', content }],
  };
}
export function selectedContextRequest(input) {
  selectedPriorContextInput(input);
  // openLabProvider validates this raw envelope before broker settlement.
  // Keep membership/max-four strict; final state constraints apply afterward.
  const schema = selectedPriorContextSchema(input);
  schema.properties.action.enum = ['show', 'quiet', 'resolved', 'withdraw'];
  schema.properties.cue = {
    anyOf: [{ type: 'string', minLength: 1, maxLength: 240 }, { type: 'null' }],
  };
  return {
    role: 'cue-evaluator',
    instructions: selectedSystemPrompt(input),
    input: structuredClone(input),
    schema,
  };
}
