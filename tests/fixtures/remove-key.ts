import type { Locator } from '@playwright/test';

/** Removes a fictional key from its row: asks, then answers the question. */
export async function removeKey(row: Locator) {
  await row.getByRole('button', { name: 'Remove key…', exact: true }).click();
  await row
    .getByRole('group', { name: /^Confirm removing the .+ key$/ })
    .getByRole('button', { name: 'Remove key', exact: true })
    .click();
}
