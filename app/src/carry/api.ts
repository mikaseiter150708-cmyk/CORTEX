// The routes carry over uses (spec 25 §2, §4, §5). The block comes from the existing
// `POST /api/tools/recall`, so the window goes through the same door as every other caller; a copy
// target is always built for a cloud model (`target: "copy"`).
import { getJson, sendConfirmed, sendJson } from '../lib/api'
import { Block, PlanAnswer, Suggestions } from './model'
import { z } from 'zod'

export function suggestions(): Promise<Suggestions> {
  return getJson(Suggestions, '/api/carry/suggestions')
}

/** The block exactly as it would be copied (and as `recall_log` keeps it). */
export function block(conversation: string): Promise<Block> {
  return sendJson(Block, '/api/tools/recall', {
    mode: 'carry_over',
    source_conversation: conversation,
    target: 'copy',
  })
}

export function plan(conversation: string): Promise<PlanAnswer> {
  return getJson(PlanAnswer, `/api/carry/${encodeURIComponent(conversation)}/refresh`)
}

/** "Refresh first" after the person's yes. */
export function refresh(conversation: string): Promise<PlanAnswer> {
  return sendJson(PlanAnswer, `/api/carry/${encodeURIComponent(conversation)}/refresh`, { confirm: true })
}

const Setting = z.object({ key: z.string(), value: z.unknown() }).loose()

/** Turning copying on lets text leave this Mac: the service asks the signed app for Touch ID
 *  (`sendConfirmed` goes through the shell when the answer says so). */
export async function allowCopy(on: boolean): Promise<boolean> {
  const r = await sendConfirmed(Setting, '/api/settings/carry.allow_copy', { value: on }, 'PUT')
  return r.value === true
}

/** Is the native copy there? Only inside the CORTEX app; a browser page cannot set a concealed type. */
export function canCopy(): boolean {
  return window.__TAURI_INTERNALS__ !== undefined
}

/** Put the text on the pasteboard as plain text plus `org.nspasteboard.ConcealedType` (the app's
 *  `carry_copy` command). Never the browser clipboard: that would not be concealed. */
export async function copyConcealed(text: string): Promise<boolean> {
  const t = window.__TAURI_INTERNALS__
  if (t === undefined) return false
  try {
    const r = await t.invoke('carry_copy', { text })
    return r === true
  } catch {
    return false
  }
}
