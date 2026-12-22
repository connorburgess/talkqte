import { expect, test } from '@playwright/test';
import { standIn } from './fixtures/stand-in';

test('renaming a named speaker opens on the saved name, selected', async ({
  page,
}) => {
  await page.addInitScript(() => {
    Object.assign(window, {
      standInMeetings: [
        {
          title: 'Fictional greenhouse plan',
          startedAtMs: 1,
          durationMs: 9000,
          sources: 'both',
          transcript: [
            {
              atMs: 0,
              label: 'them',
              speakerId: 0,
              text: 'Fictional roof update.',
            },
            { atMs: 3000, label: 'you', text: 'Fictional reply.' },
            {
              atMs: 6000,
              label: 'them',
              speakerId: 0,
              text: 'Fictional second update.',
            },
          ],
          notes: '',
          cues: [],
        },
      ],
    });
  });
  await standIn(page);
  await page
    .getByRole('button', { name: 'Meetings', exact: true })
    .press('Enter');
  await page
    .getByRole('list', { name: 'Meetings' })
    .getByRole('button', { name: /^Fictional greenhouse/ })
    .press('Enter');
  // Name the speaker from one turn, then reopen the name from another,
  // whose own field has never been used.
  const first = page.locator('.transcript-segment').first();
  const segment = page.locator('.transcript-segment').last();
  const input = page.locator('#root').getByLabel('Speaker 1 name');
  await first.getByRole('button', { name: /^Rename/ }).click();
  await input.fill('Rowan');
  await input.press('Enter');
  const chip = segment.getByRole('button', { name: 'Rename Rowan' });
  await expect(chip).toBeVisible();
  // Read the field as it enters the page. An old name shown there and
  // replaced a moment later moves the caret, so typing is appended.
  await page.evaluate(() => {
    const opened: string[] = [];
    Object.assign(window, { opened });
    for (const name of ['insertBefore', 'appendChild'] as const) {
      const add = Node.prototype[name] as (...args: unknown[]) => unknown;
      Node.prototype[name] = function (this: Node, ...args: unknown[]) {
        const result = add.apply(this, args);
        const node = args[0];
        const field =
          node instanceof Element && this.isConnected
            ? node.querySelector<HTMLInputElement>('input[type=text]')
            : null;
        if (field) opened.push(field.value);
        return result;
      } as never;
    }
  });
  await chip.click();
  await expect(input).toBeFocused();
  expect(
    await page.evaluate(
      () => (window as unknown as { opened: string[] }).opened,
    ),
  ).toEqual(['Rowan']);
  await expect
    .poll(() =>
      input.evaluate((el: HTMLInputElement) => [
        el.selectionStart,
        el.selectionEnd,
      ]),
    )
    .toEqual([0, 5]);
  await page.keyboard.type('Alex');
  await expect(input).toHaveValue('Alex');
});
