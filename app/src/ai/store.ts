// Your AI (08 §5.9): the column's chat, its actions log with Undo, and the banners over the canvas
// (§3.11). A sentence goes through `parseCommand` (talk.ts): window commands run in the app
// (window.ts), record commands through `POST /api/tools/{name}`, everything else is Ask (05 §19). The
// canvas shows the AI thinking while the answer is on its way and draws lines to the cited points.
import { z } from 'zod'
import { create } from 'zustand'
import { ApiError, searchNums, sendJson } from '../lib/api'
import { useViz } from '../canvas/vizStore'
import { director } from '../canvas/director/Director'
import { useStore } from '../lib/store'
import { ask, axisOf, buildTable, feedback, recordNums, showAnswer, tool } from './api'
import { answerLines, lessonFlash, think, thinkDone, thinkHits, useAiFx } from './fx'
import {
  bannerPrefix,
  failReason,
  tableSentence,
  noticeOf,
  usedCitations,
  type AskAnswer,
  type Notice,
  type TableAnswer,
  type ToolAnswer,
} from './model'
import { parseCommand } from './talk'
import { corrected } from './correct'
import { useCarry } from '../carry/store'
import { cameraNow, formIn, oidOfNum, restoreCamera, setRange, showInWindow } from './window'
import { useNav } from '../lib/nav'
import { announceRecordSwitch } from '../lib/recordSwitch'
import { useTables } from '../tables/store'
import type { Dim } from '../tables/model'

export interface Message {
  id: string
  role: 'you' | 'ai'
  at: number
  text: string
  model?: string | null
  answer?: AskAnswer
  table?: TableAnswer
  /** record id → record number, for the chips' lines */
  nums?: Record<string, number>
  /** ids of the actions this answer made (an action line with Undo each) */
  actions: string[]
  error?: string
  /** waiting for the service */
  pending?: boolean
  helpful?: boolean | null
}

export interface Action {
  id: string
  at: number
  /** client slug ("app" for Your AI) */
  source: string
  /** "Your AI is showing your thesis, last spring" */
  sentence: string
  /** "Anatomy · 1 Mar – 31 May 2026 · 214 entries" */
  line: string
  /** the word before the line in the chat (08 §3.15 "Opened: {view} · {filter}"): "Opened" for what
   *  the window opened, the deed otherwise ("Corrected", "Merged", "Refreshed"); default "Opened" */
  verb?: string
  undone: boolean
  /** null: cannot be undone */
  undo: (() => Promise<void>) | null
}

export type BannerState = 'shown' | 'undoing' | 'undone' | 'failed'

export interface Banner {
  id: string
  prefix: string
  text: string
  action: string | null
  state: BannerState
  reason?: string
  /** a new lesson: "Open" goes to it */
  lesson?: string
  at: number
}

interface AiState {
  open: boolean
  tab: 'chat' | 'actions'
  world: boolean
  model: string
  messages: Message[]
  actions: Action[]
  banners: Banner[]
  busy: boolean
  history: string[]
  /** no AI set up / budget used up (08 §5.9); null when a model may answer */
  notice: Notice | null
  /** the topic of the last "show me …": what "this idea" points at in the next question */
  topic: string | null
  setOpen: (o: boolean) => void
  toggle: () => void
  setTab: (t: 'chat' | 'actions') => void
  setWorld: (w: boolean) => void
  send: (text: string) => Promise<void>
  undo: (actionId: string) => Promise<void>
  undoLast: () => Promise<boolean>
  dismiss: (bannerId: string) => void
  rate: (messageId: string, helpful: boolean) => Promise<void>
  /** an action from outside (an agent's ui.command, a new lesson): banner and log */
  note: (a: Omit<Action, 'id' | 'at' | 'undone'>, opts?: { lesson?: string; prefix?: string }) => string
  reset: () => void
}

let seq = 0
const nextId = (p: string): string => `${p}${String(++seq)}`

const message = (e: unknown): string =>
  e instanceof ApiError ? failReason(e.code, e.message) : 'Something went wrong.'

/** Says what the AI did, for the banner: "Your AI is showing your thesis, last spring". It names only
 *  what was applied: a topic with no entry (in the period) is not claimed as shown (`hits` = 0). */
export function showSentence(
  topic: string,
  period: string | null,
  form: string | null,
  who = 'Your AI',
  hits: number | null = null,
): string {
  if (topic !== '' && hits === 0) {
    if (period !== null) return `${who} is showing ${period}; nothing about ${topic}`
    if (form !== null) return `${who} is showing the ${form} view; nothing about ${topic}`
    return `${who} found nothing about ${topic} to show`
  }
  const what = topic !== '' ? `your ${topic}` : form !== null ? `the ${form} view` : 'this'
  return `${who} is showing ${what}${period !== null ? `, ${period}` : ''}`
}

const initial = {
  open: false,
  tab: 'chat' as const,
  world: false,
  model: 'No AI',
  messages: [] as Message[],
  actions: [] as Action[],
  banners: [] as Banner[],
  busy: false,
  history: [] as string[],
  notice: null as Notice | null,
  topic: null as string | null,
}

export const useAi = create<AiState>((set, get) => {
  const patch = (id: string, p: Partial<Message>): void => {
    set((st) => ({ messages: st.messages.map((m) => (m.id === id ? { ...m, ...p } : m)) }))
  }
  const addAction = (
    a: Omit<Action, 'id' | 'at' | 'undone'>,
    opts?: { lesson?: string; prefix?: string },
  ): string => {
    const id = nextId('act_')
    const at = Date.now()
    set((st) => ({
      actions: [{ ...a, id, at, undone: false }, ...st.actions],
      banners: [
        {
          id: nextId('ban_'),
          prefix: opts?.prefix ?? bannerPrefix(a.source),
          text: a.sentence,
          action: a.undo === null ? null : id,
          state: 'shown' as const,
          ...(opts?.lesson === undefined ? {} : { lesson: opts.lesson }),
          at,
        },
        ...st.banners,
      ].slice(0, 8),
    }))
    return id
  }

  const runAsk = async (mid: string, question: string): Promise<void> => {
    // the canvas shows the AI thinking (09 §9.7): the quote now, the hits as soon as the search has them
    think(question, 'app')
    void searchNums(question)
      .then((nums) => {
        thinkHits(Array.from(nums.slice(0, 200), (n) => oidOfNum(n)))
      })
      .catch(() => undefined)
    try {
      const a = await ask(question, get().world)
      const cited = usedCitations(a.answer, a.citations)
      const ids = [...new Set(cited.flatMap((c) => c.record_ids))]
      const nums = await recordNums(ids).catch((): Record<string, number> => ({}))
      patch(mid, { pending: false, answer: a, nums, model: a.model ?? null, text: a.answer })
      thinkDone()
      // highlight(ids) and a line from each chip to its point (05 §19.6, 09 §9.8)
      const lines = cited.slice(0, 12).map((c) => {
        const first = c.record_ids[0]
        const n = first === undefined ? undefined : nums[first]
        return { oid: n === undefined ? -1 : oidOfNum(n), chip: `${mid}-${String(c.n)}` }
      })
      // the entries the answer read, when the plain search found none (09 §9.7: the hits of the recall)
      const th = useAiFx.getState().think
      if (th !== null && th.hits.length === 0) thinkHits(Object.values(nums).map((n) => oidOfNum(n)))
      // the chips are in the DOM after React's commit
      window.setTimeout(() => {
        answerLines(lines)
      }, 0)
    } catch (e) {
      thinkDone()
      patch(mid, { pending: false, error: message(e) })
      if (e instanceof ApiError) {
        const n = noticeOf(e.code)
        if (n !== null) set({ notice: n })
      }
    }
  }

  /** The sentence beside a "show me …" (08 §5.17 step 1): count, span, first and last, sources in
   *  date order inside the period the window shows — from the same hits the canvas lit. */
  const runShow = async (mid: string, topic: string, range: [number, number] | null): Promise<void> => {
    const a = await showAnswer(topic, range)
    const ids = [...new Set(a.citations.flatMap((c) => c.record_ids))]
    const nums = await recordNums(ids).catch((): Record<string, number> => ({}))
    patch(mid, { pending: false, answer: a, nums, model: null, text: a.answer })
    const lines = a.citations.slice(0, 12).map((c) => {
      const first = c.record_ids[0]
      const n = first === undefined ? undefined : nums[first]
      return { oid: n === undefined ? -1 : oidOfNum(n), chip: `${mid}-${String(c.n)}` }
    })
    window.setTimeout(() => {
      answerLines(lines)
    }, 0)
  }

  return {
    ...initial,
    setOpen: (o) => {
      set({ open: o })
    },
    toggle: () => {
      set((st) => ({ open: !st.open }))
    },
    setTab: (t) => {
      set({ tab: t })
    },
    setWorld: (w) => {
      set({ world: w })
    },
    send: async (raw) => {
      const text = raw.trim()
      if (text === '' || get().busy) return
      const you: Message = { id: nextId('msg_'), role: 'you', at: Date.now(), text, actions: [] }
      const ai: Message = {
        id: nextId('msg_'),
        role: 'ai',
        at: Date.now(),
        text: '',
        actions: [],
        pending: true,
      }
      set((st) => ({
        messages: [...st.messages, you, ai],
        busy: true,
        history: [text, ...st.history.filter((h) => h !== text)].slice(0, 50),
        tab: 'chat',
      }))
      const cmd = parseCommand(text)
      try {
        switch (cmd.kind) {
          case 'undo': {
            const ok = await get().undoLast()
            patch(ai.id, { pending: false, text: ok ? 'Undone.' : 'There is nothing to undo.' })
            break
          }
          case 'show': {
            const form = formIn(text)
            const applied = await showInWindow(cmd.topic, cmd.period, form)
            const when = cmd.period === null ? null : periodWords(text)
            const sentence = showSentence(cmd.topic, when, form, 'Your AI', applied.hits)
            const id = addAction({
              source: 'app',
              sentence,
              line: applied.line,
              // resolves when the backward morph has ended: "Undoing…" until then (09 §8.4)
              undo: () => applied.undo(),
            })
            patch(ai.id, { actions: [id] })
            // the answer says what was lit: how many, the span, the first and the last, with the
            // sources in date order inside the period (critic round 2: a bare list of chips)
            if (cmd.topic !== '') {
              set({ topic: cmd.topic })
              await runShow(ai.id, cmd.topic, applied.range)
            } else patch(ai.id, { pending: false, text: 'Done.' })
            break
          }
          case 'table': {
            const t = await buildTable(axisOf(cmd.across), axisOf(cmd.down))
            // the table builder opens with both axes set (08 §5.17 step 2); Undo goes back
            // the view of the Brain as it was: Undo comes back to it (critic round 3: turned after the Undo)
            const cam = cameraNow()
            const back = openTableBuilder(axisOf(cmd.across), axisOf(cmd.down))
            const undoT = t.undo === null || t.undo === undefined ? null : undoTool(t.undo)
            const id = addAction({
              source: 'app',
              sentence: `Your AI built a table of ${cmd.down} by ${cmd.across}`,
              line: `Table builder · ${cmd.down} × ${cmd.across}`,
              verb: 'Opened',
              undo: async () => {
                back()
                restoreCamera(cam)
                if (undoT !== null) await undoT()
              },
            })
            patch(ai.id, {
              pending: false,
              table: t,
              actions: [id],
              text: tableSentence(cmd.down, cmd.across, t),
            })
            break
          }
          case 'correct': {
            // the entry is the one open in the inspector (the person points at it, then says what is wrong)
            const sel = useStore.getState().selectedId
            if (sel === null) {
              patch(ai.id, { pending: false, error: 'Open the entry first, then say what is wrong with it.' })
              break
            }
            const r = await tool('edit_entry', {
              id: sel,
              text: corrected(useStore.getState().detail?.text ?? null, cmd.from, cmd.to),
              reason: cmd.from === null ? `corrected to ${cmd.to}` : `${cmd.from} → ${cmd.to}`,
            })
            // the inspector shows the new version (the first stays in its history), Undo the restored one
            const ref = typeof r['ref'] === 'string' ? r['ref'] : null
            if (ref !== null) void useStore.getState().select(ref)
            const id = addAction({
              source: 'app',
              sentence: r.banner ?? `Your AI corrected the entry to ${cmd.to}`,
              line: `the entry now says ${cmd.to} · the first wording stays in its history`,
              verb: 'Corrected',
              undo:
                r.undo === null || r.undo === undefined
                  ? null
                  : async () => {
                      const u = await tool('undo', { action: r.undo })
                      const back = (u['restored'] as { ref?: unknown } | undefined)?.ref
                      if (typeof back === 'string') void useStore.getState().select(back)
                    },
            })
            patch(ai.id, {
              pending: false,
              actions: [id],
              text: `The entry now says ${cmd.to}. The first wording stays in its history.`,
            })
            break
          }
          case 'merge_folders': {
            // the two folders the window shows (the service resolves them from the window state, 07 §2.8.6)
            // the merge happens where it can be seen: the Brain in its Folders form (08 §5.17 step 5)
            const shown = await showInWindow('', null, 'folders')
            let r: ToolAnswer
            try {
              r = await tool('merge_folders', { a: 'window:first', b: 'window:second' })
            } catch (e) {
              await shown.undo()
              throw e
            }
            announceRecordSwitch()
            const from = typeof r['from_name'] === 'string' ? r['from_name'] : null
            const into = typeof r['into_name'] === 'string' ? r['into_name'] : null
            const undoMerge = r.undo === null || r.undo === undefined ? null : undoTool(r.undo)
            const id = addAction({
              source: 'app',
              sentence: r.banner ?? 'Your AI merged the two folders',
              line:
                from !== null && into !== null
                  ? `“${from}” into “${into}” · nothing was filed again`
                  : 'two folders into one · nothing was filed again',
              verb: 'Merged',
              undo:
                undoMerge === null
                  ? null
                  : async () => {
                      await undoMerge()
                      announceRecordSwitch()
                      await shown.undo()
                    },
            })
            patch(ai.id, {
              pending: false,
              actions: [id],
              text:
                from !== null && into !== null
                  ? `“${from}” and “${into}” are one folder now, named “${into}”. One word undoes it.`
                  : 'They are one folder now. One word undoes it.',
            })
            break
          }
          case 'refresh_notes': {
            const r = await refreshNotes()
            if (r === null) {
              patch(ai.id, {
                pending: false,
                text: 'Refreshing the notes needs a model run with a cost. Start it from Settings → Memory.',
              })
              break
            }
            const n = refreshed(r)
            if (n.queued) {
              patch(ai.id, { pending: false, text: n.text })
              break
            }
            if (n.updated === 0) {
              patch(ai.id, { pending: false, text: n.text })
              break
            }
            const id = addAction({
              source: 'app',
              sentence: r.banner ?? `Your AI brought ${String(n.updated)} notes up to date`,
              line: n.line,
              verb: 'Refreshed',
              undo: r.undo === null || r.undo === undefined ? null : undoTool(r.undo),
            })
            // the entries the new version came from, as SOURCES with their lines to the canvas
            const ids = n.citations.flatMap((c) => c.record_ids)
            const nums = await recordNums(ids).catch((): Record<string, number> => ({}))
            const answer: AskAnswer | undefined =
              n.citations.length === 0
                ? undefined
                : {
                    answer: n.text,
                    mode: 'extractive',
                    found: true,
                    citations: n.citations,
                    recall_id: '',
                    latency_ms: 0,
                  }
            patch(ai.id, {
              pending: false,
              actions: [id],
              text: n.text,
              nums,
              ...(answer === undefined ? {} : { answer }),
            })
            break
          }
          case 'carry': {
            // the person chooses the conversation; the entry open in the inspector is offered first
            const pointed = useStore.getState().detail?.conversation_id ?? null
            await useCarry.getState().choose(cmd.target, pointed)
            patch(ai.id, {
              pending: false,
              text:
                cmd.target === null
                  ? 'Choose the conversation to carry over. Nothing is chosen for you.'
                  : `Choose the conversation to carry over to ${cmd.target}. Nothing is chosen for you.`,
            })
            break
          }
          case 'ask': {
            // "this idea" points at what the person last asked to see (08 §5.17 step 3)
            const r = referent(cmd.question, get().topic)
            if (r === null) await runAsk(ai.id, cmd.question)
            else {
              await runAsk(ai.id, r.question)
              const m = get().messages.find((x) => x.id === ai.id)
              if (m?.answer !== undefined)
                patch(ai.id, {
                  text: `${r.lead}\n${m.text}`,
                  answer: { ...m.answer, answer: `${r.lead}\n${m.answer.answer}` },
                })
            }
            break
          }
        }
      } catch (e) {
        patch(ai.id, { pending: false, error: message(e) })
      } finally {
        set({ busy: false })
      }
    },
    undo: async (actionId) => {
      const a = get().actions.find((x) => x.id === actionId)
      if (a === undefined || a.undone || a.undo === null) return
      const ban = get().banners.find((b) => b.action === actionId)
      const setBanner = (p: Partial<Banner>): void => {
        if (ban === undefined) return
        set((st) => ({ banners: st.banners.map((b) => (b.id === ban.id ? { ...b, ...p } : b)) }))
      }
      setBanner({ state: 'undoing' })
      try {
        await a.undo()
        set((st) => ({ actions: st.actions.map((x) => (x.id === actionId ? { ...x, undone: true } : x)) }))
        setBanner({ state: 'undone' })
      } catch (e) {
        setBanner({ state: 'failed', reason: message(e) })
      }
    },
    undoLast: async () => {
      const a = get().actions.find((x) => !x.undone && x.undo !== null)
      if (a === undefined) return false
      await get().undo(a.id)
      return true
    },
    dismiss: (id) => {
      set((st) => ({ banners: st.banners.filter((b) => b.id !== id) }))
    },
    rate: async (mid, helpful) => {
      const m = get().messages.find((x) => x.id === mid)
      const rid = m?.answer?.recall_id
      if (m === undefined || rid === undefined) return
      patch(mid, { helpful })
      try {
        await feedback(rid, helpful)
      } catch {
        patch(mid, { helpful: m.helpful ?? null })
      }
    },
    note: (a, opts) => addAction(a, opts),
    reset: () => {
      set({ ...initial })
    },
  }
})

/** "this idea", "this topic", "it" in a question, read as the topic the person last asked to see.
 *  Returns the question with the topic in its place and the line that says so; null without either. */
export function referent(question: string, topic: string | null): { question: string; lead: string } | null {
  if (topic === null || topic.trim() === '') return null
  const re = /\bthis (idea|topic|project|thing|subject)\b|\bthis(?=\s*\?)/i
  const m = re.exec(question)
  if (m === null) return null
  return {
    question: question.replace(re, topic),
    lead: `“${m[0]}” is your ${topic}, from what you last asked to see.`,
  }
}

/** What a `refresh_stale_notes` answer says in the chat and the action line (08 §5.17 step 6). */
export function refreshed(r: ToolAnswer): {
  updated: number
  queued: boolean
  text: string
  line: string
  citations: AskAnswer['citations']
} {
  const up = Array.isArray(r['updated']) ? (r['updated'] as Record<string, unknown>[]) : []
  const skipped = Array.isArray(r['skipped']) ? r['skipped'].length : 0
  if (typeof r['queued'] === 'string')
    return {
      updated: 0,
      queued: true,
      text: 'The built-in AI is bringing your notes up to date. They change as it finishes each one.',
      line: '',
      citations: [],
    }
  if (up.length === 0)
    return {
      updated: 0,
      queued: false,
      text:
        skipped === 0
          ? 'Every note is up to date.'
          : `${String(skipped)} ${skipped === 1 ? 'note is' : 'notes are'} behind, but nothing new could be written into ${skipped === 1 ? 'it' : 'them'}.`,
      line: '',
      citations: [],
    }
  const sources = up.reduce((k, u) => k + (typeof u['new_sources'] === 'number' ? u['new_sources'] : 0), 0)
  const one = up[0]
  const title = up.length === 1 && typeof one?.['title'] === 'string' ? one['title'] : null
  const entries = `${String(sources)} ${sources === 1 ? 'entry' : 'entries'}`
  const items = Array.isArray(one?.['source_items']) ? (one['source_items'] as Record<string, unknown>[]) : []
  const str = (v: unknown): string => (typeof v === 'string' ? v : '')
  const citations = items.map((it, i) => ({
    n: i + 1,
    type: 'record',
    id: str(it['id']),
    quote: str(it['quote']),
    record_ids: [str(it['id'])],
    date: typeof it['date'] === 'string' ? it['date'] : null,
    claimed: it['claimed'] === true,
    speaker: typeof it['speaker'] === 'string' ? it['speaker'] : null,
  }))
  const chips = citations.map((c) => `[${String(c.n)}]`).join(' ')
  const from = citations.length > 0 ? ` Its new lines come from ${chips}.` : ''
  return {
    updated: up.length,
    queued: false,
    citations,
    text:
      title !== null
        ? `The note “${title}” is up to date: version ${typeof one?.['version'] === 'number' ? String(one['version']) : '?'}, from ${entries}.${from} Each line names the entry it came from.`
        : `${String(up.length)} notes are up to date, from ${entries}.${from} Each line names the entry it came from.`,
    line:
      title !== null ? `note “${title}” · from ${entries}` : `${String(up.length)} notes · from ${entries}`,
  }
}

/** `refresh_stale_notes` for the person's own sentence (07 §2.8.5). The tool asks for a yes first
 *  (02 §2.2: an estimate with Run / Cancel). When the estimate sends nothing to a model (no tokens, no
 *  cost — the No-AI way builds the notes from what is stored), the sentence itself is the yes: the
 *  window answers the confirmation the way its Run does (`/api/agents/confirmations/{cfm}`) and calls
 *  again with the token. A run with tokens or a cost is not started from a sentence: `null`. */
async function refreshNotes(): Promise<ToolAnswer | null> {
  const args = { limit: 25 }
  const r = await tool('refresh_stale_notes', args)
  if (r['status'] !== 'needs_confirmation' || typeof r['confirm'] !== 'string') return r
  const e = (r['estimate'] ?? {}) as { tokens_in?: number; tokens_out?: number; cost?: { amount?: number } }
  const free = (e.tokens_in ?? 0) + (e.tokens_out ?? 0) === 0 && (e.cost?.amount ?? 0) === 0
  if (!free) return null
  await sendJson(z.unknown(), `/api/agents/confirmations/${encodeURIComponent(r['confirm'])}`, { run: true })
  return tool('refresh_stale_notes', { ...args, confirm_token: r['confirm'] })
}

/** The table builder (Numbers) with the axes of a `build_table` (07 §2.8.6 `time:month` → the
 *  builder's `month`); returns what puts the window back (the page and the builder's axes before). */
function openTableBuilder(across: string, down: string): () => void {
  const dim = (a: string): Dim => (a.startsWith('time:') ? a.slice(5) : a) as Dim
  const page = useNav.getState().page
  const before = useTables.getState().config
  useTables.getState().setConfig({ across: { dim: dim(across) }, down: { dim: dim(down) } })
  useNav.getState().setPage('numbers')
  return () => {
    useTables.getState().setConfig(before)
    useNav.getState().setPage(page)
  }
}

/** The undo of a record command: the service's `undo` tool with the action id (07 §2.8.6). */
function undoTool(action: string): () => Promise<void> {
  return async () => {
    await tool('undo', { action })
  }
}

/** The time words of a sentence as they were said ("last spring"), for the banner. */
export function periodWords(text: string): string | null {
  const m =
    /\b((?:last|this)\s+(?:spring|summer|autumn|fall|winter|month|year|week)|in\s+\w+(?:\s+\d{4})?)\b/i.exec(
      text,
    )
  return m === null ? null : (m[1] ?? '').toLowerCase()
}

/** A new lesson arrived (09 §9.10): the pink flash from its record, then the banner with Open and Undo. */
export function newLesson(
  rule: string,
  lessonId: string,
  fromOid: number,
  undo: (() => Promise<void>) | null,
): void {
  lessonFlash(fromOid)
  // the banner comes in at 200 ms (09 §9.10), on the engine clock
  director.after(0.2, () => {
    useAi.getState().note(
      {
        source: 'lesson',
        sentence: rule,
        line: 'New lesson',
        undo:
          undo === null
            ? null
            : async () => {
                lessonFlash(fromOid, true)
                await undo()
              },
      },
      { lesson: lessonId },
    )
  })
}

/** The time window an action set, cleared (Esc on the canvas). */
export function clearPeriod(): void {
  setRange(null)
  useViz.setState({ demoRange: null, aiLit: null })
}

declare global {
  interface Window {
    /** Your AI's store, for the screenshot scripts (scripts/p4_shots.mjs) */
    __cortexAi?: typeof useAi
  }
}
if (typeof window !== 'undefined') window.__cortexAi = useAi
