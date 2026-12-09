import type { Gap } from '@/api'

/**
 * Whether a gap only a lookup can answer is still waiting for one, such as track numbers that
 * nothing in the library says. It isn't asked until a lookup finds something, and goes away if
 * none does.
 */
export const isWaiting = (gap: Gap) => !gap.open && gap.changes.length === 0

/** The gaps that are asked about, the most noticed first. */
export const toAsk = (gaps: Gap[]) => gaps.filter((gap) => !isWaiting(gap))
