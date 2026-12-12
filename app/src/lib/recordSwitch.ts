// The service can show another record than the person's: the tutorial's demo record (08 §5.17).
// When it switches, the window says so once and everything that holds record data loads again.

/** Window event after the service switched records. */
export const RECORD_SWITCHED = 'cortex:record-switched'

export function announceRecordSwitch(): void {
  window.dispatchEvent(new Event(RECORD_SWITCHED))
}
