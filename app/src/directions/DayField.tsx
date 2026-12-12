// The check-date field of spec 24 in the house format "31 Mar 2027" (09 §6.0): a text field, not the
// system's date input, whose format follows the Mac's region ("31.03.2027"; critic p5 item 12). It
// reads the usual ways of writing a day and hands on `YYYY-MM-DD`, or '' while the text is no day.
import { useState, type ReactElement } from 'react'
import { dateLabel, parseDay } from './model'

export function DayField({
  value,
  onChange,
  className,
  invalid = false,
  stop = false,
  id,
}: {
  /** `YYYY-MM-DD` or ''. */
  value: string
  onChange: (ymd: string) => void
  className?: string
  invalid?: boolean
  /** Keep the keys away from the page's own shortcuts (the Inbox answers cards with keys). */
  stop?: boolean
  /** For a `<label htmlFor>`. */
  id?: string
}): ReactElement {
  const [text, setText] = useState(value === '' ? '' : dateLabel(value))
  const [shown, setShown] = useState(value)
  // a new value from outside (another card, a reset) replaces the text
  if (value !== shown && value !== parseDay(text)) {
    setShown(value)
    setText(value === '' ? '' : dateLabel(value))
  }
  const bad = text.trim() !== '' && parseDay(text) === null
  return (
    <input
      id={id}
      className={className}
      aria-label="Check by"
      placeholder="31 Mar 2027"
      autoComplete="off"
      spellCheck={false}
      value={text}
      aria-invalid={invalid || bad}
      onKeyDown={
        stop
          ? (e) => {
              e.stopPropagation()
            }
          : undefined
      }
      onChange={(e) => {
        setText(e.target.value)
        const ymd = parseDay(e.target.value) ?? ''
        setShown(ymd)
        onChange(ymd)
      }}
      onBlur={() => {
        // a day that was read is written back in the house format
        const ymd = parseDay(text)
        if (ymd !== null) setText(dateLabel(ymd))
      }}
    />
  )
}
