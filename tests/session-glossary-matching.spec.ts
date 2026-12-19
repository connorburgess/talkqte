import { expect, test } from '@playwright/test';
import { glossaryMatch } from '../src/lib/sessionGlossary';

test('matches a trimmed term beside punctuation regardless of case', () => {
  expect(glossaryMatch('Who has the (foh) plan?', '  FOH\t')).toBe(true);
  expect(glossaryMatch('FOH', 'foh')).toBe(true);
  expect(glossaryMatch('Check the plan.', ' \n ')).toBe(false);
  expect(glossaryMatch('', 'FOH')).toBe(false);
});

test('rejects terms inside longer words and numbers', () => {
  expect(glossaryMatch('Use FOH2.', 'FOH')).toBe(false);
  expect(glossaryMatch('Use ٢FOH.', 'FOH')).toBe(false);
  expect(glossaryMatch('Check éFOH.', 'FOH')).toBe(false);
  expect(glossaryMatch('Check FOH台.', 'FOH')).toBe(false);
  expect(glossaryMatch('Check 𐐀FOH.', 'FOH')).toBe(false);
  expect(glossaryMatch('Check FOH\u0338.', 'FOH')).toBe(false);
  expect(glossaryMatch('Check AUX/FOH/FX.', 'FOH')).toBe(true);
});

test('matches canonically equivalent spelling without dropping accents', () => {
  expect(glossaryMatch('Open the Cafe\u0301 stage.', 'CAFÉ')).toBe(true);
  expect(glossaryMatch('Open the Café stage.', 'Cafe\u0301')).toBe(true);
  expect(glossaryMatch('Open the Café stage.', 'Cafe')).toBe(false);
});

test('keeps symbols and spaces in the term literal', () => {
  expect(glossaryMatch('Use C++ for the mixer.', 'C++')).toBe(true);
  expect(glossaryMatch('Use C++17 for the mixer.', 'C++')).toBe(false);
  expect(glossaryMatch('Route A.B to stage left.', 'A.B')).toBe(true);
  expect(glossaryMatch('Route A1B to stage left.', 'A.B')).toBe(false);
  expect(glossaryMatch('Stage left is clear.', 'stage left')).toBe(true);
  expect(glossaryMatch('Stage-left is clear.', 'stage left')).toBe(false);
});

test('keeps looking after a partial match, even when phrases overlap', () => {
  expect(glossaryMatch('Skip FOH2, use FOH.', 'FOH')).toBe(true);
  expect(glossaryMatch('Check rack XA-A-A.', 'A-A')).toBe(true);
});

test('matches ordinary and final sigma in either direction', () => {
  expect(glossaryMatch('ΟΣ', 'οσ')).toBe(true);
  expect(glossaryMatch('οσ', 'ΟΣ')).toBe(true);
  expect(glossaryMatch('ΑΣ', 'ας')).toBe(true);
  expect(glossaryMatch('ας', 'ΑΣ')).toBe(true);
  expect(glossaryMatch('Check (ος).', 'οσ')).toBe(true);
  expect(glossaryMatch('Check ΟΣ2 and ΝΟΣ.', 'οσ')).toBe(false);
  expect(glossaryMatch('Check ασήμι.', 'ΑΣ')).toBe(false);
});

test('folds case without expanding letters or interpreting pattern syntax', () => {
  expect(glossaryMatch('Set the delay to 5 µs.', 'μS')).toBe(true);
  expect(glossaryMatch('Check ß.', 'SS')).toBe(false);
  expect(glossaryMatch('Check [ΟΣ]+.', '[οσ]+')).toBe(true);
  expect(glossaryMatch('Check ΟΣ.', '[οσ]+')).toBe(false);
  expect(glossaryMatch('Check A|B.', 'A|B')).toBe(true);
  expect(glossaryMatch('Check A.', 'A|B')).toBe(false);
  expect(glossaryMatch('Check \\d+.', '\\d+')).toBe(true);
  expect(glossaryMatch('Check 42.', '\\d+')).toBe(false);
});
