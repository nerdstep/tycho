/** Like "3:05" or "1:02:03". */
export function clock(ms: number) {
  const seconds = Math.max(0, Math.floor(ms / 1000))
  const [h, m] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60]
  const s = String(seconds % 60).padStart(2, '0')
  return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`
}

/** Like "44 min" or "2 h 5 min". */
export function span(ms: number) {
  const minutes = Math.round(ms / 60_000)
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`
}

export const number = (value: number) => value.toLocaleString('en-US')

/** Like "485 KB" or "5.8 MB". */
export function bytes(value: number) {
  const units = ['bytes', 'KB', 'MB', 'GB']
  let size = Math.abs(value)
  let unit = 0
  while (size >= 1000 && unit < units.length - 1) {
    size /= 1000
    unit += 1
  }
  const shown = unit === 0 || size >= 100 ? Math.round(size) : Math.round(size * 10) / 10
  return `${number(shown)} ${units[unit]}`
}

/** Like "1 track" or "1,200 tracks". */
export const count = (value: number, what: string) =>
  `${number(value)} ${what}${value === 1 ? '' : 's'}`
