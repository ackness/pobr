/**
 * `translateLines` gives one output per input. The game writes some stat descriptions on several
 * lines (Mind Over Matter's two); when those lines are adjacent in a batch they translate as one.
 * Each line gets its own translated line when the line counts agree; otherwise the first line gets
 * the whole translation and the others come back `""`: their text is in the line before them.
 * Every consumer goes through these helpers so a covered line never shows as a blank row.
 */

import { isContinuation, lineText, mergeModifierContinuations } from './itemLineLocalization.mjs';

export { isContinuation, lineText, mergeModifierContinuations };

/** A list's displayed lines: each translation (its source while missing), covered lines dropped. */
export function shownLines(sources: readonly string[], translated: readonly (string | undefined)[]): string[] {
  return sources.flatMap((source, index) => isContinuation(source, translated[index]) ? [] : [translated[index] ?? source]);
}
