// Talk to it, step 4 of the tutorial (08 §5.17): what the corrected entry says.
/** The entry's text with the correction (08 §5.17 step 4: "it should say 400, not 4,000"): the wrong
 *  words replaced where they stand; without them in the text (or without the text), the new words. */
export function corrected(text: string | null, from: string | null, to: string): string {
  if (text === null || from === null || !text.includes(from)) return to
  return text.replace(from, to)
}
