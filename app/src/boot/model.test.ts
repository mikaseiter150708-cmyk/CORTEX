import { describe, expect, it } from 'vitest'
import { lockOf } from './fixtures'
import {
  checkCreate,
  checkNewPassword,
  cooldownSpoken,
  cooldownText,
  defaultDisplayName,
  devicePixelRect,
  displayName,
  errorText,
  fadeMs,
  mmss,
  planStart,
  strength,
  TEXT,
  touchText,
} from './model'

describe('the start decision (21 §1)', () => {
  it('a service without the lock opens the app as before', () => {
    expect(planStart(null, false)).toEqual({ film: false })
    expect(planStart(null, true)).toEqual({ film: false })
  })
  it('no profile yet: the whole film, then "Create your cortex"', () => {
    expect(planStart(lockOf({ profile: null, locked: false }), false)).toEqual({
      film: true,
      kind: 'first',
      mode: 'create',
      withWindow: true,
      lockFirst: false,
    })
  })
  it('locked: a cold start plays the whole film, a reopen the short form', () => {
    expect(planStart(lockOf(), false)).toMatchObject({
      film: true,
      kind: 'cold',
      mode: 'unlock',
      withWindow: true,
    })
    expect(planStart(lockOf(), true)).toMatchObject({ film: true, kind: 'locked_reopen', withWindow: true })
  })
  it('unlocked reopen: no film (the fast path of spec 20)', () => {
    expect(planStart(lockOf({ locked: false }), true)).toEqual({ film: false })
  })
  it('a cold start with an open record still asks to sign in while that is on, and locks first', () => {
    expect(planStart(lockOf({ locked: false }), false)).toMatchObject({ withWindow: true, lockFirst: true })
    // strict mode cannot switch the sign-in off
    expect(planStart(lockOf({ locked: false, login_at_start: false, strict: true }), false)).toMatchObject({
      withWindow: true,
      lockFirst: true,
    })
  })
  it('sign-in switched off: the film runs A → B → D → E without the window', () => {
    expect(planStart(lockOf({ locked: false, login_at_start: false }), false)).toEqual({
      film: true,
      kind: 'cold',
      mode: 'unlock',
      withWindow: false,
      lockFirst: false,
    })
  })
})

describe('texts of the window (21 §4)', () => {
  it('a wrong name and a wrong password read the same', () => {
    expect(errorText('BAD_CREDENTIALS', 401, 'unlock')).toBe('That name and password don’t match.')
    expect(errorText('ANYTHING', 401, 'unlock')).toBe(TEXT.badCredentials)
  })
  it('names the other refusals by status, never with the service text', () => {
    expect(errorText('X', 409, 'create')).toBe(TEXT.profileExists)
    expect(errorText('X', 409, 'forgot')).toBe(TEXT.strictNeedsKey)
    expect(errorText('X', 401, 'forgot')).toBe(TEXT.badRecoveryKey)
    expect(errorText('X', 400, 'create')).toBe(TEXT.tooShort)
    expect(errorText('CORTEX_UNAVAILABLE', 0, 'unlock')).toBe(TEXT.unavailable)
    expect(errorText('X', 500, 'unlock')).toBe(TEXT.failed)
  })
  it('Touch ID: no match has the text of 08 §5.38, cancelling says nothing', () => {
    expect(touchText('NO_MATCH')).toBe('Touch ID didn’t match. Try again or use your password.')
    expect(touchText('CANCELLED')).toBeNull()
    expect(touchText('NEEDS_PASSWORD')).toBe(TEXT.touchNeedsPassword)
  })
  it('cool-down as m:ss, rounded up, never 0:00 while waiting', () => {
    expect(mmss(134_000)).toBe('2:14')
    expect(mmss(900_000)).toBe('15:00')
    expect(mmss(200)).toBe('0:01')
    expect(mmss(-5)).toBe('0:00')
    expect(cooldownText(61_000)).toBe('Too many tries. Try again in 1:01.')
    expect(cooldownSpoken(134_000)).toBe('Too many tries. Try again in 2 minutes 14 seconds.')
  })
  it('display name: the service’s, else the username with a capital', () => {
    expect(displayName(lockOf())).toBe('Lena')
    expect(
      displayName(
        lockOf({ profile: { username: 'mika', display_name: ' ', touch_id: false, created_at: 0 } }),
      ),
    ).toBe('Mika')
    expect(displayName(null, 'noa')).toBe('Noa')
    expect(defaultDisplayName('')).toBe('')
  })
})

describe('passwords (21 §5)', () => {
  it('strength is a number from the length and the kinds of characters', () => {
    expect(strength('short')).toBe(0)
    expect(strength('aaaaaaaa')).toBe(1)
    expect(strength('lanterns')).toBe(1)
    expect(strength('lantern-pebble')).toBe(2)
    expect(strength('Lantern-Pebble-42')).toBe(4)
  })
  it('create needs a name, 8 characters and the same password twice', () => {
    expect(checkCreate(' ', 'abcdefgh', 'abcdefgh')).toBe(TEXT.nameMissing)
    expect(checkCreate('x'.repeat(33), 'abcdefgh', 'abcdefgh')).toBe(TEXT.nameTooLong)
    expect(checkCreate('lena', 'abc', 'abc')).toBe(TEXT.tooShort)
    expect(checkCreate('lena', 'abcdefgh', 'abcdefgx')).toBe(TEXT.noMatch)
    expect(checkCreate('lena', 'abcdefgh', 'abcdefgh')).toBeNull()
    expect(checkNewPassword('abcdefgh', 'abcdefgh')).toBeNull()
  })
})

describe('motion and geometry', () => {
  it('fades in 150 ms (Full), 300 ms (Calm), at once (Off, reduced motion) — 21 §4, §7', () => {
    expect(fadeMs('full', false)).toBe(150)
    expect(fadeMs('calm', false)).toBe(300)
    expect(fadeMs('off', false)).toBe(0)
    expect(fadeMs('full', true)).toBe(0)
  })
  it('rounds the frame to device pixels so the sparks end on it (21 §6)', () => {
    expect(devicePixelRect({ x: 100.3, y: 50.26, width: 360, height: 280.4 }, 2)).toEqual({
      x: 100.5,
      y: 50.5,
      w: 360,
      h: 280,
    })
    expect(devicePixelRect({ x: 10.4, y: 0, width: 1, height: 1 }, 1)).toEqual({ x: 10, y: 0, w: 1, h: 1 })
  })
})
